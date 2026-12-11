mod rotation;
use std::{
    fmt::{self, Write as FmtWrite},
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct Loss {
    count: AtomicU64,
    reported: AtomicU64,
    first: AtomicU64,
    last: AtomicU64,
}
fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl Loss {
    fn add(&self) {
        let now = millis();
        // Each reason has exactly one producer. Acknowledge only a successfully
        // written summary; new losses during I/O belong to the same interval.
        if self.count.load(Ordering::Relaxed) == self.reported.load(Ordering::Acquire) {
            self.first.store(now, Ordering::Relaxed);
        }
        self.last.store(now, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Release);
    }
}
#[derive(Default)]
struct Losses {
    #[cfg(test)]
    before_summary: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
    detail: Loss,
    important: Loss,
    io: Loss,
}
#[derive(Clone)]
pub struct Metrics {
    losses: Arc<Losses>,
    slots: Arc<AtomicUsize>,
    bytes: Arc<AtomicUsize>,
}
impl Metrics {
    pub fn snapshot(&self) -> (usize, usize, u64, bool) {
        let mut total = 0;
        let mut dropping = false;
        for reason in [&self.losses.detail, &self.losses.important, &self.losses.io] {
            let n = reason.count.load(Ordering::Acquire);
            total += n;
            dropping |= n > reason.reported.load(Ordering::Acquire);
        }
        (
            self.slots.load(Ordering::Relaxed),
            self.bytes.load(Ordering::Relaxed),
            total,
            dropping,
        )
    }
}
impl Losses {
    fn summarize(&self, writer: &mut impl Write) -> io::Result<bool> {
        #[cfg(test)]
        if let Some(gate) = self.before_summary.lock().unwrap().take() {
            gate();
        }
        let mut wrote = false;
        for (reason, loss) in [
            ("detail_budget", &self.detail),
            ("important_budget", &self.important),
            ("write_failed", &self.io),
        ] {
            let total = loss.count.load(Ordering::Acquire);
            let count = total - loss.reported.load(Ordering::Relaxed);
            if count == 0 {
                continue;
            }
            let first = loss.first.load(Ordering::Relaxed);
            let last = loss.last.load(Ordering::Relaxed);
            let line = format!(
                "time_ms={} level=WARN component=log message=\"omitted={count} reason={reason} first_ms={first} last_ms={last}\"\n",
                millis()
            );
            writer.write_all(line.as_bytes())?;
            writer.flush()?;
            // Only the writer consumes counts; concurrent losses remain for its next pass.
            loss.reported.store(total, Ordering::Release);
            wrote = true;
        }
        Ok(wrote)
    }
}

struct Entry {
    line: Box<[u8]>,
    bytes: Arc<AtomicUsize>,
    slots: Arc<AtomicUsize>,
}
// Preserve the Normal event stream (including matched triggers). Invalid
// datagrams can produce one warning per packet, so share the detail budget.
fn uses_detail_budget(level: &str, component: &str) -> bool {
    level == "DEBUG" || (level == "WARN" && component == "osc")
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.bytes.fetch_sub(self.line.len(), Ordering::Relaxed);
        self.slots.fetch_sub(1, Ordering::Relaxed);
    }
}
pub struct Log {
    // None is a coalesced summary request, with one reserved channel slot.
    tx: mpsc::SyncSender<Option<Entry>>,
    wake_pending: Arc<AtomicBool>,
    pub on_drop: Box<dyn Fn()>,
    bytes: Arc<AtomicUsize>,
    limit: usize,
    slots: Arc<AtomicUsize>,
    max_slots: usize,
    pub dropped: u64,
    done: mpsc::Receiver<()>,
    losses: Arc<Losses>,
    worker: thread::JoinHandle<()>,
    next_detail: u64,
}
impl Log {
    #[cfg(test)]
    pub(crate) fn gate_empty_summary(&self, gate: impl FnOnce() + Send + 'static) {
        *self.losses.before_summary.lock().unwrap() = Some(Box::new(gate));
        self.tx.try_send(None).unwrap();
    }
    pub fn metrics(&self) -> Metrics {
        Metrics {
            losses: self.losses.clone(),
            slots: self.slots.clone(),
            bytes: self.bytes.clone(),
        }
    }
    pub fn open(
        folder: PathBuf,
        health: impl Fn(Option<io::Error>) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(
            1024,
            1024 * 1024,
            move || Ok(rotation::Files::new(folder, 5 * 1024 * 1024)),
            health,
        )
    }
    fn start<W: Write + 'static>(
        slots: usize,
        limit: usize,
        open: impl FnOnce() -> io::Result<W> + Send + 'static,
        health: impl Fn(Option<io::Error>) + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Option<Entry>>(slots + 1);
        let wake_pending = Arc::new(AtomicBool::new(false));
        let pending = wake_pending.clone();
        let (end, done) = mpsc::channel();
        let losses = Arc::<Losses>::default();
        let report = losses.clone();
        let worker = thread::Builder::new()
            .name("ChainHub log".into())
            .spawn(move || {
                let result = (|| {
                    let mut writer = open()?;
                    let mut retry: Option<Instant> = None;
                    let mut delay = Duration::from_secs(1);
                    loop {
                        let entry = if let Some(deadline) = retry {
                            if Instant::now() < deadline {
                                match rx.recv_timeout(
                                    deadline.saturating_duration_since(Instant::now()),
                                ) {
                                    Ok(Some(_)) => {
                                        report.io.add();
                                        continue;
                                    }
                                    Ok(None) => {
                                        pending.swap(false, Ordering::AcqRel);
                                        continue;
                                    }
                                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                                }
                            }
                            None
                        } else {
                            match rx.recv() {
                                Ok(Some(entry)) => Some(entry),
                                Ok(None) => {
                                    pending.swap(false, Ordering::AcqRel);
                                    None
                                }
                                Err(_) => break,
                            }
                        };
                        let result = (|| {
                            if let Some(ref entry) = entry {
                                writer
                                    .write_all(&entry.line)
                                    .and_then(|_| writer.flush())
                                    .inspect_err(|_| report.io.add())?;
                            }
                            if entry.is_none() && report.summarize(&mut writer)? && retry.is_none()
                            {
                                health(None);
                            }
                            Ok::<_, io::Error>(())
                        })();
                        match result {
                            Ok(()) => {
                                if retry.take().is_some() {
                                    health(None)
                                }
                                delay = Duration::from_secs(1);
                            }
                            Err(e) => {
                                health(Some(e));
                                retry = Some(Instant::now() + delay);
                                delay = (delay * 2).min(Duration::from_secs(30));
                            }
                        }
                    }
                    if retry.is_none() {
                        report.summarize(&mut writer)?;
                        writer.flush()?
                    }
                    Ok::<_, io::Error>(())
                })();
                if let Err(e) = result {
                    health(Some(e));
                }
                let _ = end.send(());
            })?;
        Ok(Self {
            tx,
            wake_pending,
            on_drop: Box::new(|| {}),
            bytes: Arc::default(),
            limit,
            slots: Arc::default(),
            max_slots: slots,
            dropped: 0,
            done,
            losses,
            worker,
            next_detail: 0,
        })
    }
    pub fn record(&mut self, level: &str, component: &str, message: impl fmt::Display) {
        if !self.try_record(level, component, &message, level == "DEBUG") {
            self.dropped = self.dropped.saturating_add(1);
            if uses_detail_budget(level, component) {
                self.losses.detail.add()
            } else {
                self.losses.important.add()
            }
            if !self.wake_pending.swap(true, Ordering::AcqRel) {
                // At most max_slots data entries and one wake can exist. A full
                // channel here would contradict the admission invariant.
                if self.tx.try_send(None).is_ok() {
                    (self.on_drop)();
                }
            }
        }
    }
    fn try_record(
        &mut self,
        level: &str,
        component: &str,
        message: &dyn fmt::Display,
        split: bool,
    ) -> bool {
        // Only this producer can increase either counter. The consumer can only release.
        let detail = uses_detail_budget(level, component);
        let byte_limit = if detail {
            self.limit - self.limit / 8
        } else {
            self.limit
        };
        let slot_limit = if detail {
            self.max_slots - self.max_slots / 8
        } else {
            self.max_slots
        };
        let available = byte_limit.saturating_sub(self.bytes.load(Ordering::Relaxed));
        if available < 64 || self.slots.load(Ordering::Relaxed) >= slot_limit {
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
            limit: if split {
                available.min(8192)
            } else {
                available
            },
        };
        if render(&mut measure).is_err() {
            if split && available >= 8192 {
                self.next_detail += 1;
                let id = self.next_detail;
                let mut parts = Parts {
                    buf: [0; 2048],
                    used: 0,
                    part: 0,
                };
                let mut emit = |n, data: &str| {
                    self.try_record(
                        level,
                        component,
                        &format_args!("detail={id} part={n} {data}"),
                        false,
                    )
                };
                let result = write!(PartWriter(&mut parts, &mut emit), "{message}");
                return result.is_ok() && parts.flush(&mut emit).is_ok();
            }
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
        render(&mut actual).is_ok() && actual.len == size && self.tx.try_send(Some(entry)).is_ok()
    }
    pub fn finish(self, deadline: Duration) -> bool {
        drop(self.tx);
        self.done.recv_timeout(deadline).is_ok() && self.worker.join().is_ok()
    }
}

struct Parts {
    buf: [u8; 2048],
    used: usize,
    part: usize,
}
impl Parts {
    fn flush(&mut self, emit: &mut dyn FnMut(usize, &str) -> bool) -> fmt::Result {
        if self.used == 0 {
            return Ok(());
        }
        if self.part >= 512
            || !emit(
                self.part,
                std::str::from_utf8(&self.buf[..self.used]).map_err(|_| fmt::Error)?,
            )
        {
            return Err(fmt::Error);
        }
        self.used = 0;
        self.part += 1;
        Ok(())
    }
}
struct PartWriter<'a>(&'a mut Parts, &'a mut dyn FnMut(usize, &str) -> bool);
impl FmtWrite for PartWriter<'_> {
    fn write_str(&mut self, mut s: &str) -> fmt::Result {
        while !s.is_empty() {
            let mut n = s.len().min(self.0.buf.len() - self.0.used);
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            if n == 0 {
                self.0.flush(self.1)?;
                continue;
            }
            let end = self.0.used + n;
            self.0.buf[self.0.used..end].copy_from_slice(&s.as_bytes()[..n]);
            self.0.used = end;
            s = &s[n..];
        }
        Ok(())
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
    fn priority_follows_event_severity_not_component() {
        let (resume, wait) = mpsc::channel();
        let mut log = Log::start(
            32,
            65536,
            move || {
                wait.recv().unwrap();
                Ok(io::sink())
            },
            |_| {},
        )
        .unwrap();
        for _ in 0..28 {
            log.record("WARN", "osc", "invalid packet");
        }
        log.record("DEBUG", "engine", "details");
        log.record("WARN", "osc", "invalid packet");
        assert_eq!(log.dropped, 2);
        for (level, component) in [
            ("INFO", "trigger"),
            ("ERROR", "osc"),
            ("ERROR", "trigger"),
            ("INFO", "engine"),
        ] {
            log.record(level, component, "important");
        }
        assert_eq!(log.slots.load(Ordering::Relaxed), 32);
        assert_eq!(log.dropped, 2);
        log.record("ERROR", "osc", "full");
        assert_eq!(log.dropped, 3);
        resume.send(()).unwrap();
        assert!(log.finish(Duration::from_secs(2)));
    }
    #[test]
    fn failed_summary_does_not_report_already_written_entry_as_missing() {
        struct Writer {
            failed: bool,
        }
        impl Write for Writer {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if !self.failed && b.windows(8).any(|w| w == b"omitted=") {
                    self.failed = true;
                    return Err(io::Error::other("summary write failure"));
                }
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = mpsc::channel();
        let mut log = Log::start(
            8,
            1024,
            || Ok(Writer { failed: false }),
            move |e| tx.send(e.is_some()).unwrap(),
        )
        .unwrap();
        log.record("INFO", "engine", "delivered");
        log.record("DEBUG", "osc", "x".repeat(1024));
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        assert!(!rx.recv_timeout(Duration::from_secs(3)).unwrap());
        assert_eq!(log.metrics().snapshot(), (0, 0, 1, false));
        assert!(log.finish(Duration::from_secs(1)));
    }
    #[test]
    fn rejection_during_last_summary_wakes_idle_writer_again() {
        struct Gate {
            first: bool,
            entered: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
            lines: Vec<String>,
        }
        impl Write for Gate {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                let line = std::str::from_utf8(b).unwrap().to_owned();
                if line.contains("omitted=") {
                    assert!(line.contains("omitted=1 reason=detail_budget"));
                    if self.first {
                        assert_eq!(self.lines.len(), 1);
                        self.first = false;
                        self.entered.send(()).unwrap();
                        self.resume.recv().unwrap();
                    }
                }
                self.lines.push(line);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (at, paused) = mpsc::channel();
        let (go, resume) = mpsc::channel();
        let (signal, changed) = mpsc::channel();
        let rejected = signal.clone();
        let mut log = Log::start(
            8,
            1024,
            move || {
                Ok(Gate {
                    first: true,
                    entered: at,
                    resume,
                    lines: Vec::new(),
                })
            },
            move |e| {
                assert!(e.is_none());
                signal.send("summary").unwrap()
            },
        )
        .unwrap();
        log.on_drop = Box::new(move || rejected.send("drop").unwrap());
        log.record("INFO", "engine", "last entry");
        log.record("DEBUG", "osc", "x".repeat(2000));
        paused.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(changed.recv().unwrap(), "drop");
        assert!(log.metrics().snapshot().3);
        log.record("DEBUG", "osc", "y".repeat(2000));
        assert_eq!(
            changed.recv_timeout(Duration::from_secs(2)).unwrap(),
            "drop"
        );
        go.send(()).unwrap();
        for _ in 0..2 {
            assert_eq!(
                changed.recv_timeout(Duration::from_secs(2)).unwrap(),
                "summary"
            )
        }
        assert_eq!(log.metrics().snapshot(), (0, 0, 2, false));
        assert!(log.finish(Duration::from_secs(1)));
    }
    #[test]
    fn write_and_flush_faults_recover_without_new_input() {
        struct Flaky {
            failed: bool,
            flush_fault: bool,
            output: Arc<std::sync::Mutex<Vec<u8>>>,
        }
        impl Write for Flaky {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if !self.flush_fault && !self.failed {
                    self.failed = true;
                    return Err(io::Error::other("write fault"));
                }
                self.output.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                if self.flush_fault && !self.failed {
                    self.failed = true;
                    return Err(io::Error::other("flush fault"));
                }
                Ok(())
            }
        }
        for flush_fault in [false, true] {
            let (tx, rx) = mpsc::channel();
            let output = Arc::<std::sync::Mutex<Vec<u8>>>::default();
            let sink = Flaky {
                flush_fault,
                failed: false,
                output: output.clone(),
            };
            let mut log = Log::start(
                16,
                8192,
                move || Ok(sink),
                move |err| tx.send(err.is_some()).unwrap(),
            )
            .unwrap();
            log.record("ERROR", "config", "first");
            assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
            assert!(!rx.recv_timeout(Duration::from_secs(3)).unwrap());
            log.record("INFO", "engine", "after");
            assert!(log.finish(Duration::from_secs(1)));
            let lines = String::from_utf8(output.lock().unwrap().clone()).unwrap();
            assert!(lines.contains("omitted=1 reason=write_failed first_ms="));
            assert!(lines.contains("message=\"after\""));
        }
    }
    #[test]
    fn details_cannot_consume_important_reserve() {
        for (slots, bytes, payload) in [(16, 65536, 8), (1024, 8192, 512)] {
            let (resume, wait) = mpsc::channel();
            let mut log = Log::start(
                slots,
                bytes,
                move || {
                    wait.recv().unwrap();
                    Ok(io::sink())
                },
                |_| {},
            )
            .unwrap();
            let detail = "x".repeat(payload);
            while log.dropped == 0 {
                log.record("DEBUG", "osc", &detail);
            }
            let metrics = log.metrics();
            let (s, b, _, _) = metrics.snapshot();
            assert!(s <= slots - slots / 8 && b <= bytes - bytes / 8);
            let dropped = log.dropped;
            log.record("ERROR", "config", "important");
            assert_eq!(log.dropped, dropped);
            while log.dropped == dropped {
                log.record("INFO", "engine", "done")
            }
            let (s, b, _, _) = metrics.snapshot();
            assert!(s <= slots && b <= bytes);
            println!(
                "limits={slots}/{bytes} occupied={s}/{b} dropped={}",
                log.dropped
            );
            resume.send(()).unwrap();
            assert!(log.finish(Duration::from_secs(2)));
        }
    }
    #[test]
    fn split_detail_is_ordered_and_correlated() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut log = Log::open(dir.clone(), |_| {}).unwrap();
        log.record("DEBUG", "engine", "雪".repeat(9000));
        assert!(log.finish(Duration::from_secs(2)));
        let output = std::fs::read_to_string(dir.join("chainhub.log")).unwrap();
        for (n, line) in output.lines().enumerate() {
            assert!(line.contains(&format!("detail=1 part={n} ")));
        }
        assert_eq!(output.matches('雪').count(), 9000);
        std::fs::remove_dir_all(dir).unwrap();
    }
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
