use super::action::Entry;
use super::*;
use std::sync::{RwLock, mpsc};

#[derive(Clone, Copy, Debug)]
pub(super) struct Short {
    pub status: u8,
    pub data: [u8; 2],
    len: u8,
}
pub(super) fn short_len(status: u8) -> Option<u8> {
    Some(match status {
        0x80..=0xbf | 0xe0..=0xef | 0xf2 => 3,
        0xc0..=0xdf | 0xf1 | 0xf3 => 2,
        0xf6 | 0xf8 | 0xfa..=0xfc | 0xfe | 0xff => 1,
        _ => return None,
    })
}
fn decode(word: u32) -> Option<Short> {
    let [status, a, b, _] = word.to_le_bytes();
    let len = short_len(status)?;
    if len > 1 && a >= 128 || len > 2 && b >= 128 {
        return None;
    }
    Some(Short {
        status,
        data: [a, b],
        len,
    })
}
impl Short {
    #[cfg(test)]
    pub(super) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != short_len(*bytes.first()?)? as usize
            || bytes[1..].iter().any(|b| *b >= 128)
        {
            return None;
        }
        let mut data = [0; 2];
        data[..bytes.len() - 1].copy_from_slice(&bytes[1..]);
        Some(Self {
            status: bytes[0],
            data,
            len: bytes.len() as u8,
        })
    }

    #[cfg(test)]
    pub(super) fn len(self) -> usize {
        self.len as usize
    }

    pub(super) fn packed(self) -> u32 {
        u32::from_le_bytes([self.status, self.data[0], self.data[1], 0])
            & ((1 << (self.len * 8)) - 1)
    }
}

#[derive(Default)]
struct Counts {
    errors: AtomicUsize,
    long: AtomicUsize,
    stale: AtomicUsize,
    lost: AtomicUsize,
    depth: AtomicUsize,
    peak: AtomicUsize,
}
struct Input {
    active: bool,
    key: usize,
    generation: u64,
    tx: mpsc::SyncSender<(u64, u32, u32)>,
    counts: Arc<Counts>,
    notify: Arc<Notify>,
}
// No raw context pointer crosses the FFI boundary. A read guard pins both
// the channel and wake target until this callback has returned.
static INPUTS: [RwLock<Option<Input>>; LIMIT] = [const { RwLock::new(None) }; LIMIT];
static SERIAL: AtomicUsize = AtomicUsize::new(1);
pub(super) fn excluded(key: usize, error: bool) {
    if let Ok(slot) = INPUTS[key % LIMIT].try_read()
        && let Some(i) = slot.as_ref().filter(|i| i.active && i.key == key)
    {
        let n = if error {
            &i.counts.errors
        } else {
            &i.counts.long
        };
        n.fetch_add(1, Ordering::Relaxed);
    }
}
pub(super) fn receive(key: usize, word: u32, ms: u32) {
    let Ok(slot) = INPUTS[key % LIMIT].try_read() else {
        return;
    };
    let Some(i) = slot.as_ref().filter(|i| i.active && i.key == key) else {
        return;
    };
    let depth = i.counts.depth.fetch_add(1, Ordering::Relaxed);
    if i.tx.try_send((i.generation, word, ms)).is_err() {
        i.counts.depth.fetch_sub(1, Ordering::Relaxed);
        i.counts.lost.fetch_add(1, Ordering::Relaxed);
    } else {
        i.counts
            .peak
            .fetch_max((depth + 1).min(CAP), Ordering::Relaxed);
        i.notify.notify_one();
    }
}

struct Registration {
    key: usize,
    counts: Arc<Counts>,
    rx: mpsc::Receiver<(u64, u32, u32)>,
}
impl Registration {
    fn new(serial: usize, generation: u64, notify: Arc<Notify>) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(CAP);
        let counts = Arc::<Counts>::default();
        for (n, slot) in INPUTS.iter().enumerate() {
            if slot.read().unwrap().is_some() {
                continue;
            }
            let mut guard = slot.write().unwrap();
            if guard.is_none() {
                let key = serial * LIMIT + n;
                *guard = Some(Input {
                    key,
                    generation,
                    tx,
                    notify,
                    counts: counts.clone(),
                    active: true,
                });
                return Ok(Self { key, counts, rx });
            }
        }
        Err(std::io::Error::other("MIDI input slots exhausted"))
    }
}
fn detach(key: usize) {
    if key == 0 {
        return;
    }
    let mut slot = INPUTS[key % LIMIT].write().unwrap();
    if slot.as_ref().is_some_and(|i| i.key == key) {
        *slot = None
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Opening,
    Ready,
    Sending,
    Stopping,
    Closing,
    Done,
}
enum SendItem {
    Action(Arc<Entry>),
    Thru(Transfer),
}
impl SendItem {
    fn disconnect(&self, started: bool) {
        match self {
            Self::Action(e) => {
                e.finish(Outcome::Disconnected);
            }
            Self::Thru(t) => {
                let count = if started {
                    &t.flow.unknown
                } else {
                    &t.flow.stale
                };
                count.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}
pub(super) struct Progress {
    phase: Phase,
    deadline: Option<Instant>,
    cancelled: bool,
    pub isolated: bool,
    pub released: bool,
    pub error: Option<u32>,
    queue: VecDeque<SendItem>,
    active: Option<SendItem>,
    peak: usize,
    ok: u64,
    failed: u64,
    dropped: u64,
    unsupported: u64,
    sysex: u64,
    undefined: u64,
    pub last: Option<(u32, u32)>,
}
impl Progress {
    fn begin(&mut self, phase: Phase, now: Instant) {
        self.phase = phase;
        self.deadline = match phase {
            Phase::Ready | Phase::Done => None,
            Phase::Sending => Some(now + SECOND),
            _ => Some(now + SECOND * 2),
        };
    }
    fn expire(&mut self, now: Instant) {
        if self.deadline.is_some_and(|t| now >= t) {
            self.deadline = None;
            self.isolated = true;
            self.cancel();
        }
    }
    fn cancel(&mut self) {
        if !self.cancelled
            && let Some(entry) = &self.active
        {
            entry.disconnect(true);
        }
        self.cancelled = true;
        self.drain();
    }
    fn drain(&mut self) {
        self.dropped += self.queue.len() as u64;
        for entry in self.queue.drain(..) {
            entry.disconnect(false);
        }
    }
    pub fn remove(&mut self, entry: &Arc<Entry>) {
        self.queue
            .retain(|e| !matches!(e,SendItem::Action(a) if Arc::ptr_eq(a,entry)));
    }
    fn available(&mut self) -> Result<(), bool> {
        self.expire(Instant::now());
        if self.cancelled || !matches!(self.phase, Phase::Ready | Phase::Sending) {
            Err(false)
        } else if self.queue.len() == CAP {
            Err(true)
        } else {
            Ok(())
        }
    }
}
pub(super) struct Job {
    pub id: Uuid,
    pub port: Port,
    pub generation: u64,
    pub shared: Arc<Mutex<Progress>>,
    pub thread: thread::JoinHandle<()>,
    pub serial: usize,
    last_report: Option<(Instant, u64)>,
    reported_stall: bool,
    input: Option<Registration>,
    notify: Arc<Notify>,
}
impl Job {
    pub fn spawn(m: &Arc<Midi>, id: Uuid, generation: u64, port: Port) -> std::io::Result<Self> {
        let serial = SERIAL
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < usize::MAX / LIMIT).then_some(n + 1)
            })
            .map_err(|_| std::io::Error::other("MIDI serial exhausted"))?;
        let input = if port.input {
            Some(Registration::new(serial, generation, m.notify.clone())?)
        } else {
            None
        };
        let key = input.as_ref().map_or(0, |r| r.key);
        let shared = Arc::new(Mutex::new(Progress {
            phase: Phase::Opening,
            deadline: Some(Instant::now() + SECOND * 2),
            cancelled: false,
            active: None,
            isolated: false,
            released: false,
            error: None,
            queue: VecDeque::with_capacity(if port.input { 0 } else { CAP }),
            peak: 0,
            ok: 0,
            failed: 0,
            dropped: 0,
            unsupported: 0,
            sysex: 0,
            undefined: 0,
            last: None,
        }));
        let owner = Owner {
            driver: m.driver.clone(),
            port: port.clone(),
            shared: shared.clone(),
            notify: m.notify.clone(),
            key,
        };
        let thread = thread::Builder::new()
            .name(format!("midi-{serial}"))
            .spawn(move || owner.run())
            .inspect_err(|_| detach(key))?;
        Ok(Self {
            id,
            port,
            generation,
            shared,
            thread,
            serial,
            input,
            notify: m.notify.clone(),
            last_report: None,
            reported_stall: false,
        })
    }
    pub fn cancel(&self) {
        self.shared.lock().unwrap().cancel();
        self.thread.thread().unpark();
    }
    pub fn ready(&self) -> bool {
        let s = self.shared.lock().unwrap();
        s.phase == Phase::Ready && !s.cancelled && !s.isolated && !s.released
    }
    // The write guard waits for callbacks already inside receive(). No
    // callback can publish to this queue between draining it and rearming.
    pub fn pause(&self) {
        if let Some(r) = &self.input {
            let mut slot = INPUTS[r.key % LIMIT].write().unwrap();
            if let Some(i) = slot.as_mut().filter(|i| i.key == r.key) {
                i.active = false;
                while r.rx.try_recv().is_ok() {
                    r.counts.stale.fetch_add(1, Ordering::Relaxed);
                    r.counts.depth.fetch_sub(1, Ordering::Relaxed);
                }
            }
        } else {
            let mut s = self.shared.lock().unwrap();
            if s.phase == Phase::Sending {
                s.cancel();
                return;
            }
            s.drain();
        }
    }
    pub fn reuse(&mut self, generation: u64) -> bool {
        if !self.ready() {
            return false;
        }
        if let Some(r) = &self.input {
            let mut slot = INPUTS[r.key % LIMIT].write().unwrap();
            let Some(i) = slot.as_mut().filter(|i| i.key == r.key) else {
                return false;
            };
            i.generation = generation;
            i.active = true;
        }
        self.generation = generation;
        true
    }
    #[cfg(test)]
    pub fn enqueue(&self, generation: u64, serial: usize, word: u32) -> bool {
        self.serial == serial
            && self
                .submit(
                    Request {
                        generation,
                        output: self.id,
                        root: Uuid::nil(),
                        execution: 0,
                        id: 0,
                    },
                    word,
                    Arc::default(),
                )
                .is_ok()
    }
    pub fn live(&self) -> bool {
        let s = self.shared.lock().unwrap();
        !s.cancelled && matches!(s.phase, Phase::Ready | Phase::Sending)
    }
    pub fn submit(
        &self,
        request: Request,
        word: u32,
        wake: Arc<Notify>,
    ) -> Result<Receipt, &'static str> {
        if self.input.is_some()
            || self.generation != request.generation
            || request.output != self.id
        {
            return Err("出力または設定世代が一致しません");
        }
        let msg = decode(word).ok_or("不正なMIDIメッセージ")?;
        let mut s = self.shared.lock().unwrap();
        if let Err(full) = s.available() {
            return Err(if full {
                "出力キューが満杯です。送信頻度を下げてください"
            } else {
                "出力を利用できません。Settings で接続状態を確認してください"
            });
        }
        let entry = Entry::new(msg.packed(), request, self.serial, wake);
        self.accept(&mut s, SendItem::Action(entry.clone()));
        Ok(Receipt {
            entry,
            owner: self.shared.clone(),
        })
    }
    fn accept(&self, s: &mut Progress, item: SendItem) {
        s.queue.push_back(item);
        s.peak = s.peak.max(s.queue.len());
        self.thread.thread().unpark();
    }
    pub fn forward(&self, t: Transfer) {
        debug_assert_eq!(self.generation, t.generation);
        debug_assert_ne!(self.id, t.input);
        let mut s = self.shared.lock().unwrap();
        if let Err(full) = s.available() {
            let counter = if full { &t.flow.full } else { &t.flow.offline };
            counter.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.accept(&mut s, SendItem::Thru(t));
    }
    pub fn revoke(&self, serial: usize) {
        let mut s = self.shared.lock().unwrap();
        s.queue.retain(|item| {
            if matches!(item,SendItem::Thru(t) if t.source==serial) {
                item.disconnect(false);
                false
            } else {
                true
            }
        })
    }
    pub fn service(&self, now: Instant) -> Option<Instant> {
        let mut s = self.shared.lock().unwrap();
        s.expire(now);
        if s.released {
            return Some(now + Duration::from_millis(2));
        }
        s.deadline
    }
    pub fn read(&self) -> Option<Short> {
        let r = self.input.as_ref()?;
        if r.counts.depth.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let mut s = self.shared.lock().unwrap();
        if s.cancelled || s.phase != Phase::Ready {
            return None;
        }
        let (generation, word, ms) = r.rx.try_recv().ok()?;
        r.counts.depth.fetch_sub(1, Ordering::Relaxed);
        if generation != self.generation {
            return None;
        }
        if r.counts.depth.load(Ordering::Relaxed) > 0 {
            self.notify.notify_one()
        }
        if let Some(msg) = decode(word) {
            s.ok += 1;
            s.last = Some((msg.packed(), ms));
            Some(msg)
        } else {
            s.unsupported += 1;
            match word as u8 {
                0xf0 | 0xf7 => s.sysex += 1,
                0xf4 | 0xf5 | 0xf9 | 0xfd => s.undefined += 1,
                _ => {}
            }
            None
        }
    }
    pub fn report(&mut self, tx: &tokio::sync::mpsc::Sender<String>, now: Instant) {
        let s = self.shared.lock().unwrap();
        if s.isolated && !self.reported_stall {
            let reason = match s.phase {
                Phase::Opening => "open/start stalled",
                Phase::Sending => "send stalled; delivery still possible",
                Phase::Stopping => "stop stalled",
                Phase::Closing => "close stalled",
                _ => "late return or unconfirmed release",
            };
            self.reported_stall = tx
                .try_send(format!("owner={} isolated: {reason}", self.serial))
                .is_ok();
        }
        let lost = s.dropped
            + self
                .input
                .as_ref()
                .map_or(0, |i| i.counts.lost.load(Ordering::Relaxed) as u64);
        if lost + s.failed > 0
            && self
                .last_report
                .is_none_or(|(t, n)| n != lost + s.failed && now.duration_since(t) >= SECOND * 60)
            && tx
                .try_send(format!(
                    "owner={} lost={lost} API failures={}",
                    self.serial, s.failed
                ))
                .is_ok()
        {
            self.last_report = Some((now, lost + s.failed));
        }
    }
    pub fn describe(&self, v: &mut Value) {
        let s = self.shared.lock().unwrap();
        v["connection"] = json!(self.serial);
        v["port"] = json!(self.port.name);
        v["generation"] = json!(self.generation);
        v["state"] = json!(if s.isolated {
            if s.phase == Phase::Sending {
                "隔離中・結果不明（遅れて到達する可能性あり）"
            } else {
                "隔離中・解放未確認"
            }
        } else if s.cancelled {
            "停止中"
        } else {
            match s.phase {
                Phase::Opening => "接続中",
                Phase::Ready | Phase::Sending => "接続済み",
                _ => "停止中",
            }
        });
        v["ok"] = json!(s.ok);
        v["failed"] = json!(s.failed);
        v["unsupported"] = json!(s.unsupported);
        if let Some(i) = &self.input {
            v["sysex"] = json!(s.sysex + i.counts.long.load(Ordering::Relaxed) as u64);
            v["undefined"] = json!(s.undefined);
            v["invalid"] = json!(s.unsupported - s.sysex - s.undefined);
            v["driver_errors"] = json!(i.counts.errors);
            v["stale_input"] = json!(i.counts.stale);
            v["unsupported"] = json!(
                s.unsupported
                    + (i.counts.long.load(Ordering::Relaxed)
                        + i.counts.errors.load(Ordering::Relaxed)) as u64
            );
        }
        v["error"] = json!(s.error);
        v["lost"] = json!(
            s.dropped
                + self
                    .input
                    .as_ref()
                    .map_or(0, |i| i.counts.lost.load(Ordering::Relaxed) as u64)
        );
        v["peak"] = json!(
            self.input
                .as_ref()
                .map_or(s.peak, |i| i.counts.peak.load(Ordering::Relaxed))
        );
    }
}

struct Owner {
    driver: Arc<dyn Driver>,
    port: Port,
    shared: Arc<Mutex<Progress>>,
    notify: Arc<Notify>,
    key: usize,
}
impl Owner {
    fn begin(&self, phase: Phase) -> bool {
        let mut s = self.shared.lock().unwrap();
        let now = Instant::now();
        s.expire(now);
        s.begin(phase, now);
        self.notify.notify_one();
        !s.cancelled
    }
    fn run(self) {
        let mut released = true;
        let mut error = None;
        let target = &self.port;
        let list = self.driver.list();
        let valid = list
            .iter()
            .filter(|p| {
                p.input == target.input && (*p == target || p.binding.identifies(&target.binding))
            })
            .count()
            == 1
            && list.contains(target);
        if !valid {
            error = Some(2)
        } else if !self.shared.lock().unwrap().cancelled {
            match self.driver.open(target, self.key) {
                Err(code) => error = Some(code),
                Ok(h) => {
                    if !h.verify(target) {
                        error = Some(2)
                    } else if !self.shared.lock().unwrap().cancelled {
                        let code = if target.input { h.start() } else { 0 };
                        if code != 0 {
                            error = Some(code)
                        } else if self.begin(Phase::Ready) {
                            error = self.pump(&*h)
                        }
                    }
                    if target.input {
                        // Revoke callback access before stop, but keep the
                        // registration allocated until close succeeds.
                        if let Some(i) = INPUTS[self.key % LIMIT].write().unwrap().as_mut() {
                            i.active = false;
                        }
                        self.begin(Phase::Stopping);
                        let code = h.stop();
                        if code != 0 {
                            error = Some(code)
                        }
                    }
                    self.begin(Phase::Closing);
                    let code = h.close();
                    if code != 0 {
                        released = false;
                        error = Some(code)
                    }
                }
            }
        }
        if released {
            detach(self.key)
        }
        let mut s = self.shared.lock().unwrap();
        s.expire(Instant::now());
        s.begin(Phase::Done, Instant::now());
        s.cancel();
        s.released = released;
        s.isolated |= !released;
        s.error = error;
        self.notify.notify_one();
    }
    fn pump(&self, h: &dyn Handle) -> Option<u32> {
        loop {
            let word = {
                let mut s = self.shared.lock().unwrap();
                if s.cancelled {
                    return None;
                }
                let Some(entry) = s.queue.pop_front() else {
                    drop(s);
                    thread::park();
                    continue;
                };
                let (now, word) = match &entry {
                    SendItem::Action(e) => {
                        let Some(now) = e.start() else {
                            s.dropped += 1;
                            continue;
                        };
                        (now, e.word)
                    }
                    SendItem::Thru(t) => (Instant::now(), t.word),
                };
                s.active = Some(entry);
                s.begin(Phase::Sending, now);
                self.notify.notify_one();
                word
            };
            let code = h.send(word);
            let mut s = self.shared.lock().unwrap();
            let now = Instant::now();
            s.expire(now);
            match s.active.take().unwrap() {
                SendItem::Action(e) => {
                    e.finish(if code == 0 {
                        Outcome::Success
                    } else {
                        Outcome::Failed(code)
                    });
                }
                SendItem::Thru(t) if !s.cancelled => {
                    let count = if code == 0 {
                        &t.flow.sent
                    } else {
                        &t.flow.failed
                    };
                    count.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
            if code == 0 {
                s.ok += 1
            } else {
                s.failed += 1
            }
            s.begin(Phase::Ready, now);
            self.notify.notify_one();
            if matches!(code, 2 | 5 | 6) {
                s.cancel();
                return Some(code);
            }
        }
    }
}
