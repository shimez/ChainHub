//! Keyboard ingress. Only the core consumes tickets. The hook never takes
//! the control lock or retains a reference to a configuration document.
mod coordination;
mod monitor;
pub(crate) use monitor::{Monitor, observed_name};
pub(crate) mod output;
mod state;
#[cfg(test)]
mod tests;
mod worker;
use crate::{engine::Engine, logging::Log};
use chainhub::config::{Match, TriggerId, ValidatedConfig};
use serde_json::{Value, json};
use state::Table;
use std::{
    io,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use uuid::Uuid;

const CAPACITY: usize = 32;
const LEASE: Duration = Duration::from_secs(30);

pub struct Ticket {
    observed: Option<crate::inputs::history::Arrival>,
    stamp: u64,
    generation: u64,
    epoch: u64,
    index: usize,
    id: TriggerId,
}
struct Gate {
    inputs: Arc<crate::inputs::Port>,
    // Low bit: accepting. All other bits identify the admission epoch.
    epoch: AtomicU64,
    saturated: AtomicU64,
    tx: mpsc::Sender<Ticket>,
    wake: Arc<tokio::sync::Notify>,
    watch: Arc<output::Watch>,
    output: Mutex<Option<output::Output>>,
    fenced: AtomicBool,
    retiring: AtomicBool,
    session_change: AtomicBool,
    unavailable: AtomicBool,
    failed: AtomicBool,
}
impl Gate {
    fn close(&self) {
        self.epoch
            .fetch_update(SeqCst, SeqCst, |v| Some(v.wrapping_add(2) & !1))
            .unwrap();
    }
    fn submit(&self, ticket: Ticket) {
        match self.tx.try_send(ticket) {
            Ok(()) => self.wake.notify_one(),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.saturated.fetch_add(1, SeqCst);
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }
}

#[derive(Default)]
struct Control {
    next_allowed: bool,
    allowed: bool,
    release: Option<(output::Receipt, Instant)>,
    release_state: &'static str,
    output_next: bool,
    reset: Option<coordination::Reset>,
    active: Option<Arc<Table>>,
    next: Option<Arc<Table>>,
    worker: Option<worker::Worker>,
    lease: Option<(Uuid, Instant)>,
    expiry: Option<tokio::task::AbortHandle>,
    runtime: Option<tokio::runtime::Handle>,
    generation: u64,
    exiting: bool,
}

pub struct Keyboard {
    #[cfg(test)]
    live: AtomicBool,
    #[cfg(test)]
    pub deny_prepare: AtomicBool,
    gate: Arc<Gate>,
    control: Mutex<Control>,
    receiver: Mutex<Option<mpsc::Receiver<Ticket>>>,
}
impl Keyboard {
    #[cfg(test)]
    pub fn new() -> Arc<Self> {
        Self::with_inputs(Arc::new(crate::inputs::Port::new(Default::default())))
    }
    pub fn registering(&self) -> bool {
        self.control.lock().unwrap().lease.is_some()
    }
    pub fn with_inputs(inputs: Arc<crate::inputs::Port>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel(CAPACITY);
        Arc::new(Self {
            #[cfg(test)]
            live: AtomicBool::new(false),
            #[cfg(test)]
            deny_prepare: AtomicBool::new(false),
            gate: Arc::new(Gate {
                inputs,
                epoch: AtomicU64::new(0),
                saturated: AtomicU64::new(0),
                tx,
                wake: Arc::default(),
                watch: Arc::default(),
                output: Mutex::default(),
                fenced: AtomicBool::new(false),
                retiring: AtomicBool::new(false),
                session_change: AtomicBool::new(false),
                unavailable: AtomicBool::new(false),
                failed: AtomicBool::new(false),
            }),
            receiver: Mutex::new(Some(rx)),
            control: Mutex::default(),
        })
    }
    pub fn receiver(&self) -> mpsc::Receiver<Ticket> {
        self.control.lock().unwrap().runtime = Some(tokio::runtime::Handle::current());
        self.receiver
            .lock()
            .unwrap()
            .take()
            .expect("one keyboard consumer")
    }
    pub async fn notified(&self) {
        self.gate.wake.notified().await;
    }
    pub fn invalidate(&self) {
        self.gate.epoch.fetch_add(2, SeqCst);
    }
    pub fn close(&self) {
        self.gate.close();
    }
    pub fn accept(
        &self,
        t: Ticket,
        generation: u64,
        config: &ValidatedConfig,
        engine: &mut Engine<'_>,
        log: &mut Log,
    ) {
        let raw = config.config();
        if !self.gate.inputs.admission.accepts(t.stamp)
            || t.generation != generation
            || t.epoch & 1 == 0
        {
            return;
        }
        if let Some(row) = raw.triggers.get(t.index)
            && row.enabled
            && row.id() == t.id
            && matches!(row.condition, Match::Keyboard(_))
        {
            // Serialize the last check with the acknowledgement of a capture lease.
            let _control = self.control.lock().unwrap();
            if self.gate.epoch.load(SeqCst) == t.epoch {
                engine.request_from(row.chain_id, Rc::from([]), log, None, t.observed);
            }
        }
    }

    // Build the lookup and await initial hook registration on the existing
    // configuration worker, before changing any live socket or MIDI binding.
    pub fn prepare(&self, cfg: &ValidatedConfig, generation: u64) -> io::Result<()> {
        let next = Table::build(cfg, generation).map(Arc::new);
        let ready = {
            let mut c = self.control.lock().unwrap();
            if c.exiting {
                return Err(io::Error::other("Keyboard exiting"));
            }
            c.next = next;
            c.output_next = coordination::needs_output(cfg);
            c.next_allowed = cfg.config().keyboard_output.enabled;
            #[cfg(test)]
            if c.next.is_some() && self.deny_prepare.swap(false, SeqCst) {
                return Err(io::Error::other("Keyboard test refusal"));
            }
            if (c.next.is_none() && !c.output_next) || self.simulated() {
                return Ok(());
            }
            Self::reap(&mut c);
            if let Some(worker) = &c.worker {
                if worker.stopping {
                    return Err(io::Error::other("Keyboard 解放未確認"));
                }
                return Ok(());
            }
            self.gate.failed.store(false, SeqCst);
            let (worker, ready) = worker::Worker::start(self.gate.clone(), c.next.is_some())?;
            c.worker = Some(worker);
            ready
        };
        if ready.recv_timeout(Duration::from_millis(750)) != Ok(true) {
            let mut c = self.control.lock().unwrap();
            if let Some(w) = &mut c.worker {
                w.stop();
            }
            return Err(io::Error::other(
                "Keyboard 監視を開始できません。再適用してください。",
            ));
        }
        Ok(())
    }
    fn reap(c: &mut Control) {
        if c.worker.as_ref().is_some_and(|w| w.finished())
            && let Some(mut w) = c.worker.take()
            && !w.released()
        {
            c.worker = Some(w);
        }
    }
    pub fn discard(&self) {
        let mut c = self.control.lock().unwrap();
        c.next = None;
        c.output_next = false;
        if c.active.is_none()
            && self.gate.output.lock().unwrap().is_none()
            && let Some(w) = &mut c.worker
        {
            w.stop();
        }
    }
    fn simulated(&self) -> bool {
        #[cfg(test)]
        return !self.live.load(SeqCst);
        #[cfg(not(test))]
        false
    }
    fn refresh(&self, c: &mut Control) {
        self.close();
        if self.simulated() {
            if c.lease.is_none() && !c.exiting && self.gate.ready() {
                self.gate.resume_output();
                if c.active.is_some() {
                    self.gate.epoch.fetch_or(1, SeqCst);
                }
            }
            return;
        }
        if let Some(w) = &mut c.worker {
            if (c.active.is_none() && self.gate.output.lock().unwrap().is_none() && !w.monitoring())
                || c.exiting
            {
                w.stop();
            } else if !w.stopping {
                w.update(if c.lease.is_some() {
                    None
                } else {
                    c.active.clone()
                });
            }
        }
    }
    pub fn publish(&self, generation: u64) {
        let mut c = self.control.lock().unwrap();
        c.generation = generation;
        c.lease = None;
        if let Some(task) = c.expiry.take() {
            task.abort();
        }
        c.active = c.next.take();
        c.release = None;
        c.release_state = "idle";
        c.allowed = c.next_allowed;
        if c.output_next && !self.simulated() {
            let mut slot = self.gate.output.lock().unwrap();
            if slot.is_none() {
                match output::Output::start(
                    self.gate.inputs.admission.clone(),
                    generation,
                    self.gate.wake.clone(),
                    self.gate.watch.clone(),
                ) {
                    Ok(o) => {
                        o.pause_idle();
                        *slot = Some(o)
                    }
                    Err(_) => {
                        self.gate.failed.store(true, SeqCst);
                        self.gate.fenced.store(true, SeqCst);
                        return;
                    }
                }
            }
        }
        self.gate.fenced.store(false, SeqCst);
        self.refresh(&mut c);
    }
    pub fn begin(self: &Arc<Self>, generation: u64) -> Option<Uuid> {
        let mut c = self.control.lock().unwrap();
        if c.exiting
            || generation != c.generation
            || c.reset.is_some()
            || c.lease.is_some()
            || !self.gate.ready()
            || self
                .gate
                .output
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|o| !o.pause_idle())
        {
            return None;
        }
        let token = Uuid::new_v4();
        let deadline = Instant::now() + LEASE;
        c.lease = Some((token, deadline));
        self.gate.fenced.store(true, SeqCst);
        self.refresh(&mut c);
        let weak = Arc::downgrade(self);
        // A failed HTTP server must not cancel the lease timer on the core.
        let runtime = c
            .runtime
            .clone()
            .unwrap_or_else(tokio::runtime::Handle::current);
        let expiry = runtime.spawn(async move {
            tokio::time::sleep_until(deadline.into()).await;
            if let Some(k) = weak.upgrade() {
                k.end(token);
            }
        });
        c.expiry = Some(expiry.abort_handle());
        Some(token)
    }
    pub fn end(&self, token: Uuid) -> bool {
        let mut c = self.control.lock().unwrap();
        let Some((owner, deadline)) = c.lease else {
            return false;
        };
        if token != owner {
            return false;
        }
        if let Some(task) = c.expiry.take() {
            task.abort();
        }
        c.lease = None;
        if c.reset.is_none() {
            self.gate.fenced.store(false, SeqCst)
        }
        self.refresh(&mut c);
        Instant::now() < deadline
    }
    pub fn snapshot(&self) -> Value {
        let mut c = self.control.lock().unwrap();
        Self::reap(&mut c);
        let state = if c.worker.as_ref().is_some_and(|w| w.stopping) || self.output_fault() {
            "release_unconfirmed"
        } else if c.lease.is_some() {
            "registering"
        } else if c.active.is_none() {
            "empty"
        } else if !cfg!(test) && (c.worker.is_none() || self.gate.failed.load(SeqCst)) {
            "unavailable"
        } else if self.gate.epoch.load(SeqCst) & 1 == 0 {
            "synchronizing"
        } else {
            "registered"
        };
        let slot = self.gate.output.lock().unwrap();
        let release = if slot.as_ref().is_some_and(output::Output::fault) && c.release.is_none() {
            "unconfirmed"
        } else if c.reset.is_some() {
            "releasing"
        } else if c.release_state.is_empty() {
            "idle"
        } else {
            c.release_state
        };
        json!({"state":state,"count":c.active.as_ref().map_or(0,|t|t.count),
            "output":{"enabled":c.allowed,"held":slot.as_ref().map_or(0,output::Output::held),"release":release,
            "generation":c.generation,"detail":slot.as_ref().map(output::Output::diagnostic),
            "ready":self.gate.ready()&&slot.as_ref().is_some_and(|o|!o.paused()&&!o.fault())},
            "saturated":self.gate.saturated.load(SeqCst)})
    }
    pub async fn shutdown(&self, deadline: Instant) -> bool {
        self.gate.fenced.store(true, SeqCst);
        self.gate.close();
        let output_ok = self.retire_output(deadline);
        {
            let mut c = self.control.lock().unwrap();
            c.exiting = true;
            c.lease = None;
            c.next = None;
            c.active = None;
            if let Some(task) = c.expiry.take() {
                task.abort();
            }
            self.refresh(&mut c);
        }
        loop {
            {
                let mut c = self.control.lock().unwrap();
                Self::reap(&mut c);
                if c.worker.is_none() {
                    return output_ok;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep_until(
                (Instant::now() + Duration::from_millis(5))
                    .min(deadline)
                    .into(),
            )
            .await;
        }
    }
}
