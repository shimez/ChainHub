use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub(super) struct Files {
    folder: PathBuf,
    max: u64,
    current: Option<(File, u64)>,
    // Resume the failing operation instead of deleting the oldest file again.
    rotating: Option<u8>,
    checked: bool,
    rollback: Option<u64>,
}
impl Files {
    pub(super) fn new(folder: PathBuf, max: u64) -> Self {
        Self {
            folder,
            max,
            current: None,
            rotating: None,
            checked: false,
            rollback: None,
        }
    }
    fn path(&self, n: u8) -> PathBuf {
        if n == 0 {
            self.folder.join("chainhub.log")
        } else {
            self.folder.join(format!("chainhub.log.{n}"))
        }
    }
    fn open(&mut self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        if let Some(offset) = self.rollback {
            let file = OpenOptions::new().write(true).open(self.path(0))?;
            if file.metadata()?.len() < offset {
                return Err(io::Error::other("log shortened during repair"));
            }
            file.set_len(offset)?;
            self.rollback = None;
        }
        if !self.checked {
            for n in 0..=4 {
                check_file(&self.path(n), self.max, n == 0)?;
            }
            self.checked = true;
        }
        while let Some(n) = self.rotating {
            let result = if n == 4 {
                fs::remove_file(self.path(n))
            } else {
                fs::rename(self.path(n), self.path(n + 1))
            };
            if let Err(e) = result
                && e.kind() != io::ErrorKind::NotFound
            {
                return Err(e);
            }
            self.rotating = n.checked_sub(1);
        }
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.path(0))?;
        let len = file.metadata()?.len();
        self.current = Some((file, len));
        Ok(())
    }
    fn write_line(
        &mut self,
        line: &[u8],
        append: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        if line.len() as u64 > self.max {
            return Err(io::Error::other("entry exceeds file limit"));
        }
        if self.current.is_none() {
            self.open()?;
        }
        if self
            .current
            .as_ref()
            .unwrap()
            .1
            .saturating_add(line.len() as u64)
            > self.max
        {
            self.current.take();
            self.rotating = Some(4);
            self.open()?;
        }
        let (file, len) = self.current.as_mut().unwrap();
        if let Err(e) = append(file, line) {
            self.rollback = Some(*len);
            self.current.take();
            return Err(e);
        }
        *len += line.len() as u64;
        Ok(line.len())
    }
}
// Keep the oldest complete records already inside the budget. Truncating a
// suffix needs neither a second copy of an oversized file nor a backup chain.
fn check_file(path: &Path, max: u64, current: bool) -> io::Result<()> {
    let metadata = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !metadata.is_file() || metadata.len() == 0 || (!current && metadata.len() <= max) {
        return Ok(());
    }
    let mut file = File::open(path)?;
    let mut end = metadata.len().min(max);
    let mut buf = [0; 4096];
    while end > 0 {
        let n = end.min(buf.len() as u64) as usize;
        end -= n as u64;
        file.seek(SeekFrom::Start(end))?;
        file.read_exact(&mut buf[..n])?;
        if let Some(i) = buf[..n].iter().rposition(|&c| c == b'\n') {
            end += i as u64 + 1;
            break;
        }
    }
    drop(file);
    if end != metadata.len() {
        OpenOptions::new().write(true).open(path)?.set_len(end)?
    }
    Ok(())
}
impl Write for Files {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.write_line(line, |f, b| f.write_all(b))
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some((file, _)) = &mut self.current
            && let Err(e) = file.flush()
        {
            self.current.take();
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_limit_history_gaps_restart_and_rename_retry() {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut files = Files::new(folder.clone(), 8);
        for n in 0..6 {
            files.write_all(&[n; 7]).unwrap();
            files.write_all(b"\n").unwrap();
            assert_eq!(fs::metadata(files.path(0)).unwrap().len(), 8);
        }
        drop(files);
        let mut files = Files::new(folder.clone(), 8);
        for n in 0..=4 {
            assert_eq!(
                fs::read(files.path(n)).unwrap(),
                [&[5 - n; 7][..], b"\n"].concat()
            );
        }
        fs::remove_file(files.path(2)).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(files.path(1))
            .unwrap();
        assert!(files.write_all(b"next\n").is_err());
        assert_eq!(
            fs::read(files.path(0)).unwrap(),
            [&[5; 7][..], b"\n"].concat()
        );
        drop(lock);
        files.write_all(b"next\n").unwrap();
        assert_eq!(
            fs::read(files.path(4)).unwrap(),
            [&[2; 7][..], b"\n"].concat()
        );
        assert!(!files.path(3).exists());
        assert_eq!(fs::read(files.path(0)).unwrap(), b"next\n");
        drop(files);
        fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn oversized_managed_files_keep_complete_records_within_budget() {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&folder).unwrap();
        let mut files = Files::new(folder.clone(), 5 * 1024 * 1024);
        let mut legacy = vec![b'x'; 5 * 1024 * 1024 - 10];
        legacy.push(b'\n');
        let prefix = legacy.len();
        legacy.extend_from_slice("discarded suffix 雪\n".as_bytes());
        for n in 0..=4 {
            fs::write(files.path(n), &legacy).unwrap();
        }
        use std::os::windows::fs::OpenOptionsExt;
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(files.path(2))
            .unwrap();
        assert!(files.write_all(b"new\n").is_err());
        assert_eq!(
            fs::metadata(files.path(2)).unwrap().len(),
            legacy.len() as u64
        );
        drop(lock);
        files.write_all(b"new\n").unwrap();
        for n in 1..=4 {
            assert_eq!(fs::read(files.path(n)).unwrap(), legacy[..prefix]);
        }
        assert_eq!(
            fs::read(files.path(0)).unwrap(),
            [&legacy[..prefix], b"new\n"].concat()
        );
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 5);
        drop(files);
        fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn partial_utf8_and_failed_rollback_never_merge_lines() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut files = Files::new(folder.clone(), 128);
        files.write_all(b"original\n").unwrap();
        assert!(
            files
                .write_line("雪\n".as_bytes(), |f, b| {
                    f.write_all(&b[..2])?;
                    Err(io::Error::other("partial"))
                })
                .is_err()
        );
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(files.path(0))
            .unwrap();
        assert!(files.write_all(b"summary\n").is_err());
        assert_eq!(files.rollback, Some(9));
        drop(lock);
        files.write_all(b"summary\n").unwrap();
        files.write_all(b"after\n").unwrap();
        assert_eq!(
            fs::read_to_string(files.path(0)).unwrap(),
            "original\nsummary\nafter\n"
        );
        drop(files);
        fs::remove_dir_all(folder).unwrap();
    }
}
