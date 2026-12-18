use super::*;
use std::sync::OnceLock;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Outcome {
    Sent,
    Failed,
    Unsent,
    Unknown,
    Stopped,
}
#[derive(Clone)]
pub(super) struct Ticket {
    pub origin: u64,
    output: Stamp,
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
        let _ = self.result.set(out);
    }
}
pub(super) enum Cause {
    Action(Ticket),
    Forward(Stamp),
}
pub(super) struct Job {
    request: u64,
    pub msg: Short,
    cause: Cause,
}
#[derive(Clone, Copy)]
pub(super) struct Preparation {
    pub output: Stamp,
    pub msg: Short,
    request: u64,
    started: Duration,
}
impl Job {
    pub fn source(&self) -> Option<Serial> {
        match self.cause {
            Cause::Forward(s) => Some(s.serial),
            _ => None,
        }
    }
    fn settle(&self, out: Outcome) {
        if let Cause::Action(t) = &self.cause {
            t.settle(out)
        }
    }
    fn stopped(&self, origin: Option<u64>) -> bool {
        matches!(&self.cause,Cause::Action(t) if origin.is_none_or(|o|o==t.origin))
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
    pub fn expire(&mut self, now: Duration, drops: &mut Drops) {
        self.fifo.retain(|j| {
            if matches!(&j.cause,Cause::Action(t) if now>=t.deadline) {
                j.settle(Outcome::Unsent);
                false
            } else {
                true
            }
        });
        if let Some(r) = &self.running
            && matches!(&r.job.cause,Cause::Action(t) if now>=t.deadline)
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
            drops.forward += self.fifo.iter().filter(|j| j.source().is_some()).count();
            if self
                .running
                .as_ref()
                .is_some_and(|r| r.job.source().is_some())
            {
                drops.forward_unknown += 1;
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
        self.tick(now);
        let t = Ticket {
            origin,
            output: out,
            deadline: now + SECOND,
            result: Arc::default(),
        };
        if self.enqueue(
            out,
            Job {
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
        l.fifo.push_back(j);
        true
    }
    // The caller supplies the complete deduplicated Trigger match set and
    // optional preselected Full/Filtered destination. Admission is per event.
    pub fn route(&mut self, input: Stamp, msg: Short, matches: Vec<Uuid>, forward: Option<Stamp>) {
        if !self.current(input) || self.leases[&input.serial].reg.key.direction != Input {
            return;
        }
        if let Some(out) = forward
            && !self.enqueue(
                out,
                Job {
                    request: 0,
                    msg,
                    cause: Cause::Forward(input),
                },
            )
        {
            self.drops.forward += 1
        }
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
        let l = self.leases.get_mut(&s)?;
        if l.invalid || l.phase != Phase::Ready || l.running.is_some() || l.preparing.is_some() {
            return None;
        }
        let job = l.fifo.front()?;
        let p = Preparation {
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
        if !ok || !l.fifo.front().is_some_and(|j| j.request == p.request) {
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
            || msg.packed() != j.msg.packed()
            || matches!(j.cause,Cause::Forward(src) if !self.current(src))
        {
            return false;
        }
        let l = self.leases.get_mut(&out.serial).unwrap();
        l.running = Some(Running {
            job: l.fifo.pop_front().unwrap(),
            output: out,
            started: now,
        });
        true
    }
    pub fn returned(&mut self, out: Stamp, result: Result<()>, now: Duration) {
        self.tick(now);
        let current = self.current(out);
        let Some(l) = self.leases.get_mut(&out.serial) else {
            return;
        };
        if l.running.as_ref().is_none_or(|r| r.output != out) {
            return;
        }
        if let Some(r) = l.running.take()
            && current
        {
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
