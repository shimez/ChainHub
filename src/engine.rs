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

/// Tickets never cross an Engine (one immutable configuration). pc and serial
/// distinguish retries of this action from actions of a replacement execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket {
    chain: ChainId,
    serial: u64,
    pc: usize,
}
enum Phase {
    Ready,
    Waiting(Instant),
    Sending(Vec<u8>, Endpoint),
}
struct Run<'a> {
    chain: &'a Chain,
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
    deadlines: BTreeMap<(Instant, u64), Ticket>,
    writes: VecDeque<Ticket>,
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
    fn event(&self, log: &mut Log, level: &str, key: Ticket, msg: impl fmt::Display) {
        log.record(
            level,
            "engine",
            format_args!(
                "exec={}:{} chain={:?} action={} {msg}",
                self.session,
                key.serial,
                key.chain,
                key.pc + 1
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
                    self.event(log, "DEBUG", old.key, "ignore")
                }
                return;
            }
            let old = self.runs.remove(&id).unwrap();
            match old.phase {
                Phase::Ready => self.ready.retain(|k| *k != old.key),
                Phase::Waiting(d) => {
                    self.deadlines.remove(&(d, old.key.serial));
                }
                Phase::Sending(..) => self.writes.retain(|k| *k != old.key),
            }
            self.event(log, "INFO", old.key, "stopped: restart");
        }
        self.next = self
            .next
            .checked_add(1)
            .expect("execution counter exhausted");
        let key = Ticket {
            chain: id,
            serial: self.next,
            pc: 0,
        };
        self.event(log, "INFO", key, "started");
        self.schedule(
            Run {
                chain,
                key,
                input,
                phase: Phase::Ready,
            },
            log,
        );
    }
    fn schedule(&mut self, mut run: Run<'a>, log: &mut Log) {
        if run.key.pc == run.chain.actions.len() {
            self.event(log, "INFO", run.key, "completed");
            return;
        }
        run.phase = Phase::Ready;
        self.ready.push_back(run.key);
        self.runs.insert(run.key.chain, run);
    }
    fn advance(&mut self, mut run: Run<'a>, log: &mut Log) {
        if self.debug() {
            self.event(log, "DEBUG", run.key, "action completed")
        }
        run.key.pc += 1;
        self.schedule(run, log);
    }
    pub fn stop(&mut self, reason: &str, exiting: impl Fn() -> bool, log: &mut Log) {
        self.ready.clear();
        self.writes.clear();
        self.deadlines.clear();
        for (_, run) in std::mem::take(&mut self.runs) {
            self.exiting |= exiting();
            self.event(log, "INFO", run.key, format_args!("stopped: {reason}"))
        }
    }
    pub fn terminate(&mut self, reason: &str, log: &mut Log) {
        self.exiting = true;
        self.stop(reason, || true, log)
    }
    pub fn expire(&mut self, now: Instant, log: &mut Log) {
        let Some((&(deadline, serial), &key)) = self.deadlines.first_key_value() else {
            return;
        };
        if now < deadline {
            return;
        }
        self.deadlines.remove(&(deadline, serial));
        if self
            .runs
            .get(&key.chain)
            .is_some_and(|r| r.key == key && matches!(r.phase,Phase::Waiting(d) if d==deadline))
        {
            let run = self.runs.remove(&key.chain).unwrap();
            if self.debug() {
                self.event(log, "DEBUG", key, "wait ended")
            }
            self.advance(run, log)
        }
    }
    fn send(&mut self, run: Run<'a>, result: io::Result<()>, log: &mut Log) {
        match result {
            Ok(()) => self.advance(run, log),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                self.writes.push_back(run.key);
                self.runs.insert(run.key.chain, run);
            }
            Err(e) => self.event(log, "ERROR", run.key, format_args!("send failed: {e}")),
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
            && run.key == key
            && let Phase::Sending(bytes, target) = &run.phase
        {
            let result = send(bytes, target);
            let run = self.runs.remove(&key.chain).unwrap();
            self.send(run, result, log);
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
        let action = &run.chain.actions[key.pc];
        if self.debug() {
            self.event(log, "DEBUG", key, "action started")
        }
        match action {
            Action::StopAllChains => {
                // The issuing slot is held locally until all other slots are gone.
                self.stop("stop action", &exiting, log);
                if self.exiting || exiting() {
                    self.exiting = true;
                    self.event(log, "INFO", key, "stopped: exit")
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
                                key,
                                format_args!("resolved {duration_ms:?}={ms}; wait started"),
                            )
                        }
                        let until = now + Duration::from_millis(ms.into());
                        run.phase = Phase::Waiting(until);
                        self.deadlines.insert((until, key.serial), key);
                        self.runs.insert(key.chain, run);
                    }
                    Err(e) => self.event(log, "ERROR", key, e),
                }
            }
            Action::Osc {
                address,
                arguments,
                destination_override,
            } => {
                if arguments.len() > osc::MAX_DATAGRAM {
                    self.event(log, "ERROR", key, "message too large");
                    return;
                }
                let mut values = Vec::with_capacity(arguments.len());
                for source in arguments {
                    match source.resolve(&run.input) {
                        Ok(v) => values.push(v),
                        Err(e) => {
                            self.event(log, "ERROR", key, e);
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
                        key,
                        format_args!(
                            "resolved {arguments:?} -> {values:?}; send {}:{} {address}",
                            target.ip, target.port
                        ),
                    )
                }
                match osc::encode_values(address, values.iter().copied()) {
                    Ok(bytes) => {
                        let result = send(&bytes, target);
                        run.phase = Phase::Sending(bytes, target.clone());
                        self.send(run, result, log);
                    }
                    Err(e) => self.event(log, "ERROR", key, e),
                }
            }
        }
    }
}
