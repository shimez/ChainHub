use crate::config::{RawConfig, ValidatedConfig};
use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};

pub enum Request {
    Reload,
    Save {
        base_generation: u64,
        json: String,
        reply: tokio::sync::oneshot::Sender<io::Result<()>>,
    },
}
fn publish(
    folder: &Path,
    temp: &Path,
    content: &str,
    replace: bool,
    before_publish: impl FnOnce(),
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
    before_publish: impl FnOnce(),
) -> io::Result<()> {
    let mut file = fs::File::create_new(temp)?;
    let result = (|| {
        write_and_sync(&mut file)?;
        drop(file);
        before_publish();
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        if unsafe {
            MoveFileExW(
                wide(temp).as_ptr(),
                wide(&folder.join("config.json")).as_ptr(),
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
    ValidatedConfig::from_json(json).map_err(io::Error::other)?;
    publish(
        folder,
        &folder.join(format!("{}.tmp", Uuid::new_v4())),
        json,
        true,
        || {},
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
            let result = publish(folder, &temp, &initial.to_json()?, false, before_publish);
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
