use super::{
    output::{Error, Outcome, Owner, Receipt},
    *,
};
use chainhub::config::key_output::KeyAction;
use std::sync::mpsc::{self as channel, TryRecvError};

pub(super) fn needs_output(cfg: &ValidatedConfig) -> bool {
    cfg.config().keyboard_output.enabled && cfg.config().has_keyboard_actions()
}
pub(super) struct Reset {
    done: Option<Receipt>,
    until: Instant,
    issuer: Option<channel::SyncSender<Result<Outcome, Error>>>,
}
impl Gate {
    pub(super) fn ready(&self) -> bool {
        !self.fenced.load(SeqCst) && !self.unavailable.load(SeqCst)
    }
    pub(super) fn resume_output(&self) {
        if let Some(o) = self.output.lock().unwrap().as_ref()
            && self.ready()
        {
            o.resume();
            self.wake.notify_one()
        }
    }
    pub(super) fn session(&self, available: bool) -> bool {
        let slot = self.output.lock().unwrap();
        let Some(o) = slot.as_ref() else { return false };
        self.fenced.store(true, SeqCst);
        self.unavailable.store(!available, SeqCst);
        self.close();
        o.freeze();
        self.session_change.store(true, SeqCst);
        self.wake.notify_one();
        true
    }
}
impl Keyboard {
    #[cfg(test)]
    pub(crate) fn send_key(
        &self,
        root: Owner,
        op: KeyAction,
        previous: Option<u64>,
    ) -> Result<(u64, Receipt), Error> {
        self.send_observed(root, op, previous, None)
    }
    pub(crate) fn send_observed(
        &self,
        root: Owner,
        op: KeyAction,
        previous: Option<u64>,
        picked: Option<Arc<AtomicBool>>,
    ) -> Result<(u64, Receipt), Error> {
        let slot = self.gate.output.lock().unwrap();
        if op == KeyAction::ReleaseAll && slot.is_none() {
            let (tx, rx) = channel::sync_channel(1);
            let _ = tx.send(Ok(Outcome::Done));
            return Ok((0, rx));
        }
        if !self.gate.ready() {
            return Err(Error::Closed);
        }
        slot.as_ref()
            .ok_or(Error::Closed)?
            .submit_observed(root, op, previous, picked)
    }
    pub(crate) fn finish_keys(&self, owner: Owner, success: bool) -> Option<Receipt> {
        let slot = self.gate.output.lock().unwrap();
        let o = slot.as_ref()?;
        #[cfg(feature = "trial")]
        if crate::trial::sample().remaining_ms == 0 {
            o.expire()
        }
        o.finish(owner, success)
    }
    #[cfg(feature = "trial")]
    pub(crate) fn expire_output(&self) {
        if let Some(o) = self.gate.output.lock().unwrap().as_ref() {
            o.expire()
        }
    }
    pub(crate) fn has_output(&self) -> bool {
        self.gate.output.lock().unwrap().is_some()
    }
    pub(crate) fn reset_deadline(&self) -> Option<Instant> {
        let c = self.control.lock().unwrap();
        let reset = c
            .reset
            .as_ref()
            .map(|r| r.until)
            .into_iter()
            .chain(c.release.as_ref().map(|x| x.1))
            .min();
        let busy = self
            .gate
            .output
            .lock()
            .unwrap()
            .as_ref()
            .and_then(output::Output::deadline);
        reset.into_iter().chain(busy).min()
    }
    pub(crate) fn release(&self) {
        let mut c = self.control.lock().unwrap();
        if c.release.is_some() || c.reset.is_some() {
            return;
        }
        let slot = self.gate.output.lock().unwrap();
        let Some(o) = slot.as_ref() else {
            c.release_state = if self.gate.retiring.load(SeqCst) {
                "unconfirmed"
            } else {
                "released"
            };
            return;
        };
        let recovery = o.fault() || (!self.gate.ready() && c.lease.is_none());
        let result = if recovery {
            drop(slot);
            drop(c);
            let rx = self.stop_keys();
            c = self.control.lock().unwrap();
            rx
        } else {
            o.emergency().ok()
        };
        if let Some(rx) = result {
            c.release = Some((rx, Instant::now() + Duration::from_millis(500)));
            c.release_state = "releasing";
        } else {
            c.release_state = "unconfirmed"
        }
        self.gate.wake.notify_one()
    }
    pub(crate) fn stop_keys(&self) -> Option<Receipt> {
        let mut c = self.control.lock().unwrap();
        let slot = self.gate.output.lock().unwrap();
        let Some(o) = slot.as_ref() else {
            drop(slot);
            if c.lease.take().is_some() {
                if let Some(task) = c.expiry.take() {
                    task.abort();
                }
                self.gate.fenced.store(false, SeqCst);
                self.refresh(&mut c);
            } else {
                self.invalidate();
            }
            return None;
        };
        self.gate.fenced.store(true, SeqCst);
        self.close();
        c.lease = None;
        if let Some(task) = c.expiry.take() {
            task.abort()
        }
        let (tx, rx) = channel::sync_channel(1);
        if let Some(r) = &mut c.reset
            && r.done.is_some()
        {
            r.issuer = Some(tx);
        } else if let Ok(done) = o.clear(true) {
            c.reset = Some(Reset {
                done: Some(done),
                until: Instant::now() + Duration::from_millis(500),
                issuer: Some(tx),
            });
        } else {
            let _ = tx.send(Err(Error::Unconfirmed));
        }
        Some(rx)
    }
    pub(crate) fn service_output(&self) {
        if let Some(o) = self.gate.output.lock().unwrap().as_ref() {
            o.check_timeout(Instant::now())
        }
        if self.gate.session_change.swap(false, SeqCst) {
            self.control.lock().unwrap().reset = None;
            self.stop_keys();
        }
        let mut c = self.control.lock().unwrap();
        if let Some(reset) = c.reset.as_ref() {
            let mut result = Ok(Outcome::Done);
            if let Some(done) = &reset.done {
                result = match done.try_recv() {
                    Ok(v) => v,
                    Err(TryRecvError::Empty) if Instant::now() < reset.until => return,
                    _ => Err(Error::Unconfirmed),
                };
                if result.is_ok()
                    && !self.gate.unavailable.load(SeqCst)
                    && !self.gate.session_change.load(SeqCst)
                    && !c.exiting
                {
                    c.reset.as_mut().unwrap().done = None;
                    self.gate.fenced.store(false, SeqCst);
                    self.refresh(&mut c);
                } else {
                    result = Err(Error::Unconfirmed)
                }
            }
            if result.is_ok()
                && self
                    .gate
                    .output
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_none_or(|o| o.paused())
            {
                if Instant::now() < c.reset.as_ref().unwrap().until {
                    return;
                }
                result = Err(Error::Unconfirmed)
            }
            let reset = c.reset.take().unwrap();
            if result.is_err() {
                self.gate.fenced.store(true, SeqCst);
                self.gate.close();
                self.gate.failed.store(true, SeqCst);
            } else {
                self.gate.failed.store(false, SeqCst);
            }
            if let Some(tx) = reset.issuer {
                let _ = tx.send(result);
            }
            c.release_state = if result.is_ok() {
                "released"
            } else {
                "unconfirmed"
            };
        }
        if let Some((rx, until)) = &c.release {
            let state = match rx.try_recv() {
                Ok(Ok(_)) => "released",
                Err(TryRecvError::Empty) if Instant::now() < *until => "releasing",
                _ => "unconfirmed",
            };
            c.release_state = state;
            if state != "releasing" {
                c.release = None
            }
        }
        if self
            .gate
            .output
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(output::Output::fault)
        {
            self.gate.fenced.store(true, SeqCst);
            self.gate.failed.store(true, SeqCst);
            self.close()
        }
    }
    // The configuration candidate has passed validation but is not yet active.
    pub(crate) fn before_switch(&self) -> bool {
        if !self.has_output() {
            return true;
        }
        let mut c = self.control.lock().unwrap();
        self.gate.fenced.store(true, SeqCst);
        self.close();
        c.lease = None;
        c.reset = None;
        drop(c);
        let r = self
            .gate
            .output
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .clear(true);
        r.is_ok_and(|done| matches!(done.recv_timeout(Duration::from_millis(500)), Ok(Ok(_))))
    }
    pub(crate) fn switch_failed(&self) {
        if self.has_output() {
            self.stop_keys();
        }
    }
    pub(crate) fn retire_output(&self, deadline: Instant) -> bool {
        self.gate.retiring.store(true, SeqCst);
        let retiring = self.gate.output.lock().unwrap().take();
        if let Some(mut o) = retiring
            && !o.shutdown(deadline)
        {
            *self.gate.output.lock().unwrap() = Some(o);
            self.gate.retiring.store(false, SeqCst);
            return false;
        }
        self.gate.retiring.store(false, SeqCst);
        true
    }
    pub(crate) fn output_fault(&self) -> bool {
        self.gate
            .output
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(output::Output::fault)
    }
    #[cfg(test)]
    pub(crate) fn fake_output(&self, generation: u64) -> Arc<Mutex<output::control_tests::Model>> {
        let (o, m) = output::control_tests::fake(
            generation,
            self.gate.wake.clone(),
            self.gate.watch.clone(),
        );
        *self.gate.output.lock().unwrap() = Some(o);
        m
    }
}
