use super::{driver::*, *};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};
type Reply = SyncSender<Result<Outcome>>;
pub(crate) type Receipt = Receiver<Result<Outcome>>;
struct Job {
    picked: Option<Arc<std::sync::atomic::AtomicBool>>,
    id: Stamp,
    op: KeyAction,
    previous: Option<u64>,
    reply: Reply,
}
struct Finish {
    observed: Option<crate::inputs::history::Arrival>,
    owner: Owner,
    success: bool,
    reply: Reply,
}
#[derive(Default)]
struct Queue {
    remaining: usize,
    attempts: u64,
    last_error: Option<&'static str>,
    last_request: Option<(u64, u64)>,
    jobs: VecDeque<Job>,
    finishing: VecDeque<Finish>,
    clear: Vec<(Reply, Option<crate::inputs::history::Arrival>)>,
    epoch: u64,
    next: u64,
    next_hold: u64,
    busy: Option<Instant>,
    held: usize,
    closed: bool,
    paused: bool,
    exit: bool,
    expired: bool,
    active: Option<Owner>,
    owners: Vec<Owner>,
}
struct Inner {
    admission: crate::inputs::Admission,
    generation: u64,
    q: Mutex<Queue>,
    changed: Condvar,
    wake: Arc<tokio::sync::Notify>,
}
impl Inner {
    fn release_result(
        &self,
        start: Option<crate::inputs::history::Arrival>,
        operation: &'static str,
        run: Option<u64>,
        success: bool,
    ) {
        if let Some(start) = start {
            use crate::inputs::history::{Detail, Output};
            self.admission.history().finish(
                Output {
                    detail: Detail::Keyboard(operation),
                    result: if success { "released" } else { "unknown" },
                    stage: if success { "api_returned" } else { "unknown" },
                    value: None,
                    run,
                    generation: self.generation,
                    input: None,
                    start,
                },
                &[],
                None,
            )
        }
    }
    fn begin(&self, q: &mut Queue) {
        q.busy = Some(Instant::now() + Duration::from_millis(500));
        self.wake.notify_one();
    }
    fn post(&self, r: Reply, v: Result<Outcome>) {
        let _ = r.try_send(v);
        self.wake.notify_one()
    }
    fn valid(&self, id: Stamp) -> bool {
        let q = self.q.lock().unwrap();
        q.epoch == id.epoch
            && !q.exit
            && !q.closed
            && !q.finishing.iter().any(|f| f.owner == id.root && !f.success)
    }
}
pub(crate) struct Output {
    inner: Arc<Inner>,
    handle: Option<thread::JoinHandle<bool>>,
}
impl Output {
    pub fn start(
        admission: crate::inputs::Admission,
        generation: u64,
        wake: Arc<tokio::sync::Notify>,
        watch: Arc<Watch>,
    ) -> std::io::Result<Self> {
        Self::spawn(admission, generation, wake, Driver::new(Windows, watch))
    }
    pub(super) fn spawn<D: Device>(
        admission: crate::inputs::Admission,
        generation: u64,
        wake: Arc<tokio::sync::Notify>,
        driver: Driver<D>,
    ) -> std::io::Result<Self> {
        let inner = Arc::new(Inner {
            admission,
            generation,
            q: Mutex::default(),
            changed: Condvar::new(),
            wake,
        });
        let shared = inner.clone();
        let handle = thread::Builder::new()
            .name("ChainHub keyboard output".into())
            .spawn(move || {
                let mut pump = Pump::new(driver);
                let result = loop {
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        pump.run(&shared)
                    })) {
                        Ok(ok) => break ok,
                        Err(_) => {
                            // Keep the physical ledger on this worker. Only an explicit
                            // clear and resynchronization can reopen admission.
                            shared.q.clear_poison();
                            pump.fail(&shared);
                            pump.ledger.0.clear();
                            let recovered =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    pump.driver.trim(&[])
                                }))
                                .is_ok_and(|v| v.is_ok());
                            let mut q = shared.q.lock().unwrap();
                            q.last_error = Some("worker_panic");
                            q.remaining = pump.driver.remaining();
                            q.attempts = pump.driver.up_attempts;
                            q.active = None;
                            q.busy = None;
                            q.owners.clear();
                            if recovered {
                                q.held = 0
                            }
                            if q.exit {
                                break recovered;
                            }
                            shared.wake.notify_one();
                        }
                    }
                };
                let mut q = shared.q.lock().unwrap();
                q.closed = true;
                q.jobs.clear();
                q.finishing.clear();
                q.clear.clear();
                shared.wake.notify_one();
                result
            })?;
        Ok(Self {
            inner,
            handle: Some(handle),
        })
    }
    #[cfg(test)]
    pub fn submit(
        &self,
        root: Owner,
        op: KeyAction,
        previous: Option<u64>,
    ) -> Result<(u64, Receipt)> {
        self.submit_observed(root, op, previous, None)
    }
    pub fn submit_observed(
        &self,
        root: Owner,
        op: KeyAction,
        previous: Option<u64>,
        picked: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<(u64, Receipt)> {
        if root.generation != self.inner.generation {
            return Err(Error::Stale);
        }
        if !op.valid() {
            return Err(Error::Invalid);
        }
        if op == KeyAction::ReleaseAll {
            return self.clear(false).map(|r| (0, r));
        }
        let mut q = self.inner.q.lock().unwrap();
        if q.closed || q.exit || q.paused {
            return Err(Error::Closed);
        }
        if q.jobs.len() >= 32 {
            return Err(Error::QueueFull);
        }
        q.next = q.next.checked_add(1).ok_or(Error::Closed)?;
        let hold = if matches!(op, KeyAction::Down(..) | KeyAction::Tap(..)) {
            q.next_hold = q.next_hold.checked_add(1).ok_or(Error::Closed)?;
            q.next_hold
        } else {
            0
        };
        let id = Stamp {
            root,
            epoch: q.epoch,
            request: q.next,
            hold,
        };
        let (reply, rx) = mpsc::sync_channel(1);
        q.jobs.push_back(Job {
            picked,
            id,
            op,
            previous,
            reply,
        });
        self.inner.changed.notify_one();
        Ok((id.hold, rx))
    }
    pub fn finish(&self, owner: Owner, success: bool) -> Option<Receipt> {
        let mut q = self.inner.q.lock().unwrap();
        if q.active != Some(owner)
            && !q.owners.contains(&owner)
            && !q.jobs.iter().any(|j| j.id.root == owner)
        {
            return None;
        }
        if q.finishing.iter().any(|f| f.owner == owner) {
            return None;
        }
        let (reply, rx) = mpsc::sync_channel(1);
        q.finishing.push_back(Finish {
            observed: self.inner.admission.history().operation(true),
            owner,
            success,
            reply,
        });
        self.inner.changed.notify_one();
        Some(rx)
    }
    pub fn clear(&self, pause: bool) -> Result<Receipt> {
        self.enqueue_clear(pause, false)
    }
    pub fn emergency(&self) -> Result<Receipt> {
        self.enqueue_clear(false, true)
    }
    fn enqueue_clear(&self, pause: bool, emergency: bool) -> Result<Receipt> {
        let mut q = self.inner.q.lock().unwrap();
        if q.exit {
            return Err(Error::Closed);
        }
        if pause {
            q.paused = true
        }
        if q.clear.len() >= 32 + usize::from(pause || emergency) + usize::from(pause) {
            return Err(Error::QueueFull);
        }
        q.epoch = q.epoch.checked_add(1).ok_or(Error::Closed)?;
        let (reply, rx) = mpsc::sync_channel(1);
        let observed = if pause || emergency {
            self.inner.admission.history().operation(true)
        } else {
            None
        };
        q.clear.push((reply, observed));
        self.inner.changed.notify_one();
        Ok(rx)
    }
    pub fn pause_idle(&self) -> bool {
        let mut q = self.inner.q.lock().unwrap();
        if q.busy.is_some()
            || q.held != 0
            || !q.jobs.is_empty()
            || !q.clear.is_empty()
            || q.closed
            || q.paused
            || q.exit
        {
            return false;
        }
        q.paused = true;
        true
    }
    pub fn freeze(&self) {
        let mut q = self.inner.q.lock().unwrap();
        q.paused = true;
        q.epoch = q.epoch.checked_add(1).expect("output epoch exhausted");
    }
    pub fn resume(&self) {
        let mut q = self.inner.q.lock().unwrap();
        if !q.closed && q.clear.is_empty() {
            q.paused = false;
            self.inner.changed.notify_one()
        }
    }
    pub fn paused(&self) -> bool {
        self.inner.q.lock().unwrap().paused
    }
    pub fn fault(&self) -> bool {
        self.inner.q.lock().unwrap().closed
    }
    pub fn held(&self) -> usize {
        self.inner.q.lock().unwrap().held
    }
    pub fn diagnostic(&self) -> serde_json::Value {
        let q = self.inner.q.lock().unwrap();
        serde_json::json!({"remaining":q.remaining,"up_attempts":q.attempts,"last_error":q.last_error,
          "request":q.last_request.map(|p|p.0),"run":q.last_request.map(|p|p.1),"busy":q.busy.is_some()})
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.inner.q.lock().unwrap().busy
    }
    pub fn check_timeout(&self, now: Instant) {
        let mut q = self.inner.q.lock().unwrap();
        if q.busy.is_some_and(|at| at <= now) {
            q.last_error = Some("timeout");
            q.busy = None;
            q.closed = true;
            q.paused = true;
            for job in q.jobs.drain(..) {
                self.inner.post(job.reply, Err(Error::Unconfirmed))
            }
        }
    }
    #[cfg(any(test, feature = "trial"))]
    pub fn expire(&self) {
        let mut q = self.inner.q.lock().unwrap();
        if !q.expired {
            q.expired = true;
            self.inner.changed.notify_one()
        }
    }
    pub fn shutdown(&mut self, deadline: Instant) -> bool {
        self.stop();
        while self.handle.as_ref().is_some_and(|h| !h.is_finished()) {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(2))
        }
        self.handle
            .take()
            .is_some_and(|h| matches!(h.join(), Ok(true)))
    }
    fn stop(&self) {
        self.inner.q.lock().unwrap().exit = true;
        self.inner.changed.notify_one();
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.stop()
    }
}

struct Pump<D> {
    driver: Driver<D>,
    ledger: Ledger,
    taps: BTreeMap<u8, Reply>,
    expired: bool,
}
impl<D: Device> Pump<D> {
    fn new(driver: Driver<D>) -> Self {
        Self {
            driver,
            ledger: Ledger::default(),
            taps: BTreeMap::new(),
            expired: false,
        }
    }
    fn commit(&mut self, s: &Inner) {
        let mut q = s.q.lock().unwrap();
        q.remaining = self.driver.remaining();
        q.attempts = self.driver.up_attempts;
        q.held = self.ledger.0.len();
        q.owners = self.ledger.0.values().map(|h| h.id.root).collect();
        q.active = None;
        q.busy = None;
    }
    fn recover(&mut self, s: &Inner) -> Result<Outcome> {
        let result = self.driver.trim(&self.ledger.keys()).map(|_| Outcome::Done);
        if result.is_err() {
            self.fail(s)
        }
        self.commit(s);
        self.taps.retain(|u, r| {
            if self.ledger.0.contains_key(u) {
                true
            } else {
                s.post(r.clone(), result);
                false
            }
        });
        result
    }
    fn fail(&mut self, s: &Inner) {
        let mut q = s.q.lock().unwrap();
        q.last_error = Some("release_unconfirmed");
        q.closed = true;
        q.paused = true;
        for job in q.jobs.drain(..) {
            s.post(job.reply, Err(Error::Unconfirmed))
        }
        for (_, r) in std::mem::take(&mut self.taps) {
            s.post(r, Err(Error::Unconfirmed))
        }
        s.wake.notify_one();
    }
    fn job(&mut self, s: &Inner, j: Job) {
        if self.driver.focus_changed() {
            let start = s.admission.history().operation(true);
            s.q.lock().unwrap().last_error = Some("foreground_changed");
            self.ledger.0.clear();
            let result = self.driver.trim(&[]);
            s.release_result(start, "focus_release", None, result.is_ok());
            if result.is_err() {
                self.fail(s)
            }
            for r in std::mem::take(&mut self.taps).into_values() {
                s.post(r, Err(Error::Conflict));
            }
            self.commit(s);
            s.post(j.reply, result.and(Err(Error::Conflict)));
            return;
        }
        let held = self.driver.remaining();
        let mut next = self.ledger.clone();
        let result = next
            .plan(j.id, j.op, j.previous, Instant::now())
            .and_then(|out| {
                if out == Outcome::Busy {
                    return Ok(out);
                }
                let mut desired = next.keys();
                if let KeyAction::Consumer(u) = j.op {
                    desired.push(consumer(u).unwrap())
                }
                self.driver.apply(&desired, || s.valid(j.id))?;
                if matches!(j.op, KeyAction::Consumer(_)) {
                    self.driver.trim(&next.keys())?
                }
                if !s.valid(j.id) {
                    return Err(Error::Stale);
                }
                Ok(out)
            });
        match result {
            Ok(Outcome::Done) => {
                if let KeyAction::Tap(u, _, ms) = j.op {
                    next.0.get_mut(&u).unwrap().deadline =
                        Some(Instant::now() + Duration::from_millis(ms.into()));
                    self.taps.insert(u, j.reply);
                    self.ledger = next;
                    self.commit(s);
                    return;
                }
                self.ledger = next
            }
            Err(e) => {
                s.q.lock().unwrap().last_error = Some(match e {
                    Error::Conflict => "conflict",
                    Error::Rejected => "send_rejected",
                    Error::Stale => "stale",
                    Error::Capacity => "capacity",
                    Error::Collision => "collision",
                    Error::Reserved => "reserved",
                    Error::Unconfirmed => "release_unconfirmed",
                    Error::Invalid => "invalid",
                    Error::QueueFull => "queue_full",
                    Error::Closed => "closed",
                });
                let lost = self
                    .ledger
                    .keys()
                    .iter()
                    .any(|&code| !self.driver.owns(code));
                let recovery = if lost || self.driver.remaining() > held {
                    s.admission.history().operation(true)
                } else {
                    None
                };
                if lost && e != Error::Unconfirmed {
                    let _ = self.driver.trim(&[]);
                }
                if e == Error::Unconfirmed || lost || self.driver.trim(&self.ledger.keys()).is_err()
                {
                    self.fail(s);
                    s.release_result(
                        recovery,
                        "recovery",
                        Some(j.id.root.serial),
                        self.driver.remaining() == 0,
                    );
                    self.commit(s);
                    s.post(j.reply, Err(Error::Unconfirmed));
                    return;
                }
                s.release_result(recovery, "recovery", Some(j.id.root.serial), true);
                let mut q = s.q.lock().unwrap();
                if j.id.epoch != q.epoch && !q.exit {
                    q.jobs.push_front(j);
                    q.active = None;
                    q.busy = None;
                    return;
                }
            }
            _ => {}
        }
        self.commit(s);
        s.post(j.reply, result)
    }
    fn run(&mut self, s: &Inner) -> bool {
        loop {
            let mut q = s.q.lock().unwrap();
            if q.exit {
                return {
                    drop(q);
                    self.driver.trim(&[]).is_ok()
                };
            }
            if !q.clear.is_empty() {
                let replies = std::mem::take(&mut q.clear);
                let epoch = q.epoch;
                let mut cut = Vec::new();
                while q.jobs.front().is_some_and(|j| j.id.epoch != epoch) {
                    cut.push(q.jobs.pop_front().unwrap().reply)
                }
                s.begin(&mut q);
                drop(q);
                self.ledger.0.clear();
                let res = self.driver.trim(&[]).map(|_| Outcome::Done);
                if res.is_err() {
                    self.fail(s)
                } else {
                    s.q.lock().unwrap().closed = false
                }
                self.commit(s);
                for r in cut
                    .into_iter()
                    .chain(std::mem::take(&mut self.taps).into_values())
                {
                    s.post(r, res.map(|_| Outcome::Released))
                }
                for (reply, start) in replies {
                    s.release_result(start, "emergency_release", None, res.is_ok());
                    s.post(reply, res)
                }
                continue;
            }
            if let Some(f) = q.finishing.pop_front() {
                q.jobs.retain(|j| j.id.root != f.owner);
                if q.closed {
                    s.post(f.reply, Err(Error::Unconfirmed));
                    continue;
                }
                s.begin(&mut q);
                drop(q);
                let before = self.ledger.0.len();
                self.ledger.finish(f.owner, f.success, self.expired);
                let result = self.recover(s);
                if self.ledger.0.len() < before {
                    s.release_result(
                        f.observed,
                        "hold_release",
                        Some(f.owner.serial),
                        result.is_ok(),
                    )
                }
                s.post(f.reply, result);
                continue;
            }
            if !q.closed {
                if q.expired && !self.expired {
                    self.expired = true;
                    s.begin(&mut q);
                    drop(q);
                    let start = s.admission.history().operation(true);
                    let before = self.ledger.0.len();
                    self.ledger.0.retain(|_, h| !h.completed);
                    let result = self.recover(s);
                    if self.ledger.0.len() < before {
                        s.release_result(start, "trial_release", None, result.is_ok())
                    }
                    continue;
                }
                let deadline = self
                    .ledger
                    .0
                    .iter()
                    .filter_map(|(&u, h)| Some((u, h.id, h.deadline?)))
                    .min_by_key(|x| x.2);
                if let Some((u, id, d)) = deadline
                    && d <= Instant::now()
                {
                    s.begin(&mut q);
                    drop(q);
                    self.ledger.expire(u, id, Instant::now());
                    let _ = self.recover(s);
                    continue;
                }
                if !q.paused
                    && let Some(j) = q.jobs.pop_front()
                {
                    if let Some(flag) = &j.picked {
                        flag.store(true, std::sync::atomic::Ordering::Release)
                    }
                    s.begin(&mut q);
                    q.active = Some(j.id.root);
                    q.last_request = Some((j.id.request, j.id.root.serial));
                    drop(q);
                    self.job(s, j);
                    continue;
                }
                if let Some((_, _, d)) = deadline {
                    drop(
                        s.changed
                            .wait_timeout(q, d.saturating_duration_since(Instant::now()))
                            .unwrap(),
                    );
                    continue;
                }
            }
            drop(s.changed.wait(q).unwrap())
        }
    }
}
