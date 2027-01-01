use crate::keyboard::output::{Outcome as KeyOutcome, Owner, Receipt as KeyReceipt};
use crate::logging::Log;
use crate::midi::{Midi, Outcome, Receipt, Request};
use chainhub::config::http;
use chainhub::config::key_output::KeyAction;
use chainhub::{
    config::{Action, Chain, ChainId, Endpoint, LogMode, Retrigger, ValidatedConfig},
    obs, osc,
    value::Value,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fmt, io,
    pin::Pin,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};
use uuid::Uuid;

mod monitor;
mod pair;
#[cfg(test)]
thread_local! {
    pub(crate) static PAIR_TIMING: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    pub(crate) static PAIR_WAITS: std::cell::RefCell<Vec<(Instant,Duration,Instant)>> = const {std::cell::RefCell::new(Vec::new())};
    pub(crate) static PAIR_COLLECTION: std::cell::Cell<Duration> = const {std::cell::Cell::new(Duration::ZERO)};
}
use pair::Pair;
mod request;
use crate::inputs::history::Arrival;
#[cfg(test)]
mod tests;

/// One ticket per root execution, never shared between configuration generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ticket {
    chain: ChainId,
    serial: u64,
}
// Each new suspension gets a fresh identity, even on a second visit to
// the same callee and action. Retries keep the original registration.
type Registration = Rc<Ticket>;
enum Phase {
    Http(usize, u64),
    Keyboard(KeyReceipt, bool),
    Ready,
    Midi(Receipt),
    Obs(Registration, obs::Key, u64, obs::Cancellation),
    Waiting(Instant, Registration),
    Sending(Vec<u8>, Endpoint, Registration),
}
struct PendingObs {
    registration: Registration,
    result: Pin<Box<dyn Future<Output = obs::Completion>>>,
}
struct Frame<'a> {
    chain: ChainId,
    actions: &'a [Action],
    pc: usize,
    iteration: Option<Iteration>,
}
struct Iteration {
    index: Value,
    count: i32,
}
impl<'a> Frame<'a> {
    fn start(chain: &'a Chain) -> Self {
        Self {
            chain: chain.id(),
            actions: &chain.actions,
            pc: 0,
            iteration: None,
        }
    }
    fn index(&self) -> Option<&Value> {
        self.iteration.as_ref().map(|it| &it.index)
    }
    // Parents end at the immediate enclosing block. A Chain frame starts
    // a fresh position path even when the call itself is inside a Loop.
    fn position(&self, parents: &[Frame<'_>], f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut start = parents.len();
        if self.iteration.is_some() {
            start = parents.iter().rposition(|p| p.iteration.is_none()).unwrap();
        }
        for frame in &parents[start..] {
            write!(f, "{}.", frame.pc + 1)?;
        }
        write!(f, "{}", self.pc + 1)?;
        if let Some(Value::Int32(n)) = self.index() {
            write!(f, " iteration={n}")?;
        }
        Ok(())
    }
}
struct Run<'a> {
    key_picked: Option<Arc<std::sync::atomic::AtomicBool>>,
    source: Option<Arrival>,
    observation: std::cell::Cell<Option<Arrival>>,
    word: Option<u32>,
    pair: Option<Pair>,
    midi_source: Option<u64>,
    keys: Option<KeyGuard>,
    current: Frame<'a>,
    parents: Vec<Frame<'a>>,
    key: Ticket,
    input: Rc<[Value]>,
    phase: Phase,
}
// Errors have many exits (including nested frames and asynchronous completions).
// Only the root's successful end disarms cancellation.
struct KeyGuard {
    keyboard: Arc<crate::keyboard::Keyboard>,
    owner: Owner,
    previous: HashMap<u8, u64>,
    finished: bool,
}
impl KeyGuard {
    fn finish(&mut self, success: bool) -> Option<KeyReceipt> {
        self.finished = true;
        self.keyboard.finish_keys(self.owner, success)
    }
}
impl Drop for KeyGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.finish(false);
        }
    }
}
pub struct Engine<'a> {
    pub http: Option<Arc<http::Pool>>,
    pending_http: Vec<http::Ticket>,
    key_wait: Vec<Ticket>,
    config: &'a ValidatedConfig,
    session: Uuid,
    next: u64,
    runs: HashMap<ChainId, Run<'a>>,
    ready: VecDeque<Ticket>,
    deadlines: BTreeMap<(Instant, u64), Registration>,
    writes: VecDeque<Registration>,
    exiting: bool,
    obs: Option<Arc<obs::Client>>,
    pub midi: Option<Arc<Midi>>,
    pub keyboard: Option<Arc<crate::keyboard::Keyboard>>,
    pub admission: crate::inputs::Admission,
    pending_midi: BTreeMap<(Instant, u64), Ticket>,
    releases: BTreeMap<(Instant, u64), Run<'a>>,
    settings: u64,
    wait_id: u64,
    pending_obs: Vec<PendingObs>,
    pub obs_failure: Option<(String, Option<serde_json::Value>)>,
    pub obs_cancel: Option<(String, obs::Outcome)>,
}

impl<'a> Engine<'a> {
    #[cfg(test)]
    pub fn new(config: &'a ValidatedConfig) -> Self {
        Self::resume(config, Uuid::new_v4(), 0)
    }
    pub fn sequence(&self) -> (Uuid, u64) {
        (self.session, self.next)
    }
    pub fn resume(config: &'a ValidatedConfig, session: Uuid, next: u64) -> Self {
        Self {
            key_wait: vec![],
            config,
            session,
            next,
            runs: HashMap::new(),
            ready: VecDeque::new(),
            deadlines: BTreeMap::new(),
            writes: VecDeque::new(),
            exiting: false,
            obs: None,
            midi: None,
            keyboard: None,
            admission: Default::default(),
            pending_midi: BTreeMap::new(),
            releases: BTreeMap::new(),
            settings: 0,
            wait_id: 0,
            pending_obs: Vec::new(),
            http: None,
            pending_http: Vec::new(),
            obs_failure: None,
            obs_cancel: None,
        }
    }
    fn event(&self, log: &mut Log, level: &str, run: &Run<'_>, msg: impl fmt::Display) {
        let frame = &run.current;
        log.record(
            level,
            "engine",
            format_args!(
                "exec={}:{} root={:?} chain={:?} action={} {msg}",
                self.session,
                run.key.serial,
                run.key.chain,
                frame.chain,
                fmt::from_fn(|f| {
                    frame.position(&run.parents, f)?;
                    if matches!(level, "ERROR" | "DEBUG") || matches!(run.phase, Phase::Obs(..)) {
                        let mut child = frame.chain;
                        for (i, caller) in run.parents.iter().enumerate().rev() {
                            if caller.chain != child {
                                write!(f, " caller={:?}:", caller.chain)?;
                                caller.position(&run.parents[..i], f)?;
                                child = caller.chain;
                            }
                        }
                    }
                    Ok(())
                })
            ),
        );
    }
    fn debug(&self) -> bool {
        self.config.config().log_mode == LogMode::Debug
    }
    pub fn active_count(&self) -> usize {
        self.runs.len()
    }
    pub fn attach_obs(&mut self, client: Arc<obs::Client>, settings: u64) {
        self.obs = Some(client);
        self.settings = settings;
    }
    pub fn has_obs(&self) -> bool {
        !self.pending_obs.is_empty()
    }

    // The transport reserves at most nine control notifications. Poll those
    // futures directly; no relay task, second queue, or cross-thread Rc.
    pub async fn next_obs(&mut self) -> (Registration, obs::Completion) {
        std::future::poll_fn(|cx| {
            for i in 0..self.pending_obs.len() {
                if let Poll::Ready(done) = self.pending_obs[i].result.as_mut().poll(cx) {
                    let pending = self.pending_obs.swap_remove(i);
                    return Poll::Ready((pending.registration, done));
                }
            }
            Poll::Pending
        })
        .await
    }
    fn obs_error(
        &mut self,
        run: &Run<'_>,
        log: &mut Log,
        outcome: Option<serde_json::Value>,
        reason: impl fmt::Display,
    ) {
        let Action::Obs { action, .. } = &run.current.actions[run.current.pc] else {
            unreachable!()
        };
        let text = format!(
            "OBS generation={} root={:?} run={} operation={} {reason}",
            self.settings,
            run.key.chain,
            run.key.serial,
            action.label()
        );
        self.event(log, "ERROR", run, &text);
        self.obs_failure = Some((
            format!(
                "{text} chain={:?} action={}",
                run.current.chain,
                fmt::from_fn(|f| run.current.position(&run.parents, f))
            ),
            outcome,
        ));
    }
    fn failed_obs(
        &mut self,
        mut run: Run<'a>,
        log: &mut Log,
        outcome: obs::Outcome,
        reason: impl fmt::Display,
    ) {
        let Action::Obs {
            stop_on_failure, ..
        } = run.current.actions[run.current.pc]
        else {
            unreachable!()
        };
        let proceed = stop_on_failure.continues(outcome.failure_class()) && !self.exiting;
        let decision = if proceed { "continued" } else { "stopped" };
        self.obs_error(
            &run,
            log,
            Some(outcome.detail()),
            format_args!("{reason} decision={decision}"),
        );
        if proceed {
            // Do not report a successful action. Preserve the current run's key owner.
            run.current.pc += 1;
            self.schedule(run, log);
        }
    }
    pub fn finish_obs(
        &mut self,
        (registration, done): (Registration, obs::Completion),
        log: &mut Log,
    ) {
        let Some(run) = self.runs.get(&registration.chain) else {
            return;
        };
        let Phase::Obs(current, key, connection, _) = &run.phase else {
            return;
        };
        if !Rc::ptr_eq(current, &registration) || run.key != *registration {
            return;
        }
        let matches = done.key == *key
            && done.key.chain == run.key.chain.uuid()
            && done.key.run == run.key.serial
            && done.key.settings == self.settings
            && done.generation == *connection;
        let run = self.runs.remove(&registration.chain).unwrap();
        let Action::Obs { action, .. } = &run.current.actions[run.current.pc] else {
            unreachable!()
        };
        let kind = done.request.map(|(_, kind)| kind);
        let write = kind == Some(action.label());
        let read = kind.is_some() && kind == action.read_label();
        let consistent = match done.outcome {
            obs::Outcome::Unsent(_) => kind.is_none() && done.stage == obs::Stage::Unsent,
            obs::Outcome::ReadFailed(_) => read && done.stage != obs::Stage::Unsent,
            obs::Outcome::Unknown(_) => write && done.stage != obs::Stage::Unsent,
            obs::Outcome::Rejected(_) => (read || write) && done.stage == obs::Stage::Awaiting,
            obs::Outcome::Success => write && done.stage == obs::Stage::Awaiting,
        };
        // The ticket is one-shot. A mismatched terminal on this exact ticket
        self.observe(
            &run,
            if matches && consistent {
                monitor::obs_status(done.outcome)
            } else {
                ("unknown", "unknown", None)
            },
            &[],
        );
        // cannot be retried; fail closed rather than leaving a stranded run.
        if !matches || !consistent {
            self.obs_error(
                &run,
                log,
                Some(serde_json::json!({"reason":{"code":"obs.correlation"}})),
                "terminal correlation mismatch",
            );
        } else if done.outcome == obs::Outcome::Success {
            self.advance(run, log);
        } else {
            let reason = match done.outcome {
                obs::Outcome::Rejected(code) => obs::Failure::Status(code),
                obs::Outcome::Unknown(e)
                | obs::Outcome::Unsent(e)
                | obs::Outcome::ReadFailed(e) => e,
                obs::Outcome::Success => obs::Failure::Malformed,
            };
            self.failed_obs(
                run,
                log,
                done.outcome,
                format_args!(
                    "connection={} wait={} request={:?} stage={:?} {:?} {}",
                    done.generation,
                    done.key.wait,
                    done.request,
                    done.stage,
                    done.outcome,
                    reason.description()
                ),
            );
        }
    }
    fn cancel_obs(&self, run: &Run<'_>, log: &mut Log) -> Option<(String, obs::Outcome)> {
        if let Phase::Obs(_, key, generation, cancel) = &run.phase {
            let stopped = cancel.stop();
            self.observe(
                run,
                stopped
                    .or_else(|| cancel.terminal())
                    .map(monitor::obs_status)
                    .unwrap_or(("unknown", "unknown", None)),
                &[],
            );
            let result = stopped?;
            let Action::Obs { action, .. } = &run.current.actions[run.current.pc] else {
                unreachable!()
            };
            let stage = match result {
                obs::Outcome::Unknown(_) => "送信開始済み・結果不明",
                obs::Outcome::ReadFailed(_) => "読取中",
                _ => "未送信",
            };
            let text = format!(
                "OBS generation={} connection={generation} wait={} operation={} {result:?} {stage}",
                key.settings,
                key.wait,
                action.label()
            );
            self.event(log, "INFO", run, &text);
            return Some((
                format!(
                    "{text} root={} run={} action={}",
                    key.chain,
                    key.run,
                    fmt::from_fn(|f| run.current.position(&run.parents, f))
                ),
                result,
            ));
        }
        None
    }
    pub fn has_ready(&self) -> bool {
        !self.ready.is_empty()
    }
    pub fn has_pending_send(&self) -> bool {
        !self.writes.is_empty()
    }
    #[cfg(test)]
    pub(super) fn counts(&self) -> [usize; 4] {
        [
            self.runs.len(),
            self.ready.len(),
            self.deadlines.len(),
            self.writes.len(),
        ]
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.deadlines
            .keys()
            .next()
            .into_iter()
            .chain(self.pending_midi.keys().next())
            .chain(self.releases.keys().next())
            .map(|k| k.0)
            .min()
    }
    fn midi_error(
        &self,
        run: &Run<'_>,
        log: &mut Log,
        detail: serde_json::Value,
        reason: impl fmt::Display,
    ) {
        let message = format!(
            "MIDI · {}: {reason}",
            self.config.chain(run.current.chain).unwrap().name
        );
        self.event(log, "ERROR", run, &message);
        if let Some(m) = &self.midi {
            m.diagnose(message,serde_json::json!({"chain":self.config.chain(run.current.chain).unwrap().name,"reason":detail}))
        }
    }
    fn cancel_midi(&self, run: &Run<'_>, log: &mut Log) {
        if let Phase::Midi(r) = &run.phase {
            let result = r.cancel();
            self.observe_midi(run, result);
            if !matches!(result, Outcome::Success | Outcome::Cancelled) {
                self.midi_error(run, log, result.diagnostic(), result);
            }
        }
    }
    // Consume only the receipt still held by this exact suspension. A stale
    // wake never carries a result into a new run or subsequent loop iteration.
    pub fn finish_midi(&mut self, log: &mut Log) -> bool {
        self.finish_midi_at(Instant::now(), log)
    }
    pub(crate) fn finish_midi_at(&mut self, now: Instant, log: &mut Log) -> bool {
        if self.collect_release(log) {
            return true;
        }
        let Some((key, result)) = self.pending_midi.values().find_map(|key| {
            let run = self.runs.get(&key.chain)?;
            let Phase::Midi(r) = &run.phase else {
                return None;
            };
            if let Some(Pair::Holding(end)) = run.pair {
                return (now >= end).then_some((*key, Outcome::Success));
            }
            r.result().map(|out| (*key, out))
        }) else {
            return false;
        };
        let run = self.runs.remove(&key.chain).unwrap();
        let Phase::Midi(r) = &run.phase else {
            unreachable!()
        };
        self.pending_midi.remove(&(run.midi_deadline(), key.serial));
        if run.pair.is_some() {
            self.finish_pair(run, result, now, log);
            return true;
        }
        let req = r.key();
        self.observe_midi(&run, result);
        let m = self.midi.as_ref().unwrap();
        if result == Outcome::Success
            && run.key == key
            && req.root == key.chain.uuid()
            && req.execution == key.serial
            && req.generation == self.settings
            && m.current(r)
        {
            self.advance(run, log);
        } else {
            let reason = if result == Outcome::Success {
                "送信API成功後に接続または実行が失効しました".into()
            } else {
                result.to_string()
            };
            self.midi_error(
                &run,
                log,
                result.diagnostic(),
                format_args!(
                    "{} (request={} output={} connection={})",
                    reason,
                    req.id,
                    req.output,
                    r.connection()
                ),
            );
        }
        true
    }
    #[cfg(test)]
    pub fn request(&mut self, id: ChainId, input: Rc<[Value]>, log: &mut Log) {
        self.request_from(id, input, log, None, None)
    }
    pub fn request_from(
        &mut self,
        id: ChainId,
        input: Rc<[Value]>,
        log: &mut Log,
        midi_source: Option<u64>,
        source: Option<Arrival>,
    ) {
        if self.exiting {
            return;
        }
        // Only external roots pass here. Admission precedes even Restart cancellation.
        if self.admission.stamp() & 1 != 0 {
            return;
        }
        #[cfg(feature = "trial")]
        if crate::trial::sample().remaining_ms == 0 {
            return;
        }
        let chain = self.config.chain(id).expect("validated trigger reference");
        let mut restarting = None;
        if let Some(old) = self.runs.get(&id) {
            if chain.retrigger == Retrigger::Ignore {
                if self.debug() {
                    self.event(log, "DEBUG", old, "ignore")
                }
                return;
            }
            let mut old = self.runs.remove(&id).unwrap();
            restarting = old.keys.as_mut().and_then(|k| k.finish(false));
            self.abandoned(&old);
            self.event(log, "INFO", &old, "stopped: restart");
            match old.phase {
                Phase::Http(id, _) => self.cancel_http(id, &old, log),
                Phase::Keyboard(_, waiting) => {
                    self.key_wait.retain(|k| *k != old.key);
                    if waiting
                        && let Phase::Keyboard(r, _) =
                            std::mem::replace(&mut old.phase, Phase::Ready)
                    {
                        restarting = Some(r)
                    }
                }
                Phase::Midi(_) => {
                    self.pending_midi
                        .remove(&(old.midi_deadline(), old.key.serial));
                    self.stop_midi(old, log);
                }
                Phase::Obs(ref reg, ..) => {
                    if let Some(text) = self.cancel_obs(&old, log) {
                        self.obs_cancel = Some(text)
                    }
                    self.pending_obs
                        .retain(|item| !Rc::ptr_eq(reg, &item.registration));
                }
                Phase::Ready => self.ready.retain(|k| *k != old.key),
                Phase::Waiting(d, _) => {
                    self.deadlines.remove(&(d, old.key.serial));
                }
                Phase::Sending(..) => self.writes.retain(|k| **k != old.key),
            }
        }
        self.next = self
            .next
            .checked_add(1)
            .expect("execution counter exhausted");
        let key = Ticket {
            chain: id,
            serial: self.next,
        };
        let run = Run {
            key_picked: None,
            source,
            observation: Default::default(),
            word: None,
            pair: None,
            midi_source,
            keys: None,
            current: Frame::start(chain),
            parents: Vec::new(),
            key,
            input,
            phase: Phase::Ready,
        };
        if let Some(r) = restarting {
            self.wait_keys(run, r, true);
            return;
        }
        self.event(log, "INFO", &run, "started");
        self.schedule(run, log);
    }
    fn schedule(&mut self, mut run: Run<'a>, log: &mut Log) {
        if run.parents.is_empty() && run.current.pc == run.current.actions.len() {
            if let Some(k) = run.keys.as_mut() {
                k.finish(true);
            }
            self.event(log, "INFO", &run, "completed");
            return;
        }
        run.phase = Phase::Ready;
        self.ready.push_back(run.key);
        self.runs.insert(run.key.chain, run);
    }
    fn advance(&mut self, mut run: Run<'a>, log: &mut Log) {
        if self.debug() {
            self.event(log, "DEBUG", &run, "action completed")
        }
        run.current.pc += 1;
        self.schedule(run, log);
    }
    fn wait_keys(&mut self, mut run: Run<'a>, receipt: KeyReceipt, restart: bool) {
        run.phase = Phase::Keyboard(receipt, restart);
        self.key_wait.push(run.key);
        self.runs.insert(run.key.chain, run);
    }
    pub fn poll_keys(&mut self, log: &mut Log) -> bool {
        if !self.key_wait.is_empty() && self.keyboard.as_ref().is_some_and(|k| k.output_fault()) {
            self.cancel_key_waits(log);
            return true;
        }
        let ready = self.key_wait.iter().enumerate().find_map(|(i, k)| {
            let run = self.runs.get(&k.chain)?;
            if run.key != *k {
                return None;
            }
            let Phase::Keyboard(r, restart) = &run.phase else {
                return None;
            };
            let result = match r.try_recv() {
                Ok(v) => v,
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                Err(_) => Err(crate::keyboard::output::Error::Closed),
            };
            Some((i, *restart, result))
        });
        let Some((i, restart, result)) = ready else {
            return false;
        };
        let ticket = self.key_wait.swap_remove(i);
        let run = self.runs.remove(&ticket.chain).unwrap();
        if !restart {
            self.observe_key(&run, result)
        }
        match result {
            Ok(_) if restart => {
                self.event(log, "INFO", &run, "started");
                self.schedule(run, log)
            }
            Ok(outcome) => {
                if outcome != KeyOutcome::Done {
                    self.event(log, "WARN", &run, format_args!("keyboard {outcome:?}"))
                }
                self.advance(run, log)
            }
            Err(e) => self.event(log, "ERROR", &run, format_args!("keyboard {e:?}")),
        }
        true
    }
    pub fn cancel_key_waits(&mut self, log: &mut Log) {
        for key in std::mem::take(&mut self.key_wait) {
            if let Some(run) = self.runs.remove(&key.chain) {
                self.abandoned(&run);
                self.event(log, "ERROR", &run, "keyboard request invalidated");
            }
        }
    }
    pub fn stop(&mut self, reason: &str, exiting: impl Fn() -> bool, log: &mut Log) {
        self.stop_others(reason, exiting, log);
    }
    fn stop_others(
        &mut self,
        reason: &str,
        exiting: impl Fn() -> bool,
        log: &mut Log,
    ) -> Option<KeyReceipt> {
        self.invalidate_http(log);
        let reset = self.keyboard.as_ref().and_then(|k| k.stop_keys());
        self.key_wait.clear();
        self.stop_midi_runs(reason, log);
        for item in &self.pending_obs {
            if let Some(run) = self.runs.get(&item.registration.chain)
                && let Some(text) = self.cancel_obs(run, log)
            {
                self.obs_cancel = Some(text);
            }
        }
        self.pending_obs.clear();
        self.ready.clear();
        self.writes.clear();
        self.deadlines.clear();
        for (_, run) in std::mem::take(&mut self.runs) {
            self.abandoned(&run);
            self.exiting |= exiting();
            self.event(log, "INFO", &run, format_args!("stopped: {reason}"))
        }
        reset
    }
    pub fn terminate(&mut self, reason: &str, log: &mut Log) {
        self.exiting = true;
        self.stop(reason, || true, log)
    }
    pub fn expire(&mut self, now: Instant, log: &mut Log) {
        let Some(deadline) = self.deadline() else {
            return;
        };
        if now < deadline {
            return;
        }
        if self
            .pending_midi
            .keys()
            .next()
            .into_iter()
            .chain(self.releases.keys().next())
            .min()
            .is_some_and(|k| k.0 == deadline)
        {
            self.finish_midi_at(now, log);
            return;
        }
        let (_, key) = self.deadlines.pop_first().unwrap();
        self.finish_wait(deadline, key, log);
    }
    fn finish_wait(&mut self, deadline: Instant, key: Registration, log: &mut Log) {
        if let Some(run) = self.runs.get(&key.chain)
            && run.key == *key
            && let Phase::Waiting(d, reg) = &run.phase
            && *d == deadline
            && Rc::ptr_eq(reg, &key)
        {
            let run = self.runs.remove(&key.chain).unwrap();
            if self.debug() {
                self.event(log, "DEBUG", &run, "wait ended")
            }
            self.advance(run, log)
        }
    }
    fn send(
        &mut self,
        mut run: Run<'a>,
        send: impl FnOnce(&[u8], &Endpoint) -> io::Result<()>,
        bytes: Vec<u8>,
        target: Endpoint,
        retry: Option<Registration>,
        log: &mut Log,
    ) {
        let result = send(&bytes, &target);
        match &result {
            Ok(()) => self.observe(&run, ("api_ok", "api_returned", None), &bytes),
            Err(e) if e.kind() != io::ErrorKind::WouldBlock => {
                self.observe(&run, ("transport", "api_returned", None), &bytes)
            }
            _ => {}
        }
        match result {
            Ok(()) => self.advance(run, log),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let reg = retry.unwrap_or_else(|| Rc::new(run.key));
                self.writes.push_back(reg.clone());
                run.phase = Phase::Sending(bytes, target, reg);
                self.runs.insert(run.key.chain, run);
            }
            Err(e) => self.event(log, "ERROR", &run, format_args!("send failed: {e}")),
        }
    }
    pub fn writable(
        &mut self,
        send: impl FnOnce(&[u8], &Endpoint) -> io::Result<()>,
        log: &mut Log,
    ) {
        let Some(key) = self.writes.pop_front() else {
            return;
        };
        if let Some(run) = self.runs.get(&key.chain)
            && run.key == *key
            && let Phase::Sending(_, _, reg) = &run.phase
            && Rc::ptr_eq(reg, &key)
        {
            let mut run = self.runs.remove(&key.chain).unwrap();
            let Phase::Sending(bytes, target, reg) =
                std::mem::replace(&mut run.phase, Phase::Ready)
            else {
                unreachable!()
            };
            self.send(run, send, bytes, target, Some(reg), log);
        }
    }
    pub fn step(
        &mut self,
        now: Instant,
        exiting: impl Fn() -> bool,
        send: impl FnOnce(&[u8], &Endpoint) -> io::Result<()>,
        log: &mut Log,
    ) {
        let Some(key) = self.ready.pop_front() else {
            return;
        };
        let mut run = self.runs.remove(&key.chain).expect("ready registration");
        debug_assert_eq!(run.key, key);
        // Each next iteration or return consumes one FIFO step.
        let Some(action) = run.current.actions.get(run.current.pc) else {
            if let Some(Iteration {
                index: Value::Int32(n),
                count,
            }) = &mut run.current.iteration
                && *n < *count
            {
                *n += 1;
                run.current.pc = 0;
                if self.debug() {
                    self.event(log, "DEBUG", &run, "next iteration");
                }
                self.schedule(run, log);
                return;
            }
            if self.debug() {
                let msg = if run.current.iteration.is_some() {
                    "loop ended"
                } else {
                    "return"
                };
                self.event(log, "DEBUG", &run, msg);
            }
            run.current = run
                .parents
                .pop()
                .expect("only nested frames queue a return");
            self.advance(run, log);
            return;
        };
        if self.debug() {
            self.event(log, "DEBUG", &run, "action started")
        }
        match action {
            Action::Keyboard(op) => {
                run.observation
                    .set(self.admission.history().operation(true));
                let Some(k) = &self.keyboard else {
                    self.observe(&run, ("denied", "unsent", None), &[]);
                    return self.event(log, "ERROR", &run, "keyboard disabled");
                };
                let guard = run.keys.get_or_insert_with(|| KeyGuard {
                    keyboard: k.clone(),
                    owner: Owner {
                        generation: self.settings,
                        serial: key.serial,
                    },
                    previous: HashMap::new(),
                    finished: false,
                });
                let previous = if let KeyAction::Up(u) = op {
                    guard.previous.get(u).copied()
                } else {
                    None
                };
                run.key_picked = run
                    .observation
                    .get()
                    .filter(|_| *op != KeyAction::ReleaseAll)
                    .map(|_| Arc::default());
                match k.send_observed(guard.owner, *op, previous, run.key_picked.clone()) {
                    Ok((id, r)) => {
                        if let KeyAction::Down(u, _) = op {
                            guard.previous.insert(*u, id);
                        }
                        self.wait_keys(run, r, false)
                    }
                    Err(e) => {
                        self.observe_key(&run, Err(e));
                        self.event(log, "ERROR", &run, format_args!("keyboard {e:?}"))
                    }
                }
            }
            Action::Midi(action) => {
                run.observation
                    .set(self.admission.history().operation(false));
                run.word = None;
                let word = match action.resolve(&run.input, run.current.index()) {
                    Ok(w) => w,
                    Err(e) => {
                        self.observe(&run, ("protected", "unsent", None), &[]);
                        return self.midi_error(&run, log,serde_json::json!({"code":"dispatch.unsent","args":{"reason":e.to_string()}}), format_args!("未送信: {e}"));
                    }
                };
                run.word = Some(word);
                if let Some(ms) = action.hold_ms() {
                    if self.releases.len() + self.pending_midi.len() >= crate::midi::PAIR_LIMIT {
                        self.observe(&run, ("busy", "unsent", None), &[]);
                        return self.midi_error(&run,log,serde_json::json!({"code":"dispatch.unsent","args":{"reason":"release capacity"}}),"Note On: release capacity");
                    }
                    run.pair = Some(Pair::On(ms));
                }
                let Some(m) = &self.midi else {
                    self.observe(&run, ("denied", "unsent", None), &[]);
                    return self.midi_error(
                        &run,
                        log,
                        serde_json::json!({"code":"dispatch.disabled"}),
                        "MIDI無効",
                    );
                };
                let output = action
                    .target(&self.config.config().midi)
                    .expect("validated output");
                self.wait_id = self
                    .wait_id
                    .checked_add(1)
                    .expect("request counter exhausted");
                let request = Request {
                    root: key.chain.uuid(),
                    execution: key.serial,
                    id: self.wait_id,
                    generation: self.settings,
                    output,
                };
                match m.submit(request, word) {
                    Ok(r) => {
                        self.pending_midi.insert((r.deadline(), key.serial), key);
                        run.phase = Phase::Midi(r);
                        self.runs.insert(key.chain, run);
                    }
                    Err(e) => {
                        self.observe(
                            &run,
                            (
                                if e == Midi::QUEUE_FULL {
                                    "busy"
                                } else {
                                    "transport"
                                },
                                "unsent",
                                None,
                            ),
                            &[],
                        );
                        self.midi_error(&run, log,serde_json::json!({"code":"dispatch.output_unsent","args":{"reason":e,"output":output.to_string()}}), format_args!("未送信: {e} ({output})"))
                    }
                }
            }
            Action::HttpRequest(request) => {
                run.observation
                    .set(self.admission.history().operation(false));
                self.start_http(run, request, log);
            }
            Action::Obs { action, .. } => {
                run.observation
                    .set(self.admission.history().operation(false));
                let op = match action.resolve(&run.input) {
                    Ok(op) => op,
                    Err(e) => {
                        self.observe(&run, ("protected", "unsent", None), &[]);
                        return self.obs_error(&run, log, None, format_args!("Unsent: {e}"));
                    }
                };
                let Some(client) = &self.obs else {
                    self.observe(&run, ("denied", "unsent", None), &[]);
                    return self.obs_error(
                        &run,
                        log,
                        Some(obs::Outcome::Unsent(obs::Failure::NotReady).detail()),
                        "Unsent: disabled",
                    );
                };
                let snap = client.snapshot();
                self.wait_id = self
                    .wait_id
                    .checked_add(1)
                    .expect("OBS wait counter exhausted");
                let id = obs::Key {
                    settings: self.settings,
                    chain: key.chain.uuid(),
                    run: key.serial,
                    wait: self.wait_id,
                };
                match client.submit(id, snap.generation, op) {
                    Ok(ticket) => {
                        let reg = Rc::new(key);
                        run.phase =
                            Phase::Obs(reg.clone(), id, snap.generation, ticket.cancellation());
                        self.pending_obs.push(PendingObs {
                            registration: reg,
                            result: Box::pin(ticket.wait()),
                        });
                        self.runs.insert(key.chain, run);
                    }
                    Err(e) => {
                        self.observe(&run, monitor::obs_status(obs::Outcome::Unsent(e)), &[]);
                        self.failed_obs(
                            run,
                            log,
                            obs::Outcome::Unsent(e),
                            format_args!("Unsent: {e:?} {} {:?}", e.description(), snap.state),
                        )
                    }
                }
            }
            Action::Loop { count, actions } => {
                let count = match count.resolve(&run.input).and_then(|v| v.loop_count()) {
                    Ok(n) => n,
                    Err(e) => return self.event(log, "ERROR", &run, e),
                };
                let chain = run.current.chain;
                run.parents.push(run.current);
                run.current = Frame {
                    chain,
                    actions,
                    pc: 0,
                    iteration: Some(Iteration {
                        index: Value::Int32(1),
                        count,
                    }),
                };
                if self.debug() {
                    self.event(
                        log,
                        "DEBUG",
                        &run,
                        format_args!("loop started count={count}"),
                    );
                }
                self.schedule(run, log);
            }
            Action::CallChain { chain_id } => {
                let chain = self
                    .config
                    .chain(*chain_id)
                    .expect("validated call reference");
                run.parents.push(run.current);
                run.current = Frame::start(chain);
                if self.debug() {
                    self.event(log, "DEBUG", &run, "call");
                }
                self.schedule(run, log);
            }
            Action::StopAllChains => {
                // The issuing slot is held locally until all other slots are gone.
                let released = self.stop_others("stop action", &exiting, log);
                if self.exiting || exiting() {
                    self.exiting = true;
                    self.event(log, "INFO", &run, "stopped: exit")
                } else if let Some(r) = released {
                    self.wait_keys(run, r, false)
                } else {
                    self.advance(run, log);
                }
            }
            Action::Wait { duration_ms } => {
                match duration_ms
                    .resolve_in(&run.input, run.current.index())
                    .and_then(|v| v.wait_ms())
                {
                    Ok(ms) => {
                        if self.debug() && self.http.is_none() {
                            self.event(
                                log,
                                "DEBUG",
                                &run,
                                format_args!("resolved {duration_ms:?}={ms}; wait started"),
                            )
                        }
                        let until = now + Duration::from_millis(ms.into());
                        let reg = Rc::new(key);
                        run.phase = Phase::Waiting(until, reg.clone());
                        self.deadlines.insert((until, key.serial), reg);
                        self.runs.insert(key.chain, run);
                    }
                    Err(e) => self.event(log, "ERROR", &run, e),
                }
            }
            Action::Osc {
                address,
                arguments,
                destination_override,
            } => {
                run.observation
                    .set(self.admission.history().operation(false));
                if arguments.len() > osc::MAX_DATAGRAM {
                    self.observe(&run, ("protected", "unsent", None), &[]);
                    self.event(log, "ERROR", &run, "message too large");
                    return;
                }
                let mut values = Vec::with_capacity(arguments.len());
                for source in arguments {
                    match source.resolve_in(&run.input, run.current.index()) {
                        Ok(v) => values.push(v),
                        Err(e) => {
                            self.observe(&run, ("protected", "unsent", None), &[]);
                            self.event(log, "ERROR", &run, e);
                            return;
                        }
                    }
                }
                let target = destination_override
                    .as_ref()
                    .unwrap_or(&self.config.config().osc.default_destination);
                if self.debug() && self.http.is_none() {
                    self.event(
                        log,
                        "DEBUG",
                        &run,
                        format_args!(
                            "resolved {arguments:?} -> {values:?}; send {}:{} {address}",
                            target.ip, target.port
                        ),
                    )
                }
                match osc::encode_values(address, values.iter().map(|v| v.as_ref())) {
                    Ok(bytes) => self.send(run, send, bytes, target.clone(), None, log),
                    Err(e) => {
                        self.observe(&run, ("protected", "unsent", None), &[]);
                        self.event(log, "ERROR", &run, e)
                    }
                }
            }
        }
    }
}
