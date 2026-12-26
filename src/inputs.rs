//! Only Core changes admission. Callbacks copy the epoch before any blocking work.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use uuid::Uuid;

#[cfg(test)]
mod tests;

#[derive(Default, Clone)]
pub struct Admission(Arc<AtomicU64>);
impl Admission {
    #[cfg(test)]
    pub fn transition(&self) {
        self.advance()
    }
    pub fn stamp(&self) -> u64 {
        self.0.load(SeqCst)
    }
    pub fn accepts(&self, stamp: u64) -> bool {
        stamp & 1 == 0 && self.stamp() == stamp
    }
    fn advance(&self) {
        self.0.fetch_add(1, SeqCst);
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Monitor,
    Learn,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Heartbeat,
    Confirm,
    Cancel,
    Leave,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Start {
        mode: Mode,
        generation: u64,
        base: u64,
        request_id: Uuid,
        #[serde(default)]
        keys: bool,
    },
    Update {
        action: Action,
        token: Uuid,
        session: u64,
        number: u64,
    },
}
const TTL: Duration = Duration::from_secs(6);
const MINUTE: Duration = Duration::from_secs(60);
type Reply = (u16, Value);
struct Command {
    request: Request,
    permit: Option<OwnedSemaphorePermit>,
    reply: oneshot::Sender<Reply>,
    until: Instant,
    boundary: u64,
}
pub struct Port {
    pub admission: Admission,
    pub exclusive: Arc<Semaphore>,
    tx: mpsc::Sender<Command>,
    rx: Mutex<mpsc::Receiver<Command>>,
    pub wake: Notify,
    boundary: AtomicU64,
    revision: AtomicU64,
    osc: AtomicU8,
}
impl Port {
    pub fn new(admission: Admission) -> Self {
        let (tx, rx) = mpsc::channel(8);
        Self {
            admission,
            exclusive: Arc::new(Semaphore::new(1)),
            tx,
            rx: Mutex::new(rx),
            wake: Notify::new(),
            boundary: AtomicU64::new(0),
            revision: AtomicU64::new(0),
            osc: AtomicU8::new(0),
        }
    }
    pub fn invalidate(&self) {
        self.boundary.fetch_add(1, SeqCst);
        self.wake.notify_one();
    }
    // No receiver is applied. Return queued ownership permits immediately
    // so an invalid startup configuration can still be repaired in the UI.
    pub fn offline(&self) {
        let mut rx = self.rx.lock().unwrap();
        while let Ok(cmd) = rx.try_recv() {
            let _ = cmd.reply.send(unavailable());
        }
    }
    pub fn snapshot(&self) -> Value {
        let rev = self.revision.load(SeqCst);
        json!({"base":rev,"active":rev&1!=0,"osc":match self.osc.load(SeqCst){
            1=>"resync",2=>"error",_=>"ready"
        }})
    }
    pub async fn submit(&self, request: Request) -> Reply {
        let boundary = self.boundary.load(SeqCst);
        let permit = if matches!(request, Request::Start { .. }) {
            let Ok(p) = self.exclusive.clone().try_acquire_owned() else {
                return busy();
            };
            Some(p)
        } else {
            None
        };
        let (reply, result) = oneshot::channel();
        let until = Instant::now() + Duration::from_secs(1);
        if self
            .tx
            .try_send(Command {
                request,
                permit,
                reply,
                until,
                boundary,
            })
            .is_ok()
        {
            self.wake.notify_one();
            if let Ok(Ok(value)) = tokio::time::timeout_at(until.into(), result).await {
                return value;
            }
        }
        unavailable()
    }
}
fn busy() -> Reply {
    (409, json!({"error":"busy"}))
}
fn unavailable() -> Reply {
    (503, json!({"error":"unavailable"}))
}
fn gone() -> Reply {
    (410, json!({"error":"expired"}))
}
struct Lease {
    _permit: OwnedSemaphorePermit,
    mode: Mode,
    token: Uuid,
    number: u64,
    hard: Instant,
    until: Instant,
    keys: Option<Instant>,
    boundary: u64,
}
#[derive(Default)]
pub struct Control {
    lease: Option<Lease>,
    last_start: Option<Uuid>,
    pub draining: bool,
    retry: Option<Instant>,
}
impl Control {
    pub fn deadline(&self) -> Option<Instant> {
        self.lease
            .as_ref()
            .map(|l| l.keys.unwrap_or(l.until).min(l.until))
            .into_iter()
            .chain(self.retry)
            .min()
    }
    pub fn active(&self) -> bool {
        self.lease.is_some()
    }
    pub fn retrying(&self) -> bool {
        self.retry.is_some_and(|t| Instant::now() < t)
    }
    pub fn close(&mut self, p: &Port) {
        if let Some(l) = self.lease.take() {
            if l.mode == Mode::Learn {
                self.draining = true;
                p.osc.store(1, SeqCst);
                p.admission.advance();
            }
            p.revision.fetch_add(1, SeqCst);
        }
    }
    pub fn failed(&mut self, p: &Port) {
        self.close(p);
        self.draining = true;
        p.osc.store(2, SeqCst);
    }
    // B-R01: at most one small batch per Core turn. Never infer an empty
    // kernel queue from Tokio's readiness cache or an elapsed timeout.
    pub fn drain(&mut self, p: &Port, mut receive: impl FnMut() -> std::io::Result<()>) {
        self.retry = None;
        for _ in 0..8 {
            match receive() {
                Ok(()) => {}
                Err(e) if e.raw_os_error() == Some(10040) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    self.draining = false;
                    p.osc.store(0, SeqCst);
                    return;
                }
                Err(_) => {
                    p.osc.store(2, SeqCst);
                    self.retry = Some(Instant::now() + Duration::from_millis(100));
                    return;
                }
            }
        }
    }
    fn expire(&mut self, p: &Port, now: Instant) {
        if let Some(l) = &mut self.lease {
            if now >= l.until || l.boundary != p.boundary.load(SeqCst) {
                self.close(p)
            } else if l.keys.is_some_and(|t| now >= t) {
                l.keys = None
            }
        }
    }
    pub fn service(&mut self, status: &crate::core::Status, generation: u64) -> bool {
        let p = &status.inputs;
        if self.active() {
            self.expire(p, Instant::now());
        }
        if p.tx.capacity() == p.tx.max_capacity() {
            return false;
        }
        let Ok(cmd) = p.rx.lock().unwrap().try_recv() else {
            return false;
        };
        let now = Instant::now();
        if !cmd.reply.is_closed() {
            let result = if now >= cmd.until || cmd.boundary != p.boundary.load(SeqCst) {
                unavailable()
            } else if matches!(cmd.request, Request::Start { .. })
                && (status.config_busy()
                    || status.keyboard.registering()
                    || status.midi.management_changing())
            {
                busy()
            } else {
                self.apply(p, generation, cmd.request, cmd.permit, now)
            };
            let _ = cmd.reply.send(result);
        }
        true
    }
    fn apply(
        &mut self,
        p: &Port,
        config: u64,
        request: Request,
        permit: Option<OwnedSemaphorePermit>,
        now: Instant,
    ) -> Reply {
        self.expire(p, now);
        match request {
            Request::Start {
                mode,
                generation,
                base,
                request_id,
                keys,
            } => {
                // The base is single-use even after a lost start ACK and expiry.
                if self.lease.is_some()
                    || generation != config
                    || base != p.revision.load(SeqCst)
                    || Some(request_id) == self.last_start
                    || request_id.is_nil()
                {
                    return busy();
                }
                let token = Uuid::new_v4();
                let limit = if mode == Mode::Learn {
                    MINUTE
                } else {
                    MINUTE * 10
                };
                self.lease = Some(Lease {
                    _permit: permit.unwrap(),
                    mode,
                    token,
                    number: 0,
                    hard: now + limit,
                    until: now + TTL,
                    keys: keys.then_some(now + MINUTE),
                    boundary: p.boundary.load(SeqCst),
                });
                self.last_start = Some(request_id);
                if mode == Mode::Learn {
                    p.admission.advance()
                }
                let session = p.revision.fetch_add(1, SeqCst) + 1;
                (
                    200,
                    json!({"session":session,"token":token,"heartbeat_ms":2000,"ttl_ms":TTL.as_millis(),"limit_ms":limit.as_millis(),"keys_ms":if keys{60000}else{0}}),
                )
            }
            Request::Update {
                action,
                token,
                session,
                number,
            } => {
                let Some(l) = &mut self.lease else {
                    return gone();
                };
                if token != l.token || session != p.revision.load(SeqCst) || number <= l.number {
                    return gone();
                }
                l.number = number;
                if matches!(action, Action::Heartbeat) {
                    l.until = (now + TTL).min(l.hard);
                    (
                        200,
                        json!({"session":session,"number":number,"ttl_ms":(l.until-now).as_millis(),"keys_ms":l.keys.map_or(0,|t|(t-now).as_millis())}),
                    )
                } else {
                    self.close(p);
                    (
                        200,
                        json!({"ended":true,"number":number,"inputs":p.snapshot()}),
                    )
                }
            }
        }
    }
}
