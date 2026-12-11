use std::{
    fmt::{self, Write as FmtWrite},
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct Entry {
    line: Box<[u8]>,
    bytes: Arc<AtomicUsize>,
    slots: Arc<AtomicUsize>,
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.bytes.fetch_sub(self.line.len(), Ordering::Relaxed);
        self.slots.fetch_sub(1, Ordering::Relaxed);
    }
}
pub struct Log {
    tx: mpsc::SyncSender<Entry>,
    bytes: Arc<AtomicUsize>,
    limit: usize,
    slots: Arc<AtomicUsize>,
    max_slots: usize,
    pub dropped: u64,
    done: mpsc::Receiver<()>,
}
impl Log {
    pub fn open(
        folder: PathBuf,
        on_error: impl Fn(io::Error) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(
            1024,
            1024 * 1024,
            move || {
                fs::create_dir_all(&folder)?;
                fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(folder.join("chainhub.log"))
            },
            on_error,
        )
    }
    fn start<W: Write + 'static>(
        slots: usize,
        limit: usize,
        open: impl FnOnce() -> io::Result<W> + Send + 'static,
        on_error: impl Fn(io::Error) + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Entry>(slots);
        let (end, done) = mpsc::channel();
        thread::Builder::new()
            .name("ChainHub log".into())
            .spawn(move || {
                let result = (|| {
                    let mut writer = open()?;
                    for entry in rx {
                        writer.write_all(&entry.line)?;
                    }
                    writer.flush()
                })();
                if let Err(err) = result {
                    on_error(err)
                }
                let _ = end.send(());
            })?;
        Ok(Self {
            tx,
            bytes: Arc::default(),
            limit,
            slots: Arc::default(),
            max_slots: slots,
            dropped: 0,
            done,
        })
    }
    pub fn record(&mut self, level: &str, component: &str, message: impl fmt::Display) {
        if !self.try_record(level, component, message) {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
    fn try_record(&mut self, level: &str, component: &str, message: impl fmt::Display) -> bool {
        // Only this producer can increase either counter. The consumer can only release.
        let available = self.limit - self.bytes.load(Ordering::Relaxed);
        if available < 64 || self.slots.load(Ordering::Relaxed) >= self.max_slots {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let render = |out: &mut Line<'_>| -> fmt::Result {
            write!(
                out,
                "time_ms={now} level={level} component={component} message=\""
            )?;
            write!(Escaped(out), "{message}")?;
            out.write_str("\"\n")
        };
        let mut measure = Line {
            buffer: None,
            len: 0,
            limit: available,
        };
        if render(&mut measure).is_err() {
            return false;
        }
        let size = measure.len;
        self.bytes.fetch_add(size, Ordering::Relaxed);
        self.slots.fetch_add(1, Ordering::Relaxed);
        let mut entry = Entry {
            line: vec![0; size].into_boxed_slice(),
            bytes: self.bytes.clone(),
            slots: self.slots.clone(),
        };
        let mut actual = Line {
            buffer: Some(&mut entry.line),
            len: 0,
            limit: size,
        };
        render(&mut actual).is_ok() && actual.len == size && self.tx.try_send(entry).is_ok()
    }
    pub fn finish(self, deadline: Duration) -> bool {
        drop(self.tx);
        self.done.recv_timeout(deadline).is_ok()
    }
}

// First pass counts bytes without allocating; second pass writes to the exact reservation.
struct Line<'a> {
    buffer: Option<&'a mut [u8]>,
    len: usize,
    limit: usize,
}
impl FmtWrite for Line<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.limit - self.len {
            return Err(fmt::Error);
        }
        let end = self.len + s.len();
        if let Some(buf) = &mut self.buffer {
            buf[self.len..end].copy_from_slice(s.as_bytes());
        }
        self.len = end;
        Ok(())
    }
}
struct Escaped<'a, 'b>(&'a mut Line<'b>);
impl FmtWrite for Escaped<'_, '_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut start = 0;
        for (i, c) in s.char_indices() {
            if i - start > self.0.limit - self.0.len {
                return Err(fmt::Error);
            }
            if c.is_control() || matches!(c, '"' | '\\') {
                self.0.write_str(&s[start..i])?;
                write!(self.0, "{}", c.escape_debug())?;
                start = i + c.len_utf8();
            }
        }
        self.0.write_str(&s[start..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_details_are_dropped_without_retaining_budget() {
        let mut log = Log::start(1, 1024, || Ok(io::sink()), |_| {}).unwrap();
        let values = vec![true; 65_000];
        log.record("DEBUG", "osc", format_args!("{values:?}"));
        log.record("ERROR", "config", "x\n".repeat(65536));
        assert_eq!(log.dropped, 2);
        assert_eq!(log.bytes.load(Ordering::Relaxed), 0);
        assert_eq!(log.slots.load(Ordering::Relaxed), 0);
        let mut bytes = [0; 64];
        let mut line = Line {
            buffer: Some(&mut bytes),
            len: 0,
            limit: 64,
        };
        Escaped(&mut line).write_str("x\n\r\t\"\\\0雪").unwrap();
        let n = line.len;
        assert_eq!(&bytes[..n], "x\\n\\r\\t\\\"\\\\\\0雪".as_bytes());
        log.record("INFO", "test", "next");
        assert!(log.finish(Duration::from_secs(1)));
    }
    #[test]
    fn stalled_writer_bounds_count_bytes_and_exit() {
        for (slots, bytes) in [(2, 65536), (1024, 1024)] {
            let (unblock, wait) = mpsc::channel::<()>();
            let mut log = Log::start(
                slots,
                bytes,
                move || {
                    let _ = wait.recv();
                    Ok(io::sink())
                },
                |_| {},
            )
            .unwrap();
            let message = if slots == 2 {
                "x".into()
            } else {
                "x".repeat(120)
            };
            for _ in 0..20 {
                log.record("INFO", "test", &message);
            }
            let accepted = 20 - log.dropped;
            if slots == 2 {
                assert_eq!(accepted, 2)
            } else {
                assert!((1..20).contains(&accepted))
            }
            assert!(log.bytes.load(Ordering::Relaxed) <= bytes);
            assert!(!log.finish(Duration::from_millis(10)));
            drop(unblock);
        }
    }
}
