//! One OBS connection owner. No engine handles or application configuration cross this boundary.
mod candidates;
mod secret;
pub use candidates::{CandidateBatch, List};
mod wire;
mod worker;

pub use secret::{Password, Protected, protect};
use std::{
    collections::VecDeque,
    net::SocketAddrV4,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, OwnedSemaphorePermit, Semaphore, oneshot, watch},
    task::JoinHandle,
    time::{Instant, timeout_at},
};
use uuid::Uuid;

const MIB: usize = 1024 * 1024;
const REQUEST: Duration = Duration::from_secs(3);

#[derive(Clone, PartialEq, Eq)]
pub struct Connection {
    pub endpoint: SocketAddrV4,
    pub password: Option<Protected>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InvalidEndpoint,
    Protect,
    InvalidBlob,
    Unprotect,
    PasswordRequired,
    Unsupported,
    Malformed,
    Transport,
    Close(u16),
    Timeout,
    TooLarge,
    NotReady,
    /// Confirmed temporary unavailability on a live, matching registration.
    Unavailable,
    Full,
    Cancelled,
    Lost,
    Status(u32),
}

impl Failure {
    pub fn detail(self) -> serde_json::Value {
        use serde_json::json;
        let code = match self {
            Self::InvalidEndpoint => "obs.endpoint",
            Self::Protect => "obs.protect",
            Self::InvalidBlob | Self::Unprotect => "obs.decrypt",
            Self::PasswordRequired => "obs.password",
            Self::Unsupported => "obs.protocol",
            Self::Malformed => "obs.malformed",
            Self::Transport => "obs.transport",
            Self::Close(code) => return json!({"code":"obs.close","args":{"code":code}}),
            Self::Timeout => "obs.timeout",
            Self::TooLarge => "obs.too_large",
            Self::NotReady | Self::Unavailable => "obs.not_ready",
            Self::Full => "obs.full",
            Self::Cancelled => "obs.cancelled",
            Self::Lost => "obs.lost",
            Self::Status(code) => return json!({"code":"obs.status","args":{"code":code}}),
        };
        json!({"code":code})
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::InvalidEndpoint => "接続先不正",
            Self::Protect => "認証情報の保護失敗",
            Self::InvalidBlob | Self::Unprotect => "認証情報を復号できません",
            Self::PasswordRequired => "パスワードが必要です",
            Self::Close(4009) => "認証失敗",
            Self::Close(4010) => "RPC非対応",
            Self::Close(4012) => "機能非対応",
            Self::Close(4011) => "セッション無効",
            Self::Close(_) | Self::Transport => "接続失敗・切断",
            Self::Unsupported => "プロトコル非対応",
            Self::Malformed => "不正な応答",
            Self::Timeout => "タイムアウト",
            Self::TooLarge => "通信サイズ上限超過",
            Self::NotReady | Self::Unavailable => "接続未確立",
            Self::Full => "処理枠に空きがありません",
            Self::Cancelled => "停止による取消",
            Self::Lost => "通信処理終了",
            Self::Status(code) => match code {
                204 => "未対応要求",
                207 => "準備中",
                300 => "必須項目不足",
                401 => "型不正",
                402 => "範囲外",
                500 => "既に稼働中",
                501 => "未稼働",
                502 => "一時停止中",
                503 => "一時停止していない",
                504 => "出力無効",
                600 => "対象なし",
                604 => "状態不正",
                701 => "操作失敗",
                _ => "Request失敗",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Disabled,
    Disconnected,
    Connecting,
    Identifying,
    Ready,
    Retrying(Failure, Instant),
    Suspended(Failure),
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub generation: u64,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagnostic {
    Failed(Failure, u64),
    Recovered,
}

/// Owned correlation key. The caller still validates its current registration on completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub settings: u64,
    pub chain: Uuid,
    pub run: u64,
    pub wait: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Restart,
    Stop,
    Pause,
    Play,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    StartStream,
    StopStream,
    StartRecord,
    StopRecord,
    PauseRecord,
    ResumeRecord,
    StartVirtualCam,
    StopVirtualCam,
    ToggleVirtualCam,
    StartReplayBuffer,
    StopReplayBuffer,
    ToggleReplayBuffer,
    SaveReplayBuffer,
}
impl Output {
    pub fn request(self) -> &'static str {
        match self {
            Self::StartStream => "StartStream",
            Self::StopStream => "StopStream",
            Self::StartRecord => "StartRecord",
            Self::StopRecord => "StopRecord",
            Self::PauseRecord => "PauseRecord",
            Self::ResumeRecord => "ResumeRecord",
            Self::StartVirtualCam => "StartVirtualCam",
            Self::StopVirtualCam => "StopVirtualCam",
            Self::ToggleVirtualCam => "ToggleVirtualCam",
            Self::StartReplayBuffer => "StartReplayBuffer",
            Self::StopReplayBuffer => "StopReplayBuffer",
            Self::ToggleReplayBuffer => "ToggleReplayBuffer",
            Self::SaveReplayBuffer => "SaveReplayBuffer",
        }
    }
}

/// Closed, typed transport operations. A read/modify/write occupies one slot.
pub enum Operation {
    Program(String),
    Item {
        container: String,
        id: u64,
        enabled: bool,
    },
    Mute(String, bool),
    ToggleMute(String),
    Volume(String, f64),
    AdjustVolume(String, f64),
    Media(String, Media),
    Output(Output),
    ToggleItem {
        container: String,
        id: u64,
    },
    List(List),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Unsent,
    Started,
    Awaiting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Rejected(u32),
    Unsent(Failure),
    ReadFailed(Failure),
    Unknown(Failure),
}
impl Outcome {
    /// Caller must first verify the registration, generation and operation.
    pub fn failure_class(self) -> crate::config::FailureClass {
        use crate::config::FailureClass::*;
        use Failure::*;
        match self {
            // Only specified v5 request failures. Unknown, success, protocol
            // and missing-envelope fields cannot authorize continuation.
            Self::Rejected(
                204 | 205 | 207 | 300 | 301 | 400..=404 | 500..=506 | 600..=607 | 700..=703,
            ) => Ordinary,
            Self::Unsent(Full | Unavailable) => Ordinary,
            Self::Unsent(e) | Self::Unknown(e) | Self::ReadFailed(e)
                if matches!(e, Transport | Timeout | Close(1000 | 1001 | 4009)) =>
            {
                Ordinary
            }
            _ => Protected,
        }
    }
    pub fn detail(self) -> serde_json::Value {
        use serde_json::json;
        let (outcome, failure) = match self {
            Self::Unknown(e) => ("unknown", e),
            Self::Unsent(e) => ("unsent", e),
            Self::ReadFailed(e) => ("read_failed", e),
            Self::Rejected(n) => ("rejected", Failure::Status(n)),
            Self::Success => return json!({"reason":Failure::Malformed.detail()}),
        };
        json!({"outcome":outcome,"reason":failure.detail()})
    }
}

pub struct Completion {
    pub key: Key,
    pub generation: u64,
    pub request: Option<(Uuid, &'static str)>,
    pub stage: Stage,
    pub outcome: Outcome,
    // Never format arbitrary peer data in diagnostics.
    pub candidates: Option<CandidateBatch>,
}

struct Progress {
    terminal: Option<Outcome>,
    unmatched: bool,
    key: Key,
    generation: u64,
    request: Option<(Uuid, &'static str)>,
    stage: Stage,
    modifying: bool,
    reply: Option<oneshot::Sender<Completion>>,
}

impl Progress {
    fn failure(&self, error: Failure) -> Outcome {
        // A foreign reply is never a success. If no matching reply follows,
        // do not downgrade an unexplained correlation problem to a timeout.
        let error = if self.unmatched && !matches!(error, Failure::Cancelled | Failure::Lost) {
            Failure::Malformed
        } else {
            error
        };
        match (self.stage, self.modifying) {
            (Stage::Unsent, _) => Outcome::Unsent(error),
            (_, true) => Outcome::Unknown(error),
            _ => Outcome::ReadFailed(error),
        }
    }

    fn finish(&mut self, outcome: Outcome, candidates: Option<CandidateBatch>) {
        if let Some(sender) = self.reply.take() {
            self.terminal = Some(outcome);
            let _ = sender.send(Completion {
                key: self.key,
                generation: self.generation,
                request: self.request,
                stage: self.stage,
                outcome,
                candidates,
            });
        }
    }

    fn fail(&mut self, error: Failure) {
        self.finish(self.failure(error), None);
    }
}

type Register = Arc<Mutex<Progress>>;

/// Keep this handle with the run if `Ticket::wait` is owned by a different future.
#[derive(Clone)]
pub struct Cancellation(Register);

impl Cancellation {
    pub fn terminal(&self) -> Option<Outcome> {
        self.0.lock().unwrap().terminal
    }
    pub fn stop(&self) -> Option<Outcome> {
        let mut p = self.0.lock().unwrap();
        p.reply.as_ref()?;
        let outcome = p.failure(Failure::Cancelled);
        p.finish(outcome, None);
        Some(outcome)
    }
    pub fn cancel(&self) -> Stage {
        let mut p = self.0.lock().unwrap();
        p.fail(Failure::Cancelled);
        p.stage
    }
}

/// Dropping the ticket cancels outstanding work. A started frame may still be flushed.
pub struct Ticket {
    register: Register,
    receiver: oneshot::Receiver<Completion>,
    until: Instant,
    _slot: OwnedSemaphorePermit,
}

impl Ticket {
    pub fn cancellation(&self) -> Cancellation {
        Cancellation(self.register.clone())
    }

    pub fn cancel(&self) -> Stage {
        self.cancellation().cancel()
    }

    pub async fn wait(mut self) -> Completion {
        match timeout_at(self.until, &mut self.receiver).await {
            Ok(Ok(result)) => result,
            _ => {
                self.register.lock().unwrap().fail(Failure::Timeout);
                (&mut self.receiver).await.expect("single terminal sender")
            }
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Job {
    register: Register,
    first: wire::Frame,
    operation: Operation,
    start_by: Instant,
    until: Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.register.lock().unwrap().fail(Failure::Lost);
    }
}

struct Shared {
    snapshot: Snapshot,
    settings: u64,
    connection: Option<Connection>,
    active: Option<Register>,
    controls: VecDeque<Job>,
    candidate: Option<Job>,
}

impl Shared {
    fn invalidate(&mut self, error: Failure) {
        if let Some(active) = self.active.take() {
            active.lock().unwrap().fail(error);
        }
        for job in self.controls.drain(..).chain(self.candidate.take()) {
            job.register.lock().unwrap().fail(error);
        }
    }

    fn expire(&mut self) -> Option<Instant> {
        let mut next = None;
        let mut retain = |job: &Job| {
            let mut p = job.register.lock().unwrap();
            if Instant::now() >= job.start_by {
                p.fail(Failure::Timeout);
            }
            if p.reply.is_none() {
                return false;
            }
            next = Some(job.start_by.min(next.unwrap_or(job.start_by)));
            true
        };
        self.controls.retain(&mut retain);
        if self.candidate.as_ref().is_some_and(|j| !retain(j)) {
            self.candidate = None;
        }
        next
    }
}

struct Owner {
    controls: Arc<Semaphore>,
    candidates: Arc<Semaphore>,
    shared: Mutex<Shared>,
    wake: Notify,
    log: Box<dyn Fn(Diagnostic) + Send + Sync>,
}

/// Status and manual reads must not keep the client alive during Exit.
#[derive(Clone, Default)]
pub struct Monitor(std::sync::Weak<Owner>);
impl Monitor {
    pub fn candidates(&self, key: Key, generation: u64, list: List) -> Result<Ticket, Failure> {
        self.0
            .upgrade()
            .ok_or(Failure::NotReady)?
            .submit(key, generation, Operation::List(list))
    }
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.0
            .upgrade()
            .map(|owner| owner.shared.lock().unwrap().snapshot)
    }
}

pub struct Client {
    owner: Arc<Owner>,
    changes: watch::Sender<()>,
    task: Option<JoinHandle<()>>,
}

impl Client {
    pub fn monitor(&self) -> Monitor {
        Monitor(Arc::downgrade(&self.owner))
    }
    /// Start disabled. The diagnostic sink must not block.
    pub fn new(log: impl Fn(Diagnostic) + Send + Sync + 'static) -> Self {
        let owner = Arc::new(Owner {
            controls: Arc::new(Semaphore::new(9)),
            candidates: Arc::new(Semaphore::new(1)),
            shared: Mutex::new(Shared {
                snapshot: Snapshot {
                    generation: 0,
                    state: State::Disabled,
                },
                settings: 0,
                connection: None,
                active: None,
                controls: VecDeque::new(),
                candidate: None,
            }),
            wake: Notify::new(),
            log: Box::new(log),
        });
        let (changes, rx) = watch::channel(());
        let task = tokio::spawn(worker::run(owner.clone(), rx));
        Self {
            owner,
            changes,
            task: Some(task),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.owner.shared.lock().unwrap().snapshot
    }

    /// Called at the settings commit boundary. Invalidation precedes asynchronous teardown.
    pub fn apply(&self, settings: u64, connection: Option<Connection>) {
        let mut s = self.owner.shared.lock().unwrap();
        s.invalidate(Failure::Cancelled);
        s.settings = settings;
        if s.connection == connection && s.snapshot.state == State::Ready {
            return;
        }
        s.snapshot.state = if connection.is_none() {
            State::Disabled
        } else {
            State::Disconnected
        };
        s.connection = connection;
        self.changes.send_replace(());
    }

    pub fn submit(
        &self,
        key: Key,
        generation: u64,
        operation: Operation,
    ) -> Result<Ticket, Failure> {
        self.owner.submit(key, generation, operation)
    }
}

impl Owner {
    fn submit(&self, key: Key, generation: u64, operation: Operation) -> Result<Ticket, Failure> {
        let now = Instant::now();
        let candidate = matches!(operation, Operation::List(_));
        let check = |s: &mut Shared| {
            if s.settings != key.settings || s.snapshot.generation != generation {
                return Err(Failure::NotReady);
            }
            if s.snapshot.state != State::Ready {
                let temporary = matches!(
                    s.snapshot.state,
                    State::Disconnected
                        | State::Connecting
                        | State::Identifying
                        | State::Retrying(
                            Failure::Transport
                                | Failure::Timeout
                                | Failure::Close(1000 | 1001 | 4009),
                            _
                        )
                        | State::Suspended(Failure::Close(4009))
                );
                return Err(if !candidate && temporary && s.connection.is_some() {
                    Failure::Unavailable
                } else {
                    Failure::NotReady
                });
            }
            s.expire();
            if !candidate && s.controls.len() >= 8 {
                return Err(Failure::Full);
            }
            Ok(())
        };
        check(&mut self.shared.lock().unwrap())?;
        let (slots, queue, total) = if candidate {
            (&self.candidates, 3, 6)
        } else {
            (&self.controls, 4, 10)
        };
        let slot = slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Failure::Full)?;
        let first = wire::Frame::first(&operation)?;
        let mut s = self.shared.lock().unwrap();
        check(&mut s)?;
        let (reply, receiver) = oneshot::channel();
        let register = Arc::new(Mutex::new(Progress {
            terminal: None,
            unmatched: false,
            key,
            generation,
            request: None,
            stage: Stage::Unsent,
            modifying: false,
            reply: Some(reply),
        }));
        let until = now + Duration::from_secs(total);
        let job = Job {
            register: register.clone(),
            first,
            operation,
            start_by: now + Duration::from_secs(queue),
            until,
        };
        if candidate {
            s.candidate = Some(job);
        } else {
            s.controls.push_back(job);
        }
        self.wake.notify_one();
        Ok(Ticket {
            register,
            receiver,
            until,
            _slot: slot,
        })
    }
}

impl Client {
    /// Separate, single-flight diagnostic connection. No writes to the running session.
    pub async fn probe(connection: Connection) -> Result<wire::Version, Failure> {
        static TESTS: Semaphore = Semaphore::const_new(1);
        let _slot = TESTS.try_acquire().map_err(|_| Failure::Full)?;
        wire::probe(connection).await
    }

    pub async fn shutdown(mut self) {
        self.apply(0, None);
        self.owner.shared.lock().unwrap().snapshot.state = State::Stopped;
        self.changes.send_replace(());
        let _ = self.task.take().unwrap().await;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.task.is_some() {
            self.apply(0, None);
        }
    }
}

pub use wire::Version;

#[cfg(test)]
mod tests;
