use super::*;

#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub root: Uuid,
    pub execution: u64,
    pub id: u64,
    pub generation: u64,
    pub output: Uuid,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed(u32),
    Disconnected,
    Expired,
    Unknown,
    Cancelled,
}
impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Success => "送信API成功",
            Self::Failed(code) => {
                return write!(f, "送信API失敗 ({code})。出力の接続を確認してください");
            }
            Self::Disconnected => "未送信・出力切断。Settings で接続を確認してください",
            Self::Expired => "未送信・待機期限超過。出力の負荷を確認してください",
            Self::Unknown => "送信開始後の結果不明。期限後に遅れて到達する可能性あり。自動再送なし",
            Self::Cancelled => "送信前に取消",
        })
    }
}
// One allocation per accepted request. The worker and engine share identity,
// not a reusable completion slot. Notify is only a wake-up hint.
pub(super) struct Entry {
    pub word: u32,
    pub deadline: Instant,
    pub request: Request,
    pub connection: usize,
    state: Mutex<State>,
    wake: Arc<Notify>,
}
#[derive(Default)]
struct State {
    started: bool,
    result: Option<Outcome>,
}
impl State {
    fn start(&mut self, now: Instant, deadline: Instant) -> bool {
        if self.started || self.update(now, deadline, None).is_some() {
            return false;
        }
        self.started = true;
        true
    }
    fn update(
        &mut self,
        now: Instant,
        deadline: Instant,
        event: Option<Outcome>,
    ) -> Option<Outcome> {
        if self.result.is_none() {
            self.result = if now >= deadline {
                Some(if self.started {
                    Outcome::Unknown
                } else {
                    Outcome::Expired
                })
            } else if self.started
                && matches!(event, Some(Outcome::Cancelled | Outcome::Disconnected))
            {
                Some(Outcome::Unknown)
            } else {
                event
            };
        }
        self.result
    }
}
impl Entry {
    pub fn new(word: u32, request: Request, connection: usize, wake: Arc<Notify>) -> Arc<Self> {
        Arc::new(Self {
            word,
            request,
            connection,
            wake,
            state: Mutex::default(),
            deadline: Instant::now() + SECOND,
        })
    }
    // Called only under the owner lock, including the last validity check.
    pub fn start(&self) -> Option<Instant> {
        let mut s = self.state.lock().unwrap();
        let now = Instant::now();
        if !s.start(now, self.deadline) {
            self.wake.notify_one();
            return None;
        }
        Some(now)
    }
    pub fn finish(&self, result: Outcome) -> (Outcome, Instant) {
        let mut s = self.state.lock().unwrap();
        let now = Instant::now();
        let result = s.update(now, self.deadline, Some(result)).unwrap();
        self.wake.notify_one();
        (result, now)
    }
}
pub struct Receipt {
    pub(super) entry: Arc<Entry>,
    pub(super) owner: Arc<Mutex<Progress>>,
}
impl Receipt {
    pub fn deadline(&self) -> Instant {
        self.entry.deadline
    }
    pub fn key(&self) -> Request {
        self.entry.request
    }
    pub fn connection(&self) -> usize {
        self.entry.connection
    }
    pub fn result(&self) -> Option<Outcome> {
        let mut s = self.entry.state.lock().unwrap();
        let result = s.update(Instant::now(), self.deadline(), None);
        drop(s);
        if result == Some(Outcome::Expired) {
            self.owner.lock().unwrap().remove(&self.entry);
        }
        result
    }
    pub fn cancel(&self) -> Outcome {
        let mut owner = self.owner.lock().unwrap();
        let (outcome, _) = self.entry.finish(Outcome::Cancelled);
        owner.remove(&self.entry);
        outcome
    }
}
#[test]
fn boundary_and_late_delivery() {
    use Outcome::*;
    let accepted = Instant::now();
    let deadline = accepted + SECOND;
    let tick = Duration::from_nanos(1);
    for when in [deadline - tick, deadline, deadline + tick] {
        let mut queued = State::default();
        assert_eq!(queued.start(when, deadline), when < deadline);
        if when >= deadline {
            assert_eq!(queued.result, Some(Expired));
        }
        for event in [Cancelled, Disconnected, Success, Failed(1)] {
            let mut s = State::default();
            if matches!(event, Cancelled | Disconnected) {
                assert_eq!(
                    s.update(when, deadline, Some(event)),
                    Some(if when < deadline { event } else { Expired })
                );
                assert!(!s.start(when, deadline));
            }
            let mut s = State::default();
            assert!(s.start(accepted + Duration::from_millis(800), deadline));
            let expected = if when < deadline && matches!(event, Success | Failed(_)) {
                event
            } else {
                Unknown
            };
            assert_eq!(s.update(when, deadline, Some(event)), Some(expected));
            for late in [None, Some(Success), Some(Cancelled), Some(Failed(2))] {
                assert_eq!(s.update(deadline + SECOND, deadline, late), Some(expected));
            }
        }
    }
}
impl Midi {
    pub fn submit(&self, request: Request, word: u32) -> Result<Receipt, &'static str> {
        let mut s = self.state.lock().unwrap();
        let result = (|| {
            if s.switching || s.exiting || !s.settings.enabled || request.generation != s.generation
            {
                return Err("MIDIが無効または設定切替中です。Settings で確認してください");
            }
            let j = s
                .jobs
                .iter()
                .find(|j| {
                    j.id == request.output && j.generation == request.generation && !j.port.input
                })
                .ok_or("出力が未接続です。Settings → MIDI Devices で接続してください")?;
            j.submit(request, word, self.completed.clone())
        })();
        if result.is_err() {
            s.action_rejected += 1;
            self.notify.notify_one();
        }
        result
    }
    pub fn current(&self, r: &Receipt) -> bool {
        let s = self.state.lock().unwrap();
        !s.switching
            && !s.exiting
            && s.generation == r.key().generation
            && s.jobs.iter().any(|j| {
                j.serial == r.connection()
                    && j.id == r.key().output
                    && j.generation == s.generation
                    && j.live()
            })
    }
    pub fn diagnose(&self, message: String) {
        self.state.lock().unwrap().action_error = Some(message);
    }
}
