use super::*;
use crate::inputs::history::{Arrival, Detail, Output as Observation};
use std::sync::OnceLock;

pub(super) struct ForwardTrace {
    admission: crate::inputs::Admission,
    terminal: std::cell::Cell<Option<Observation>>,
}
impl ForwardTrace {
    pub fn new(
        admission: &crate::inputs::Admission,
        input: Arrival,
        generation: u64,
        source: Uuid,
        port: Uuid,
        msg: Short,
    ) -> Option<Self> {
        let start = admission.history().operation(false)?;
        let input = start.link(Some(input))?;
        Some(Self {
            admission: admission.clone(),
            terminal: std::cell::Cell::new(Some(Observation {
                start,
                generation,
                run: None,
                input: Some(input),
                detail: Detail::Midi {
                    port: Some(port),
                    source: Some(source),
                    connection: None,
                    word: Some(msg.packed()),
                },
                result: "busy",
                stage: "unsent",
                value: None,
            })),
        })
    }
    pub fn reject(&self, reason: &'static str) {
        self.finish(reason, "unsent")
    }
    fn finish(&self, result: &'static str, stage: &'static str) {
        if let Some(out) = self.terminal.take() {
            self.admission.history().finish(
                Observation {
                    result,
                    stage,
                    ..out
                },
                &[],
                None,
            )
        }
    }
}
impl Drop for ForwardTrace {
    fn drop(&mut self) {
        if let Some(out) = self.terminal.take() {
            self.admission.history().finish(out, &[], None)
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Outcome {
    Sent,
    Failed,
    Unsent,
    Unknown,
    Stopped,
}
#[derive(Default)]
pub(super) struct Progress {
    pub sent_at: OnceLock<std::time::Instant>,
    pub started: OnceLock<()>,
    // Set before completion: None inside the cell means expired before send.
    pub detail: OnceLock<Option<u32>>,
}
#[derive(Clone)]
pub(super) struct Ticket {
    pub release: bool,
    pub progress: Arc<Progress>,
    wake: Arc<tokio::sync::Notify>,
    pub origin: u64,
    pub output: Stamp,
    pub deadline: Duration,
    pub result: Arc<OnceLock<Outcome>>,
}
impl Ticket {
    // The engine supplies its still-active execution token at delivery.
    // A committed result never changes, even if its continuation is stale.
    pub fn continues(&self, state: &State, active: Option<u64>) -> bool {
        active == Some(self.origin)
            && state.current(self.output)
            && self.result.get() == Some(&Outcome::Sent)
    }
    fn settle(&self, out: Outcome) {
        if self.result.set(out).is_ok() {
            self.wake.notify_one();
        }
    }
}
pub(super) enum Cause {
    Action(Ticket),
    Forward(Stamp, Uuid),
}
pub(super) struct Job {
    trace: Option<ForwardTrace>,
    request: u64,
    pub msg: Short,
    cause: Cause,
}
#[derive(Clone, Copy)]
pub(super) struct Preparation {
    release: bool,
    pub output: Stamp,
    pub msg: Short,
    request: u64,
    started: Duration,
}
impl Job {
    pub fn source(&self) -> Option<Serial> {
        match self.cause {
            Cause::Forward(s, _) => Some(s.serial),
            _ => None,
        }
    }
    fn settle(&self, out: Outcome) {
        if let Cause::Action(t) = &self.cause {
            t.settle(out)
        }
        if let Some(trace) = &self.trace {
            match out {
                Outcome::Sent => trace.finish("api_ok", "api_returned"),
                Outcome::Failed => trace.finish("transport", "api_returned"),
                Outcome::Unknown => trace.finish("unknown", "started"),
                _ => trace.reject("cancel_unsent"),
            }
        }
    }
    fn stopped(&self, origin: Option<u64>) -> bool {
        matches!(&self.cause,Cause::Action(t) if !t.release && origin.is_none_or(|o|o==t.origin))
    }
}
pub(super) struct Running {
    job: Job,
    output: Stamp,
    pub started: Duration,
}
#[derive(Default)]
pub(super) struct Drops {
    pub input: usize,
    pub starts: usize,
    pub forward: usize,
    pub forward_unknown: usize,
    pub action: usize,
}
impl Lease {
    pub fn flush(&mut self) {
        for job in self.fifo.drain(..) {
            job.settle(Outcome::Unsent)
        }
        if let Some(run) = &self.running {
            run.job.settle(Outcome::Unknown)
        }
    }
    pub fn transfer_loss(&self, drops: &mut Drops, stats: &mut HashMap<Uuid, Stats>) {
        for j in &self.fifo {
            if let Cause::Forward(_, id) = j.cause {
                drops.forward += 1;
                stats.entry(id).or_default().stale += 1;
            }
        }
        if let Some(r) = &self.running
            && r.output == self.stamp
            && let Cause::Forward(_, id) = r.job.cause
        {
            drops.forward_unknown += 1;
            stats.entry(id).or_default().unknown += 1;
        }
    }
    pub fn expire(
        &mut self,
        now: Duration,
        release_until: Option<Duration>,
        drops: &mut Drops,
        stats: &mut HashMap<Uuid, Stats>,
    ) {
        // An Off can predate the shared window. Its individual deadline
        // remains binding even if it expires before the shared cutoff.
        let expired = |t: &Ticket| {
            now >= t.deadline || (t.release && release_until.is_some_and(|end| now >= end))
        };
        self.fifo.retain(|j| {
            if let Cause::Action(t) = &j.cause
                && expired(t)
            {
                let _ = t.progress.detail.set(None);
                j.settle(Outcome::Unsent);
                false
            } else {
                true
            }
        });
        if let Some(r) = &self.running
            && matches!(&r.job.cause,Cause::Action(t) if expired(t))
        {
            r.job.settle(Outcome::Unknown)
        }
        if self.quarantine.is_none()
            && (self
                .running
                .as_ref()
                .is_some_and(|r| now >= r.started + SECOND)
                || self.preparing.is_some_and(|p| now >= p.started + SECOND))
        {
            // Preparation still belongs to the FIFO. Intentional suppression
            // and generation cancellations never reach this loss counter.
            if !self.invalid {
                self.transfer_loss(drops, stats);
            }
            self.isolate(Stage::Send)
        }
    }
    pub fn deadline(&self) -> Option<Duration> {
        let api = self.running.as_ref().map(|r| r.started + SECOND);
        self.fifo
            .iter()
            .chain(self.running.iter().map(|r| &r.job))
            .filter_map(|j| match &j.cause {
                Cause::Action(t) if t.result.get().is_none() => Some(t.deadline),
                _ => None,
            })
            .chain(api)
            .chain(self.preparing.map(|p| p.started + SECOND))
            .min()
    }
}
impl State {
    pub fn action(&mut self, out: Stamp, origin: u64, msg: Short, now: Duration) -> Option<Ticket> {
        self.enqueue_action(out, origin, msg, now, false)
    }
    pub fn enqueue_action(
        &mut self,
        out: Stamp,
        origin: u64,
        msg: Short,
        now: Duration,
        release: bool,
    ) -> Option<Ticket> {
        self.tick(now);
        let t = Ticket {
            release,
            progress: Arc::default(),
            wake: self.completed.clone(),
            origin,
            output: out,
            deadline: self
                .release_until
                .map_or(now + SECOND, |end| end.min(now + SECOND)),
            result: Arc::default(),
        };
        if self.enqueue(
            out,
            Job {
                trace: None,
                request: 0,
                msg,
                cause: Cause::Action(t.clone()),
            },
        ) {
            Some(t)
        } else {
            self.drops.action += 1;
            None
        }
    }
    fn enqueue(&mut self, out: Stamp, mut j: Job) -> bool {
        if !self.current(out) {
            return false;
        }
        let l = self.leases.get_mut(&out.serial).unwrap();
        if l.reg.key.direction != Output || l.fifo.len() == CAP {
            return false;
        }
        l.sequence += 1;
        j.request = l.sequence;
        if let Some(trace) = &j.trace
            && let Some(mut obs) = trace.terminal.get()
        {
            obs.result = "cancel_unsent";
            if let Detail::Midi { connection, .. } = &mut obs.detail {
                *connection = Some(out.connection)
            }
            trace.terminal.set(Some(obs))
        }
        l.fifo.push_back(j);
        let stat = self.stats.entry(l.reg.id).or_default();
        stat.peak = stat.peak.max(l.fifo.len());
        true
    }
    // The caller supplies the complete deduplicated Trigger match set and
    // optional preselected Full/Filtered destination. Admission is per event.
    pub fn route(&mut self, input: Stamp, msg: Short, matches: Vec<Uuid>, forward: Option<Stamp>) {
        self.route_traced(input, msg, matches, forward, None)
    }
    pub fn route_traced(
        &mut self,
        input: Stamp,
        msg: Short,
        matches: Vec<Uuid>,
        forward: Option<Stamp>,
        trace: Option<ForwardTrace>,
    ) {
        if !self.current(input) || self.leases[&input.serial].reg.key.direction != Input {
            return;
        }
        if let Some(out) = forward
            && !self.enqueue(
                out,
                Job {
                    request: 0,
                    msg,
                    cause: Cause::Forward(input, self.leases[&input.serial].reg.id),
                    trace,
                },
            )
        {
            self.drops.forward += 1
        }
        #[cfg(not(test))]
        debug_assert!(matches.is_empty());
        #[cfg(test)]
        if !matches.is_empty() {
            if self.starts.len() == CAP {
                self.drops.starts += 1
            } else {
                self.starts.push_back((input, matches))
            }
        }
    }
    pub fn stop_origin(&mut self, origin: Option<u64>, now: Duration) {
        self.tick(now);
        for l in self.leases.values_mut() {
            l.fifo.retain(|j| {
                if j.stopped(origin) {
                    j.settle(Outcome::Stopped);
                    false
                } else {
                    true
                }
            });
            if let Some(r) = &l.running
                && r.job.stopped(origin)
            {
                r.job.settle(Outcome::Stopped)
            }
        }
    }
    pub fn prepare_head(&mut self, s: Serial, now: Duration) -> Option<Preparation> {
        self.tick(now);
        // Wait on the existing wake signal during identity verification.
        // Retrying a blocked head immediately would spin the output worker.
        let head = self.leases.get(&s)?;
        if !self.current(head.stamp)
            || matches!(head.fifo.front()?.cause,Cause::Forward(src,_) if !self.current(src))
        {
            return None;
        }
        let l = self.leases.get_mut(&s)?;
        if l.invalid || l.phase != Phase::Ready || l.running.is_some() || l.preparing.is_some() {
            return None;
        }
        let job = l.fifo.front()?;
        let p = Preparation {
            release: matches!(&job.cause,Cause::Action(t) if t.release),
            output: l.stamp,
            msg: job.msg,
            request: job.request,
            started: now,
        };
        l.preparing = Some(p);
        Some(p)
    }
    pub fn prepared(&mut self, p: Preparation, ok: bool, now: Duration) -> bool {
        self.tick(now);
        let Some(l) = self.leases.get_mut(&p.output.serial) else {
            return false;
        };
        if !l
            .preparing
            .is_some_and(|active| active.request == p.request && active.output == p.output)
        {
            return false;
        }
        l.preparing = None;
        if !ok
            || !l.fifo.front().is_some_and(|j| {
                j.request == p.request
                    && matches!(&j.cause,Cause::Action(t) if t.release) == p.release
            })
        {
            return false;
        }
        self.begin(p.output, p.msg, now)
    }
    pub fn begin(&mut self, out: Stamp, msg: Short, now: Duration) -> bool {
        self.tick(now);
        if !self.current(out) {
            return false;
        }
        let l = &self.leases[&out.serial];
        let Some(j) = l.fifo.front() else {
            return false;
        };
        if l.running.is_some()
            || l.preparing.is_some()
            || self.release_until.is_some_and(|end| now >= end)
            || msg.packed() != j.msg.packed()
            || matches!(j.cause,Cause::Forward(src,_) if !self.current(src))
        {
            return false;
        }
        let l = self.leases.get_mut(&out.serial).unwrap();
        if let Cause::Action(t) = &l.fifo.front().unwrap().cause {
            let _ = t.progress.started.set(());
        }
        l.running = Some(Running {
            job: l.fifo.pop_front().unwrap(),
            output: out,
            started: now,
        });
        true
    }
    #[cfg(test)]
    pub fn returned(&mut self, out: Stamp, result: Result<()>, now: Duration) {
        self.returned_at(out, result, now, std::time::Instant::now())
    }
    pub fn returned_at(
        &mut self,
        out: Stamp,
        result: Result<()>,
        now: Duration,
        at: std::time::Instant,
    ) {
        self.tick(now);
        let current = self.current(out);
        let Some(l) = self.leases.get_mut(&out.serial) else {
            return;
        };
        if l.running.as_ref().is_none_or(|r| r.output != out) {
            return;
        }
        if let Some(r) = l.running.take() {
            if !current {
                r.job.settle(Outcome::Unknown);
                if result.is_err_and(|e| e.reason == Reason::Disconnected) {
                    self.invalidate(out.serial)
                }
                return;
            }
            let stat = self.stats.entry(l.reg.id).or_default();
            if result.is_ok() {
                stat.ok += 1
            } else {
                stat.failed += 1
            }
            if let Cause::Forward(_, id) = r.job.cause {
                let flow = self.stats.entry(id).or_default();
                if result.is_ok() {
                    flow.sent += 1
                } else {
                    flow.failed += 1;
                    self.drops.forward += 1
                }
            }
            if let Cause::Action(t) = &r.job.cause
                && let Err(f) = result
            {
                let _ = t.progress.detail.set(Some(f.code.unwrap_or_default()));
            }
            if let Cause::Action(t) = &r.job.cause
                && result.is_ok()
                && t.result.get().is_none()
            {
                let _ = t.progress.sent_at.set(at);
                #[cfg(test)]
                if t.release || matches!(r.job.msg.packed() & 0xf0, 0x80 | 0x90) {
                    println!(
                        "MIDI {out:?} origin={} fifo={} API={at:?} publish_tick={now:?} release={}",
                        t.origin, r.job.request, t.release
                    );
                }
            }
            r.job.settle(if result.is_ok() {
                Outcome::Sent
            } else {
                Outcome::Failed
            });
        }
        if result.is_err_and(|e| e.reason == Reason::Disconnected) {
            self.invalidate(out.serial)
        }
    }
}
