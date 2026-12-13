use crate::logging::Log;
use chainhub::{
    config::{Action, Chain, ChainId, Endpoint, LogMode, Retrigger, ValidatedConfig},
    osc,
    value::Value,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fmt, io,
    rc::Rc,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// One ticket per root execution, never shared between configuration generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket {
    chain: ChainId,
    serial: u64,
}
// Each new suspension gets a fresh identity, even on a second visit to
// the same callee and action. Retries keep the original registration.
type Registration = Rc<Ticket>;
enum Phase {
    Ready,
    Waiting(Instant, Registration),
    Sending(Vec<u8>, Endpoint, Registration),
}
struct Frame<'a> {
    chain: &'a Chain,
    pc: usize,
}
struct Run<'a> {
    current: Frame<'a>,
    callers: Vec<Frame<'a>>,
    key: Ticket,
    input: Rc<[Value]>,
    phase: Phase,
}
pub struct Engine<'a> {
    config: &'a ValidatedConfig,
    session: Uuid,
    next: u64,
    runs: HashMap<ChainId, Run<'a>>,
    ready: VecDeque<Ticket>,
    deadlines: BTreeMap<(Instant, u64), Registration>,
    writes: VecDeque<Registration>,
    exiting: bool,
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
            config,
            session,
            next,
            runs: HashMap::new(),
            ready: VecDeque::new(),
            deadlines: BTreeMap::new(),
            writes: VecDeque::new(),
            exiting: false,
        }
    }
    fn event(&self, log: &mut Log, level: &str, run: &Run<'_>, msg: impl fmt::Display) {
        let frame = &run.current;
        let caller = if level == "ERROR" || level == "DEBUG" {
            run.callers.last().map(|f| (f.chain.id(), f.pc + 1))
        } else {
            None
        };
        log.record(
            level,
            "engine",
            format_args!(
                "exec={}:{} root={:?} chain={:?} action={}{} {msg}",
                self.session,
                run.key.serial,
                run.key.chain,
                frame.chain.id(),
                frame.pc + 1,
                fmt::from_fn(|f| match caller {
                    Some((id, pos)) => write!(f, " caller={id:?}:{pos}"),
                    None => Ok(()),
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
        self.deadlines.first_key_value().map(|((when, _), _)| *when)
    }
    pub fn request(&mut self, id: ChainId, input: Rc<[Value]>, log: &mut Log) {
        if self.exiting {
            return;
        }
        let chain = self.config.chain(id).expect("validated trigger reference");
        if let Some(old) = self.runs.get(&id) {
            if chain.retrigger == Retrigger::Ignore {
                if self.debug() {
                    self.event(log, "DEBUG", old, "ignore")
                }
                return;
            }
            let old = self.runs.remove(&id).unwrap();
            match old.phase {
                Phase::Ready => self.ready.retain(|k| *k != old.key),
                Phase::Waiting(d, _) => {
                    self.deadlines.remove(&(d, old.key.serial));
                }
                Phase::Sending(..) => self.writes.retain(|k| **k != old.key),
            }
            self.event(log, "INFO", &old, "stopped: restart");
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
            current: Frame { chain, pc: 0 },
            callers: Vec::new(),
            key,
            input,
            phase: Phase::Ready,
        };
        self.event(log, "INFO", &run, "started");
        self.schedule(run, log);
    }
    fn schedule(&mut self, mut run: Run<'a>, log: &mut Log) {
        if run.callers.is_empty() && run.current.pc == run.current.chain.actions.len() {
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
    pub fn stop(&mut self, reason: &str, exiting: impl Fn() -> bool, log: &mut Log) {
        self.ready.clear();
        self.writes.clear();
        self.deadlines.clear();
        for (_, run) in std::mem::take(&mut self.runs) {
            self.exiting |= exiting();
            self.event(log, "INFO", &run, format_args!("stopped: {reason}"))
        }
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
        // Returning is itself a FIFO step, including for empty callees.
        let Some(action) = run.current.chain.actions.get(run.current.pc) else {
            if self.debug() {
                self.event(log, "DEBUG", &run, "return");
            }
            run.current = run.callers.pop().expect("only callees queue a return");
            self.advance(run, log);
            return;
        };
        if self.debug() {
            self.event(log, "DEBUG", &run, "action started")
        }
        match action {
            Action::CallChain { chain_id } => {
                let chain = self
                    .config
                    .chain(*chain_id)
                    .expect("validated call reference");
                run.callers.push(run.current);
                run.current = Frame { chain, pc: 0 };
                if self.debug() {
                    self.event(log, "DEBUG", &run, "call");
                }
                self.schedule(run, log);
            }
            Action::StopAllChains => {
                // The issuing slot is held locally until all other slots are gone.
                self.stop("stop action", &exiting, log);
                if self.exiting || exiting() {
                    self.exiting = true;
                    self.event(log, "INFO", &run, "stopped: exit")
                } else {
                    self.advance(run, log);
                }
            }
            Action::Wait { duration_ms } => {
                match duration_ms.resolve(&run.input).and_then(Value::wait_ms) {
                    Ok(ms) => {
                        if self.debug() {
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
                if arguments.len() > osc::MAX_DATAGRAM {
                    self.event(log, "ERROR", &run, "message too large");
                    return;
                }
                let mut values = Vec::with_capacity(arguments.len());
                for source in arguments {
                    match source.resolve(&run.input) {
                        Ok(v) => values.push(v),
                        Err(e) => {
                            self.event(log, "ERROR", &run, e);
                            return;
                        }
                    }
                }
                let target = destination_override
                    .as_ref()
                    .unwrap_or(&self.config.config().osc.default_destination);
                if self.debug() {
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
                match osc::encode_values(address, values.iter().copied()) {
                    Ok(bytes) => self.send(run, send, bytes, target.clone(), None, log),
                    Err(e) => self.event(log, "ERROR", &run, e),
                }
            }
        }
    }
}
