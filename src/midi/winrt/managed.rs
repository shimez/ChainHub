//! D2/D3/D5: one serialization point for admission, deadlines and publication.
//! No WinRT object, thread join or driver call lives inside State.
use super::*;
use crate::midi::CAP;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
mod identity;
mod owner;
mod queue;
mod supervisor;
#[cfg(test)]
mod tests;
pub(crate) mod v6;
mod watch;
use Direction::*;
use identity::*;
use queue::*;
use watch::*;
const SECOND: Duration = Duration::from_secs(1);
const LIMIT: Duration = Duration::from_secs(2);
type Serial = u64;
#[cfg(test)]
pub(super) fn dedicated_a(path: &str, pair: Uuid) -> bool {
    matches!(identity::metadata(path,crate::midi::property::property),Ok((_,Some(Proof::Loop{pair:p,a:true}))) if p==pair)
}

#[derive(Default)]
pub(super) struct Gate {
    state: Mutex<(Option<u64>, usize)>,
    drained: Condvar,
}
pub(super) struct Entry<'a> {
    gate: &'a Gate,
    pub(super) generation: Option<u64>,
}
impl Gate {
    pub(super) fn enter(&self) -> Entry<'_> {
        let mut state = self.state.lock().unwrap();
        state.1 += 1;
        Entry {
            gate: self,
            generation: state.0,
        }
    }
    fn publish(&self, g: Option<u64>) {
        self.state.lock().unwrap().0 = g;
        self.drained.notify_all();
    }
    fn drain(&self) {
        drop(
            self.drained
                .wait_while(self.state.lock().unwrap(), |s| s.1 != 0)
                .unwrap(),
        );
    }
}
impl Drop for Entry<'_> {
    fn drop(&mut self) {
        let mut s = self.gate.state.lock().unwrap();
        s.1 -= 1;
        self.gate.drained.notify_all()
    }
}

#[derive(Clone)]
struct Registration {
    id: Uuid,
    key: Key,
    // A session selection can only be spent once, in its original snapshot.
    selection: Option<u64>,
}
#[derive(Default)]
struct Retry {
    count: u32,
    until: Option<Duration>,
    blocked: bool,
    fault: Option<Fault>,
}
impl Retry {
    fn failed(&mut self, now: Duration, f: Fault) {
        self.fault = Some(f);
        if !self.blocked && matches!(f.reason, Reason::Busy | Reason::Disconnected) {
            self.until = Some(now + SECOND * (1u32 << self.count).min(30));
            self.count = (self.count + 1).min(5);
        } else {
            self.blocked = true
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Opening,
    Ready,
    Stop,
    Close,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    serial: Serial,
    connection: u64,
    config: u64,
}
struct Lease {
    reg: Registration,
    stamp: Stamp,
    phase: Phase,
    since: Duration,
    invalid: bool,
    quarantine: Option<Stage>,
    gate: Arc<Gate>,
    fifo: VecDeque<Job>,
    sequence: u64,
    preparing: Option<Preparation>,
    running: Option<Running>,
    lost: Arc<AtomicUsize>,
    input_slots: Option<Arc<InputSlots>>,
}
impl Lease {
    fn attach_input(&mut self, sink: &mut Sink) {
        sink.gate = Some(self.gate.clone());
        self.lost = sink.lost.clone();
        self.input_slots = Some(sink.capacity.clone());
    }
    fn invalidate(&mut self) {
        self.invalid = true;
        self.gate.publish(None);
        self.flush();
    }
    fn transition(&mut self, phase: Phase, now: Duration) {
        self.phase = phase;
        self.since = now;
    }
    fn isolate(&mut self, stage: Stage) {
        self.quarantine.get_or_insert(stage);
        self.invalidate();
    }
}
#[derive(Default)]
struct State {
    switching: bool,
    release_until: Option<Duration>,
    #[cfg(test)]
    observation: Option<std::sync::mpsc::Sender<Short>>,
    #[cfg(test)]
    fake: Option<Arc<v6::Gates>>,
    live: bool,
    router: Option<crate::midi::Router>,
    settings: chainhub::config::midi::Settings,
    stats: HashMap<Uuid, Stats>,
    last_error: Option<String>,
    last_detail: Option<serde_json::Value>,
    wake: Arc<tokio::sync::Notify>,
    completed: Arc<tokio::sync::Notify>,
    diagnostics: Option<tokio::sync::mpsc::Sender<String>>,
    last_report: Option<(Duration, usize)>,
    supervised: bool,
    cycles: HashMap<Uuid, String>,
    config: u64,
    next: Serial,
    connection: u64,
    regs: Vec<Registration>,
    retry: HashMap<Uuid, Retry>,
    leases: HashMap<Serial, Lease>,
    inventory: Inventory,
    #[cfg(test)]
    starts: VecDeque<(Stamp, Vec<Uuid>)>,
    drops: Drops,
    exit: Option<Duration>,
}
#[derive(Default, Clone, serde::Serialize)]
struct Stats {
    sysex: usize,
    undefined: usize,
    invalid: usize,
    driver_errors: usize,
    stale_input: usize,
    ok: usize,
    failed: usize,
    unsupported: usize,
    peak: usize,
    matched: usize,
    suppressed: usize,
    sent: usize,
    offline: usize,
    full: usize,
    stale: usize,
    unknown: usize,
    cycle: usize,
}

impl State {
    fn lease_conflicts(&self, l: &Lease, key: &Key) -> bool {
        let other = &l.reg.key;
        if other.overlaps(key) {
            return true;
        }
        if other.direction != key.direction {
            return false;
        }
        match (&key.proof, &other.proof) {
            // A manual lease has no persistent UMP proof. Its old endpoint
            // may be an alias even when it has disappeared from the lane.
            (Proof::UsbGroup(_), Proof::Manual) | (Proof::Manual, Proof::UsbGroup(_)) => true,
            (Proof::UsbGroup(a), Proof::UsbGroup(b)) if a.ump.eq_ignore_ascii_case(&b.ump) => {
                l.invalid
                    || l.quarantine.is_some()
                    || matches!(l.phase, Phase::Stop | Phase::Close)
                    || l.stamp.config != self.config
                    || self.inventory.check(other) != Some(Match::Available)
            }
            _ => false,
        }
    }
    fn can_apply(&self, regs: &[Registration]) -> bool {
        !(self.exit.is_some()
            || [Input, Output]
                .iter()
                .any(|d| regs.iter().filter(|r| r.key.direction == *d).count() > 16)
            || regs.iter().enumerate().any(|(i, r)| {
                r.id.is_nil()
                    || regs[..i]
                        .iter()
                        .any(|p| p.id == r.id || p.key.overlaps(&r.key))
            }))
    }
    #[cfg(test)]
    fn apply(&mut self, regs: Vec<Registration>) -> bool {
        if !self.can_apply(&regs) {
            return false;
        }
        self.install(regs);
        true
    }
    fn install(&mut self, regs: Vec<Registration>) {
        self.switching = false;
        self.release_until = None;
        self.config += 1;
        #[cfg(test)]
        self.starts.clear();
        self.retry.retain(|id, _| {
            regs.iter().any(|r| {
                r.id == *id
                    && self.regs.iter().any(|old| {
                        old.id == *id && old.key == r.key && old.selection == r.selection
                    })
            })
        });
        for l in self.leases.values_mut() {
            if !l.invalid
                && l.phase == Phase::Ready
                && regs.iter().any(|r| r.id == l.reg.id && r.key == l.reg.key)
            {
                l.flush();
                l.stamp.config = self.config;
                let paused = matches!(l.reg.key.proof, Proof::UsbGroup(_))
                    && self.inventory.lane(l.reg.key.direction).uncertain;
                l.gate.publish(Some(if paused { 0 } else { self.config }));
            } else {
                l.invalidate()
            }
        }
        self.regs = regs;
        self.inventory.refresh();
    }
    fn reserve(&mut self, id: Uuid, now: Duration) -> Option<Serial> {
        let reg = self.regs.iter().find(|r| r.id == id)?;
        let key = &reg.key;
        if self.exit.is_some()
            || self
                .retry
                .get(&id)
                .is_some_and(|r| r.blocked || r.until.is_some_and(|t| now < t))
            || self.inventory.check(key) != Some(Match::Available)
            || self
                .leases
                .values()
                .any(|l| l.reg.id == id || self.lease_conflicts(l, key))
            || self
                .leases
                .values()
                .filter(|l| l.reg.key.direction == key.direction)
                .count()
                >= 16
        {
            return None;
        }
        let retry = self.retry.entry(id).or_default();
        if key.proof == Proof::Manual {
            if reg.selection != Some(self.inventory.lane(key.direction).selection) {
                return None;
            }
            retry.blocked = true;
        }
        retry.until = None;
        self.next += 1;
        let serial = self.next;
        self.leases.insert(
            serial,
            Lease {
                reg: reg.clone(),
                stamp: Stamp {
                    serial,
                    connection: 0,
                    config: self.config,
                },
                phase: Phase::Opening,
                since: now,
                invalid: false,
                quarantine: None,
                gate: Arc::default(),
                fifo: VecDeque::new(),
                sequence: 0,
                preparing: None,
                running: None,
                lost: Arc::default(),
                input_slots: None,
            },
        );
        Some(serial)
    }
    fn valid_open(&self, s: Serial) -> bool {
        self.leases.get(&s).is_some_and(|l| {
            !l.invalid
                && l.phase == Phase::Opening
                && (l.reg.key.proof != Proof::Manual
                    || l.reg.selection == Some(self.inventory.lane(l.reg.key.direction).selection))
                && l.stamp.config == self.config
                && self.inventory.check(&l.reg.key) == Some(Match::Available)
        })
    }
    fn ready(&mut self, s: Serial, now: Duration) -> bool {
        self.tick(now);
        if !self.valid_open(s) {
            return false;
        }
        let l = self.leases.get_mut(&s).unwrap();
        self.connection += 1;
        l.stamp.connection = self.connection;
        l.transition(Phase::Ready, now);
        l.gate.publish(Some(self.config));
        if l.reg.key.proof != Proof::Manual {
            self.retry.remove(&l.reg.id);
        }
        true
    }
    fn current(&self, stamp: Stamp) -> bool {
        self.leases.get(&stamp.serial).is_some_and(|l| {
            !l.invalid
                && l.stamp == stamp
                && l.phase == Phase::Ready
                && (!matches!(l.reg.key.proof, Proof::UsbGroup(_))
                    || !self.inventory.lane(l.reg.key.direction).uncertain)
        })
    }
    fn invalidate(&mut self, s: Serial) {
        if let Some(l) = self.leases.get_mut(&s) {
            if !l.invalid {
                l.transfer_loss(&mut self.drops, &mut self.stats);
            }
            l.invalidate()
        }
        #[cfg(test)]
        self.starts.retain(|(stamp, _)| stamp.serial != s);
        // Revocation of old input is intentional, not a transport loss.
        let mut revoked = 0;
        for l in self.leases.values_mut() {
            let n = l.fifo.len();
            l.fifo.retain(|j| j.source() != Some(s));
            revoked += n - l.fifo.len();
        }
        if revoked > 0
            && let Some(input) = self.leases.get(&s)
        {
            self.stats.entry(input.reg.id).or_default().stale += revoked;
        }
    }
    fn tick(&mut self, now: Duration) {
        let mut expired = Vec::new();
        for l in self.leases.values_mut() {
            l.expire(now, self.release_until, &mut self.drops, &mut self.stats);
            let stage = match l.phase {
                Phase::Opening => Stage::Open,
                Phase::Stop => Stage::Revoke,
                Phase::Close => Stage::Close,
                Phase::Ready => continue,
            };
            if now >= l.since + LIMIT && l.quarantine.is_none() {
                l.isolate(stage);
                expired.push(l.stamp.serial)
            }
        }
        for s in expired {
            self.invalidate(s)
        }
        if let Some(tx) = &self.diagnostics
            && self.last_report.is_none_or(|(t, _)| now >= t + 60 * SECOND)
        {
            let d = &self.drops;
            let input = d.input
                + self
                    .leases
                    .values()
                    .map(|l| l.lost.load(Ordering::Relaxed))
                    .sum::<usize>();
            let total = input + d.forward + d.forward_unknown + d.action;
            if total > 0
                && self.last_report.is_none_or(|(_, old)| old != total)
                && tx
                    .try_send(format!(
                        "input lost={input} forward lost={} unknown={} action rejected={}",
                        d.forward, d.forward_unknown, d.action
                    ))
                    .is_ok()
            {
                self.last_report = Some((now, total));
            }
        }
    }
    // Called only after the thread has exited (or spawn failed).
    fn retired(&mut self, s: Serial, outcome: Exit, now: Duration) {
        self.tick(now);
        self.invalidate(s);
        let Some(l) = self.leases.get_mut(&s) else {
            return;
        };
        if let Exit::Unconfirmed(stage) = outcome {
            l.isolate(stage);
            return;
        }
        let l = self.leases.remove(&s).unwrap();
        self.drops.input += l.lost.load(Ordering::Relaxed);
        if l.stamp.config == self.config && self.exit.is_none() {
            if let Exit::Failed(f) = outcome {
                if let Some(tx) = &self.diagnostics {
                    let _ = tx.try_send(format!(
                        "{:?} {} {:?} {:?} code={:?}",
                        l.reg.key.direction, l.reg.id, f.stage, f.reason, f.code
                    ));
                }
                self.retry.entry(l.reg.id).or_default().failed(now, f)
            }
            if l.quarantine.is_some() {
                self.retry.entry(l.reg.id).or_default().blocked = true
            }
        }
    }
    fn shutdown(&mut self, now: Duration) -> Duration {
        #[cfg(test)]
        self.starts.clear();
        for l in self.leases.values_mut() {
            l.invalidate()
        }
        *self.exit.get_or_insert(now + LIMIT)
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Exit {
    Released,
    Failed(Fault),
    Unconfirmed(Stage),
}

#[cfg(test)]
thread_local! {
    static J1_CLOCK: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}
struct Shared {
    admission: crate::inputs::Admission,
    start: Instant,
    state: Mutex<State>,
    wake: Condvar,
}
impl Shared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            admission: Default::default(),
            start: Instant::now(),
            state: Mutex::default(),
            wake: Condvar::new(),
        })
    }
    fn edit<T>(&self, f: impl FnOnce(&mut State, Duration) -> T) -> T {
        let mut state = self.state.lock().unwrap();
        let now = self.start.elapsed();
        #[cfg(test)]
        let now = J1_CLOCK.get().unwrap_or(now);
        state.tick(now);
        let value = f(&mut state, now);
        self.wake.notify_all();
        value
    }
}
