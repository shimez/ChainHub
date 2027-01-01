use crate::config::{ConfigError, RawConfig, ValidatedConfig};
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
};
use uuid::Uuid;
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_READ, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
};

pub enum Request {
    Reload,
    Save {
        base_generation: u64,
        json: String,
        reply: tokio::sync::oneshot::Sender<io::Result<()>>,
    },
    Apply {
        capability: crate::config::key_output::Capability,
        base_generation: u64,
        revision: String,
        // None means reapply exactly the file inspected by the editor.
        json: Option<Edit>,
        reply: ApplyReply,
    },
}

pub struct Edit {
    pub config: String,
    pub secret: SecretEdit,
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum SecretEdit {
    Keep {},
    Delete {},
    Replace { password: crate::obs::Password },
}
impl SecretEdit {
    pub fn resolve(self, old: &RawConfig, raw: &mut RawConfig) -> Result<(), ApplyError> {
        resolve_secret(self, old, raw, crate::obs::Password::seal)
    }
}
fn resolve_secret(
    secret: SecretEdit,
    old: &RawConfig,
    raw: &mut RawConfig,
    seal: impl FnOnce(
        crate::obs::Password,
        std::net::SocketAddrV4,
    ) -> Result<crate::obs::Protected, crate::obs::Failure>,
) -> Result<(), ApplyError> {
    check_target(old, raw, matches!(secret, SecretEdit::Keep {})).map_err(ApplyError::Invalid)?;
    raw.obs.password_dpapi = match secret {
        SecretEdit::Keep {} => old.obs.password_dpapi.clone(),
        SecretEdit::Delete {} => None,
        SecretEdit::Replace { ref password } if password.is_empty() => {
            return Err(ApplyError::Invalid(ConfigError::new(
                "obs.password",
                "password required",
            )));
        }
        SecretEdit::Replace { password } => Some(
            seal(password, raw.obs.endpoint())
                .map_err(|e| ApplyError::Prepare(io::Error::other(e.description())))?,
        ),
    };
    Ok(())
}

pub fn check_target(old: &RawConfig, next: &RawConfig, keep: bool) -> Result<(), ConfigError> {
    if keep && old.obs.password_dpapi.is_some() && old.obs.endpoint() != next.obs.endpoint() {
        return Err(ConfigError::new(
            "obs.ip",
            "re-enter or delete the password for a new endpoint",
        ));
    }
    Ok(())
}

pub type ApplyReply = tokio::sync::oneshot::Sender<Result<(u64, String), ApplyError>>;

#[derive(Debug)]
pub enum ApplyError {
    Selection,
    Request,
    Busy,
    Conflict,
    Invalid(ConfigError),
    Prepare(io::Error),
    Switch(String, String),
}

pub fn folder() -> io::Result<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|root| std::path::PathBuf::from(root).join("ChainHub"))
        .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))
}

// Hash the original bytes, not a parsed/normalized configuration.
pub fn revision(bytes: &[u8]) -> io::Result<String> {
    let len = u32::try_from(bytes.len()).map_err(io::Error::other)?;
    let mut digest = [0u8; 32];
    // Windows CNG's SHA-256 pseudo-handle needs no provider lifetime management.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            len,
            digest.as_mut_ptr(),
            digest.len() as u32,
        )
    };
    if status < 0 {
        return Err(io::Error::other(format!("SHA-256 failed: {status:#x}")));
    }
    use std::fmt::Write as _;
    let mut text = String::with_capacity(64);
    for byte in digest {
        write!(text, "{byte:02x}").unwrap();
    }
    Ok(text)
}

pub fn probe_connection(
    folder: &Path,
    revision: &str,
    endpoint: crate::config::ObsConfig,
    secret: SecretEdit,
) -> Result<crate::obs::Connection, ApplyError> {
    probe_with(endpoint, secret, || {
        Ok(prepare_apply(folder, revision, None, |_| Ok(()))?
            .0
            .config()
            .clone())
    })
}
pub fn probe_with(
    endpoint: crate::config::ObsConfig,
    secret: SecretEdit,
    load: impl FnOnce() -> Result<RawConfig, ApplyError>,
) -> Result<crate::obs::Connection, ApplyError> {
    let candidate = RawConfig {
        obs: endpoint,
        ..Default::default()
    }
    .validate()
    .map_err(ApplyError::Invalid)?;
    let raw = candidate.config();
    let mut connection = raw
        .obs
        .connection()
        .ok_or_else(|| ApplyError::Invalid(ConfigError::new("obs.enabled", "OBS disabled")))?;
    connection.password = match secret {
        SecretEdit::Delete {} => None,
        SecretEdit::Replace { password } => Some(
            password
                .seal(connection.endpoint)
                .map_err(|e| ApplyError::Prepare(io::Error::other(e.description())))?,
        ),
        SecretEdit::Keep {} => {
            let disk = load()?;
            check_target(&disk, raw, true).map_err(ApplyError::Invalid)?;
            disk.obs.password_dpapi
        }
    };
    Ok(connection)
}

pub fn prepare_apply(
    folder: &Path,
    expected: &str,
    json: Option<Edit>,
    check: impl FnOnce(&RawConfig) -> Result<(), ConfigError>,
) -> Result<(ValidatedConfig, String), ApplyError> {
    prepare_with(
        folder,
        expected,
        json,
        check,
        crate::obs::Password::seal,
        |_| {},
    )
}

fn prepare_with(
    folder: &Path,
    expected: &str,
    json: Option<Edit>,
    check: impl FnOnce(&RawConfig) -> Result<(), ConfigError>,
    seal: impl FnOnce(
        crate::obs::Password,
        std::net::SocketAddrV4,
    ) -> Result<crate::obs::Protected, crate::obs::Failure>,
    before_check: impl FnOnce(&Path),
) -> Result<(ValidatedConfig, String), ApplyError> {
    let file = folder.join("config.json");
    let checked_read = || {
        // Exclude writers during comparison. MoveFileExW requires closing
        // this handle before replacement, so this is not an atomic CAS.
        let mut guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&file)?;
        let mut bytes = Vec::new();
        guard.read_to_end(&mut bytes)?;
        if revision(&bytes)? != expected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "configuration changed",
            ));
        }
        Ok(bytes)
    };
    let classify = |e: io::Error| match e.kind() {
        io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound => ApplyError::Conflict,
        _ => ApplyError::Prepare(e),
    };
    let bytes = checked_read().map_err(classify)?;
    let text = std::str::from_utf8(&bytes).map_err(|e| ApplyError::Prepare(io::Error::other(e)))?;
    let disk = ValidatedConfig::from_json(text).map_err(ApplyError::Invalid)?;
    if let Some(edit) = json {
        let mut raw = RawConfig::from_editor(&edit.config).map_err(ApplyError::Invalid)?;
        if disk.config().requires_http_v1()
            || disk.config().requires_pair()
            || disk.config().list_layout.is_some()
            || raw.list_layout.is_some()
            || raw.requires_pair()
            || disk.config().keyboard.is_some()
            || raw.keyboard.is_some()
        {
            return Err(ApplyError::Request);
        }
        resolve_secret(edit.secret, disk.config(), &mut raw, seal)?;
        let config = raw.validate().map_err(ApplyError::Invalid)?;
        check(config.config()).map_err(ApplyError::Invalid)?;
        let json = config
            .to_json()
            .map_err(|e| ApplyError::Prepare(io::Error::other(e)))?;
        let saved_revision = revision(json.as_bytes()).map_err(ApplyError::Prepare)?;
        // Check after syncing the temporary file, immediately before replacement.
        // Apply this validated candidate, never a second read of the target.
        let temp = folder.join(format!("{}.tmp", Uuid::new_v4()));
        publish(folder, &temp, &json, true, || {
            before_check(&temp);
            checked_read().map(drop)
        })
        .map_err(classify)?;
        Ok((config, saved_revision))
    } else {
        check(disk.config()).map_err(ApplyError::Invalid)?;
        Ok((disk, expected.to_owned()))
    }
}

fn publish(
    folder: &Path,
    temp: &Path,
    content: &str,
    replace: bool,
    before_publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    publish_with(
        folder,
        temp,
        replace,
        |file| {
            file.write_all(content.as_bytes())?;
            file.sync_all()
        },
        before_publish,
    )
}
fn publish_with(
    folder: &Path,
    temp: &Path,
    replace: bool,
    write_and_sync: impl FnOnce(&mut fs::File) -> io::Result<()>,
    before_publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let mut file = fs::File::create_new(temp)?;
    let result = (|| {
        write_and_sync(&mut file)?;
        drop(file);
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let source = wide(temp);
        let destination = wide(&folder.join("config.json"));
        before_publish()?;
        if unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                if replace {
                    MOVEFILE_REPLACE_EXISTING
                } else {
                    0
                },
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn save(folder: &Path, json: &str) -> io::Result<()> {
    // This legacy internal save path has no credential intent or base revision.
    // It cannot express the versioned editor contract (including convert-only files).
    let candidate = ValidatedConfig::from_json(json).map_err(io::Error::other)?;
    let legacy = |cfg: &RawConfig| {
        fn needs_versioned_update(actions: &[crate::config::Action]) -> bool {
            use crate::config::Action;
            let converted = |source: &crate::value::ValueSource| {
                matches!(
                    source,
                    crate::value::ValueSource::InputArgument {
                        convert: Some(_),
                        ..
                    }
                )
            };
            actions.iter().any(|a| match a {
                Action::Obs { .. }
                | Action::HttpRequest(_)
                | Action::Midi(_)
                | Action::Keyboard(_) => true,
                Action::Loop { count, actions } => {
                    converted(count) || needs_versioned_update(actions)
                }
                Action::Wait { duration_ms } => converted(duration_ms),
                Action::Osc { arguments, .. } => arguments.iter().any(converted),
                Action::CallChain { .. } | Action::StopAllChains => false,
            })
        }
        !cfg.requires_http_v1()
            && cfg.keyboard.is_none()
            && !cfg.keyboard_output.enabled
            && cfg.midi == Default::default()
            && cfg.obs == Default::default()
            && !cfg
                .chains
                .iter()
                .any(|c| needs_versioned_update(&c.actions))
    };
    let path = folder.join("config.json");
    let disk = fs::read_to_string(&path)?;
    if !legacy(candidate.config())
        || !legacy(
            ValidatedConfig::from_json(&disk)
                .map_err(io::Error::other)?
                .config(),
        )
    {
        return Err(io::Error::other(
            "OBS, MIDI or conversion requires an explicit configuration update",
        ));
    }
    publish(
        folder,
        &folder.join(format!("{}.tmp", Uuid::new_v4())),
        json,
        true,
        || {
            if fs::read_to_string(&path)? == disk {
                Ok(())
            } else {
                Err(io::Error::other("configuration changed"))
            }
        },
    )
}

pub fn load(folder: &Path) -> io::Result<ValidatedConfig> {
    load_with_temp(folder, || format!("{}.tmp", Uuid::new_v4()), || {})
}

pub fn read(folder: &Path) -> io::Result<ValidatedConfig> {
    ValidatedConfig::from_json(&fs::read_to_string(folder.join("config.json"))?)
        .map_err(io::Error::other)
}

fn load_with_temp(
    folder: &Path,
    temp_name: impl FnOnce() -> String,
    before_publish: impl FnOnce(),
) -> io::Result<ValidatedConfig> {
    fs::create_dir_all(folder)?;
    let path = folder.join("config.json");
    match fs::read_to_string(&path) {
        Ok(text) => ValidatedConfig::from_json(&text).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let initial = RawConfig::default().validate().map_err(io::Error::other)?;
            let temp = folder.join(temp_name());
            let result = publish(folder, &temp, &initial.to_json()?, false, || {
                before_publish();
                Ok(())
            });
            if let Err(err) = result {
                if err.kind() == io::ErrorKind::AlreadyExists {
                    return ValidatedConfig::from_json(&fs::read_to_string(path)?)
                        .map_err(io::Error::other);
                }
                return Err(err);
            }
            Ok(initial)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protection_failure_and_late_conflict_preserve_existing_secrets() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let config = load(&dir).unwrap().to_json().unwrap();
        let file = dir.join("config.json");
        let mut disk = RawConfig::default();
        disk.obs.password_dpapi = Some(crate::obs::Protected("old-opaque-marker".into()));
        let original = serde_json::to_string(&disk).unwrap();
        fs::write(&file, &original).unwrap();
        let base = revision(original.as_bytes()).unwrap();
        let edit = || {
            Some(Edit {
                config: config.clone(),
                secret: serde_json::from_str(
                    r#"{"action":"replace","password":"unique-plain-marker"}"#,
                )
                .unwrap(),
            })
        };
        let failure = prepare_with(
            &dir,
            &base,
            edit(),
            |_| Ok(()),
            |_, _| Err(crate::obs::Failure::Protect),
            |_| panic!("published after protection failure"),
        );
        assert!(matches!(failure, Err(ApplyError::Prepare(_))));
        assert!(fs::read_to_string(&file).unwrap() == original);
        let external = format!("{original}\n");
        let result = prepare_with(
            &dir,
            &base,
            edit(),
            |_| Ok(()),
            crate::obs::Password::seal,
            |temp| {
                let text = fs::read_to_string(temp).unwrap();
                assert!(
                    !text.contains("unique-plain-marker") && !text.contains("old-opaque-marker")
                );
                assert!(
                    ValidatedConfig::from_json(&text)
                        .unwrap()
                        .config()
                        .obs
                        .password_dpapi
                        .is_some()
                );
                fs::write(&file, &external).unwrap();
            },
        );
        assert!(matches!(result, Err(ApplyError::Conflict)));
        assert!(fs::read_to_string(&file).unwrap() == external);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn failed_partial_write_or_sync_never_publishes() {
        let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let original = load(&folder).unwrap().to_json().unwrap();
        for stage in ["write", "sync"] {
            let temporary = folder.join("owned.tmp");
            let err = publish_with(
                &folder,
                &temporary,
                true,
                |file| {
                    if stage == "write" {
                        file.write_all(b"{")?
                    } else {
                        file.write_all(original.replace("19000", "19001").as_bytes())?
                    }
                    Err(io::Error::other(stage))
                },
                || panic!("incomplete temporary reached publication"),
            )
            .unwrap_err();
            assert_eq!(err.to_string(), stage);
            assert!(!temporary.exists());
            assert_eq!(
                fs::read_to_string(folder.join("config.json")).unwrap(),
                original
            );
        }
        fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn delayed_publish_leaves_old_then_complete_new_json() {
        let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let old = load(&folder).unwrap().to_json().unwrap();
        let next = old.replace("19000", "19001");
        let (dir, text) = (folder.clone(), next.clone());
        let (ready, wait) = std::sync::mpsc::channel();
        let (go, continue_now) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            publish(&dir, &dir.join("owned.tmp"), &text, true, || {
                ready.send(()).unwrap();
                continue_now.recv().unwrap();
                Ok(())
            })
        });
        wait.recv().unwrap();
        assert_eq!(read(&folder).unwrap().to_json().unwrap(), old);
        go.send(()).unwrap();
        worker.join().unwrap().unwrap();
        assert_eq!(read(&folder).unwrap().to_json().unwrap(), next);
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn validated_save_replaces_only_complete_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let cfg = load(&folder).unwrap();
        let path = folder.join("config.json");
        let original = fs::read_to_string(&path).unwrap();
        let next = format!("{}\n", cfg.to_json().unwrap());
        assert!(save(&folder, "invalid").is_err());
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(save(&folder, &next).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        drop(lock);
        save(&folder, &next).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), next);
        fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn concurrent_valid_config_wins_initial_publish() {
        let root = std::env::temp_dir().join(format!("ChainHub-{}", Uuid::new_v4()));
        let path = root.join("config.json");
        let winner = include_str!("../docs/phase1-technical-design.md")
            .split("```json")
            .nth(2)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let actual = load_with_temp(
            &root,
            || "candidate.tmp".into(),
            || fs::write(&path, winner).unwrap(),
        )
        .unwrap();
        assert_ne!(actual.config(), &RawConfig::default());
        assert_eq!(
            actual.config(),
            ValidatedConfig::from_json(winner).unwrap().config()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), winner);
        assert!(!root.join("candidate.tmp").exists());
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn initial_generation_does_not_clobber_other_files() {
        let root = std::env::temp_dir().join(format!("ChainHub-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let occupied = root.join("collision.tmp");
        fs::write(&occupied, b"other writer").unwrap();
        assert!(load_with_temp(&root, || "collision.tmp".into(), || {}).is_err());
        assert_eq!(fs::read(&occupied).unwrap(), b"other writer");
        assert!(!root.join("config.json").exists());
        let path = root.join("config.json");
        let result = load_with_temp(
            &root,
            || "candidate.tmp".into(),
            || fs::write(&path, b"concurrent writer").unwrap(),
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"concurrent writer");
        assert!(!root.join("candidate.tmp").exists());
        fs::remove_file(path).unwrap();
        fs::remove_file(occupied).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn existing_and_unreadable_files_are_preserved() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("ChainHub-{}", Uuid::new_v4()));
        let original = load(&root).unwrap();
        let path = root.join("config.json");
        let bytes = fs::read(&path).unwrap();
        assert_eq!(load(&root).unwrap().config(), original.config());
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(load(&root).is_err());
        drop(locked);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::write(&path, b"broken").unwrap();
        assert!(load(&root).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
