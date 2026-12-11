use chainhub::config::{RawConfig, ValidatedConfig};
use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

pub fn load(folder: &Path) -> io::Result<ValidatedConfig> {
    load_with_temp(folder, || format!("{}.tmp", Uuid::new_v4()), || {})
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
            let mut f = fs::File::create_new(&temp)?;
            let result = (|| {
                f.write_all(initial.to_json()?.as_bytes())?;
                f.sync_all()?;
                drop(f);
                before_publish();
                let wide = |p: &Path| {
                    p.as_os_str()
                        .encode_wide()
                        .chain(Some(0))
                        .collect::<Vec<_>>()
                };
                // Unlike rename, MoveFileW refuses to replace a concurrently created file.
                if unsafe { MoveFileW(wide(&temp).as_ptr(), wide(&path).as_ptr()) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            })();
            if let Err(err) = result {
                let _ = fs::remove_file(temp);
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
