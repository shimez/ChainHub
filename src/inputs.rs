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
pub mod history;
use history::Direction;
use history::Source;

#[cfg(test)]
mod tests;

#[derive(Default, Clone)]
pub struct Admission(Arc<AtomicU64>, Arc<history::History>);
impl Admission {
    pub fn history(&self) -> &history::History {
        &self.1
    }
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
#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Heartbeat,
    Confirm,
    Cancel,
    Leave,
    Pause,
    Resume,
    Clear,
    Retry,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Start {
        direction: Option<Direction>,
        mode: Mode,
        generation: u64,
        base: u64,
        request_id: Uuid,
        #[serde(default)]
        keys: bool,
        #[serde(default)]
        source: Source,
        port: Option<Uuid>,
    },
    Read {
        token: Uuid,
        session: u64,
        number: u64,
        subscription: u64,
        #[serde(default)]
        cursor: u64,
        #[serde(default)]
        copy: bool,
    },
    Choose {
        token: Uuid,
        session: u64,
        number: u64,
        subscription: u64,
        generation: u64,
        id: u64,
    },
    Ready {
        base: u64,
        generation: u64,
        midi: Option<InputConnection>,
    },
    Update {
        action: Action,
        token: Uuid,
        session: u64,
        number: u64,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputConnection {
    port: Uuid,
    serial: u64,
    connection: u64,
}
const TTL: Duration = Duration::from_secs(6);
const MINUTE: Duration = Duration::from_secs(60);
type Reply = (u16, Value);
struct Command {
    monitor: Option<crate::keyboard::Monitor>,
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
    reader: Semaphore,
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
            reader: Semaphore::new(1),
        }
    }
    pub fn invalidate(&self) {
        self.boundary.fetch_add(16, SeqCst);
        self.revision.fetch_add(2, SeqCst);
        self.admission.1.disable();
        self.wake.notify_one();
    }
    // One atomic word: the low bits are independent barriers. An unlock
    // cannot clear a pending suspend, or validate an earlier start.
    pub fn barrier(&self, bit: u64, blocked: bool) {
        self.boundary
            .fetch_update(SeqCst, SeqCst, |v| {
                Some(if blocked {
                    (v + 16) | bit
                } else {
                    (v + 16) & !bit
                })
            })
            .unwrap();
        self.revision.fetch_add(2, SeqCst);
        self.admission.1.disable();
        self.wake.notify_one();
    }
    pub(crate) fn valid(&self, boundary: u64) -> bool {
        boundary & 15 == 0 && self.boundary.load(SeqCst) == boundary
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
        let paused = self.admission.stamp() & 1 != 0;
        let mode = if paused {
            "learn"
        } else if rev & 1 != 0 {
            "monitor"
        } else {
            "idle"
        };
        json!({"base":rev,"active":rev&1!=0,"mode":mode,"starts_paused":paused,"osc":match self.osc.load(SeqCst){
            1=>"resync",2=>"error",_=>"ready"
        }})
    }
    #[cfg(test)]
    async fn submit(&self, request: Request) -> Reply {
        self.dispatch(request, None).await
    }
    pub async fn dispatch(&self, request: Request, status: Option<&crate::core::Status>) -> Reply {
        let boundary = self.boundary.load(SeqCst);
        if !self.valid(boundary) {
            return unavailable();
        }
        let mut monitor = None;
        let until = Instant::now() + Duration::from_secs(1);
        let permit = if let Request::Start {
            generation,
            base,
            request_id,
            source,
            port,
            keys,
            ..
        } = &request
        {
            let Ok(p) = self.exclusive.clone().try_acquire_owned() else {
                return busy();
            };
            if let Some(status) = status {
                let (current, cfg) = status.configuration();
                if *base != self.revision.load(SeqCst)
                    || *base & 1 != 0
                    || request_id.is_nil()
                    || *generation != current
                    || cfg.is_none()
                    || status.config_busy()
                    || status.keyboard.registering()
                    || status.midi.management_changing()
                {
                    return busy();
                }
                if (*source == Source::Keyboard && !keys)
                    || (*keys && !matches!(source, Source::All | Source::Keyboard))
                    || port.is_some_and(|id| {
                        !matches!(source, Source::All | Source::Midi)
                            || !cfg.unwrap().config().midi.inputs.iter().any(|i| i.id == id)
                    })
                {
                    return (422, json!({"error":"target"}));
                }
                let keyboard = status.keyboard.clone();
                let keys = *keys;
                let generation = *generation;
                // Retain exclusion even if the browser goes away during preparation.
                let work = tokio::task::spawn_blocking(move || {
                    let guard = keyboard.prepare_monitor(generation, keys, boundary)?;
                    Some((p, guard))
                });
                let Ok(Ok(Some((permit, guard)))) =
                    tokio::time::timeout_at(until.into(), work).await
                else {
                    return unavailable();
                };
                if !self.valid(boundary) {
                    return unavailable();
                }
                monitor = guard;
                Some(permit)
            } else {
                Some(p)
            }
        } else {
            None
        };
        let read = if let Request::Read {
            session,
            subscription,
            cursor,
            copy,
            ..
        } = request
        {
            let Ok(permit) = self.reader.try_acquire() else {
                return busy();
            };
            Some((permit, session, subscription, cursor, copy))
        } else {
            None
        };
        let (reply, result) = oneshot::channel();
        if self
            .tx
            .try_send(Command {
                request,
                monitor,
                permit,
                reply,
                until,
                boundary,
            })
            .is_ok()
        {
            self.wake.notify_one();
            if let Ok(Ok(value)) = tokio::time::timeout_at(until.into(), result).await {
                if value.0 == 200
                    && let Some((_permit, session, subscription, cursor, copy)) = read
                {
                    let cfg = status.and_then(|s| s.configuration().1);
                    let page = self.admission.history().page(
                        session,
                        subscription,
                        cursor,
                        copy,
                        cfg.as_deref(),
                    );
                    if !self.valid(boundary) || self.revision.load(SeqCst) != session {
                        return gone();
                    }
                    return page;
                }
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
    monitor: Option<crate::keyboard::Monitor>,
    _permit: OwnedSemaphorePermit,
    mode: Mode,
    token: Uuid,
    number: u64,
    hard: Instant,
    until: Instant,
    keys: Option<Instant>,
    boundary: u64,
    next_read: Instant,
    prune: Option<Instant>,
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
            .map(|l| {
                l.keys
                    .unwrap_or(l.until)
                    .min(l.until)
                    .min(l.prune.unwrap_or(l.until))
            })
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
            p.admission.1.clear();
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
            } else if l.keys.is_some_and(|t| now >= t) || l.prune.is_some_and(|t| now >= t) {
                if l.keys.is_some_and(|t| now >= t) {
                    l.keys = None;
                    l.monitor = None
                }
                p.admission.1.maintain(now, l.keys.is_some());
                l.prune = p.admission.1.renew(l.until);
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
            let result = if now >= cmd.until || !p.valid(cmd.boundary) {
                unavailable()
            } else if matches!(cmd.request, Request::Choose { .. } | Request::Ready { .. }) {
                self.selection(status, generation, cmd.request, now)
            } else if matches!(cmd.request, Request::Start { .. })
                && (status.config_busy()
                    || status.keyboard.registering()
                    || status.midi.management_changing())
            {
                busy()
            } else {
                self.commit(p, generation, cmd.request, cmd.permit, now, cmd.boundary)
            };
            if result.0 == 200
                && let Some(m) = cmd.monitor
                && let Some(l) = &mut self.lease
            {
                l.monitor = Some(m);
            }
            if !p.valid(cmd.boundary) {
                self.expire(p, Instant::now());
                let _ = cmd.reply.send(unavailable());
            } else {
                let _ = cmd.reply.send(result);
            }
        }
        true
    }
    fn selection(
        &mut self,
        status: &crate::core::Status,
        current: u64,
        request: Request,
        now: Instant,
    ) -> Reply {
        let p = &status.inputs;
        self.expire(p, now);
        let invalid = || (422, json!({"error":"candidate"}));
        match request {
            Request::Choose {
                token,
                session,
                number,
                subscription,
                generation,
                id,
            } => {
                let Some(l) = &mut self.lease else {
                    return gone();
                };
                if l.mode != Mode::Learn
                    || l.token != token
                    || session != p.revision.load(SeqCst)
                    || number <= l.number
                {
                    return gone();
                }
                l.number = number;
                let Some((condition, device)) =
                    p.admission
                        .history()
                        .candidate(session, subscription, id, now)
                else {
                    return invalid();
                };
                if generation != current
                    || status.config_busy()
                    || device.is_some_and(|m| {
                        !status
                            .midi
                            .learned_input_current(current, m.port, m.serial, m.connection)
                    })
                {
                    return invalid();
                }
                if Instant::now() >= l.until || !p.valid(l.boundary) {
                    return gone();
                }
                self.close(p);
                (
                    200,
                    json!({"ended":true,"session":session,"number":number,"subscription":subscription,"id":id,"condition":condition,"inputs":p.snapshot()}),
                )
            }
            Request::Ready {
                base,
                generation,
                midi,
            } => {
                if self.active()
                    || base != p.revision.load(SeqCst)
                    || generation != current
                    || status.config_busy()
                    || midi.is_some_and(|m| {
                        !status
                            .midi
                            .learned_input_current(current, m.port, m.serial, m.connection)
                    })
                {
                    return invalid();
                }
                (200, p.snapshot())
            }
            _ => unreachable!(),
        }
    }
    #[cfg(test)]
    fn apply(
        &mut self,
        p: &Port,
        config: u64,
        request: Request,
        permit: Option<OwnedSemaphorePermit>,
        now: Instant,
    ) -> Reply {
        self.commit(p, config, request, permit, now, p.boundary.load(SeqCst))
    }
    fn commit(
        &mut self,
        p: &Port,
        config: u64,
        request: Request,
        permit: Option<OwnedSemaphorePermit>,
        now: Instant,
        boundary: u64,
    ) -> Reply {
        self.expire(p, now);
        if !p.valid(boundary) {
            return unavailable();
        }
        match request {
            Request::Choose { .. } | Request::Ready { .. } => unreachable!(),
            Request::Start {
                direction,
                mode,
                generation,
                base,
                request_id,
                keys,
                source,
                port,
            } => {
                if mode == Mode::Learn && direction.is_some() {
                    return (400, json!({"error":"direction"}));
                }
                let direction = direction.unwrap_or_default();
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
                    monitor: None,
                    _permit: permit.unwrap(),
                    mode,
                    token,
                    number: 0,
                    hard: now + limit,
                    until: now + TTL,
                    keys: keys.then_some(now + MINUTE),
                    boundary,
                    next_read: now,
                    prune: None,
                });
                self.last_start = Some(request_id);
                if mode == Mode::Learn {
                    p.admission.advance()
                }
                let session = p.revision.fetch_add(1, SeqCst) + 1;
                let subscription = p.admission.1.open(
                    self.lease.as_ref().unwrap(),
                    session,
                    source,
                    port,
                    direction,
                );
                if !p.valid(boundary) {
                    self.close(p);
                    return unavailable();
                }
                (
                    200,
                    json!({"contract":"monitor_v2","direction":direction,"session":session,"subscription":subscription,"token":token,"heartbeat_ms":2000,"ttl_ms":TTL.as_millis(),"limit_ms":limit.as_millis(),"keys_ms":if keys{60000}else{0},"inputs":p.snapshot()}),
                )
            }
            Request::Read {
                token,
                session,
                number,
                ..
            } => {
                let Some(l) = &mut self.lease else {
                    return gone();
                };
                if l.token != token || session != p.revision.load(SeqCst) || number <= l.number {
                    return gone();
                }
                l.number = number;
                if now < l.next_read {
                    return (429, json!({"error":"rate"}));
                }
                l.next_read = now + Duration::from_millis(100);
                (200, json!({"number":number}))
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
                    l.prune = p.admission.1.renew(l.until);
                    (
                        200,
                        json!({"session":session,"number":number,"ttl_ms":(l.until-now).as_millis(),"keys_ms":l.keys.map_or(0,|t|(t-now).as_millis())}),
                    )
                } else if matches!(
                    action,
                    Action::Pause | Action::Resume | Action::Clear | Action::Retry
                ) {
                    if (l.mode == Mode::Learn) != matches!(action, Action::Retry) {
                        return busy();
                    }
                    p.admission.1.change(action)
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
