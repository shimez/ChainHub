//! The core owns logical tickets. Native calls, including close and DPAPI, only
//! run on the bounded worker side. No native handle or callback borrows a run.
use super::*;
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub session: Uuid,
    pub generation: u64,
    pub root: ChainId,
    pub serial: u64,
    pub wait: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub result: Result<u16, Failure>,
    pub started: bool,
    pub elapsed: Duration,
}
#[derive(Default)]
struct State {
    started: bool,
    done: Option<Outcome>,
}
pub(super) struct Control {
    pub id: usize,
    pub due: Instant,
    accepted: Instant,
    state: Mutex<State>,
    pool: Arc<Pool>,
    tx: mpsc::SyncSender<wire::Event>,
    pub fault: AtomicBool,
    tls_error: AtomicBool,
}
impl Control {
    fn finish(&self, result: Result<u16, Failure>) -> Outcome {
        let mut s = self.state.lock().unwrap();
        if let Some(done) = s.done {
            return done;
        }
        let now = Instant::now();
        let result = if self.tls_error.load(Ordering::Acquire) {
            Err(Failure::Tls)
        } else if self.fault.load(Ordering::Acquire) {
            Err(Failure::Internal)
        } else if now >= self.due && !matches!(result,Err(e) if e.class()==FailureClass::Protected)
        {
            Err(Failure::Timeout)
        } else {
            result
        };
        let done = Outcome {
            started: s.started,
            result,
            elapsed: now - self.accepted,
        };
        s.done = Some(done);
        drop(s);
        if matches!(result, Err(Failure::Timeout | Failure::Cancelled)) {
            let _ = self.tx.try_send(wire::Event::Stop);
        }
        self.pool.changed.notify_one();
        done
    }
    pub fn check(&self) -> Result<(), Failure> {
        if self.fault.load(Ordering::Acquire) {
            return Err(Failure::Internal);
        }
        if self.state.lock().unwrap().done.is_some() {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= self.due {
            return Err(Failure::Timeout);
        }
        Ok(())
    }
    pub fn start(&self) -> Result<(), Failure> {
        let mut s = self.state.lock().unwrap();
        if s.done.is_some() {
            return Err(Failure::Cancelled);
        }
        if s.started || self.fault.load(Ordering::Acquire) {
            return Err(Failure::Internal);
        }
        if Instant::now() >= self.due {
            return Err(Failure::Timeout);
        }
        s.started = true;
        Ok(())
    }
    pub fn complete(&self, r: Result<u16, Failure>) {
        self.finish(r);
    }
    fn cancel(&self, f: Failure) -> Outcome {
        self.finish(Err(f))
    }
}
pub struct Ticket {
    pub key: Key,
    approval: Approval,
    control: Arc<Control>,
}
impl Ticket {
    pub fn matches_request(&self, cfg: &ValidatedConfig, request: &Request) -> bool {
        self.approval.profile_id == request.profile_id
            && cfg.config().http.approvals.contains(&self.approval)
    }
    pub fn id(&self) -> usize {
        self.control.id
    }
    pub fn deadline(&self) -> Instant {
        self.control.due
    }
    pub fn cancel(&self) -> Outcome {
        self.control.cancel(Failure::Cancelled)
    }
    pub fn poll(&self) -> Option<Outcome> {
        if let Some(done) = self.control.state.lock().unwrap().done {
            return Some(done);
        }
        (Instant::now() >= self.deadline()).then(|| self.control.cancel(Failure::Timeout))
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if self.control.state.lock().unwrap().done.is_none() {
            self.cancel();
        }
    }
}
#[derive(Default)]
pub struct Pool {
    last: Mutex<Option<Outcome>>,
    active: AtomicUsize,
    pub changed: Notify,
    released: Notify,
    failed: AtomicBool,
}
struct Slot {
    port: u16,
    control: Arc<Control>,
}
struct Registry {
    listeners: Vec<u16>,
    slots: Vec<Slot>,
    last: usize,
}
static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    listeners: Vec::new(),
    slots: Vec::new(),
    last: 0,
});

struct Listener(u16);
impl Drop for Listener {
    fn drop(&mut self) {
        REGISTRY.lock().unwrap().listeners.retain(|&p| p != self.0);
    }
}
// The socket must be bound but not listening until this lease is obtained.
pub fn management_port(port: u16) -> Option<impl Drop + Send> {
    let mut r = REGISTRY.lock().unwrap();
    if r.listeners.contains(&port) || r.slots.iter().any(|s| s.port == port) {
        return None;
    }
    r.listeners.push(port);
    Some(Listener(port))
}
pub(super) fn notify(id: usize, event: wire::Event) {
    // No OS calls, allocation, waits on queue space or dispatch from callbacks.
    let Ok(r) = REGISTRY.lock() else { return };
    if let Some(s) = r.slots.iter().find(|s| s.control.id == id) {
        if event.tls_error() {
            s.control.tls_error.store(true, Ordering::Release);
        }
        if s.control.tx.try_send(event).is_err() {
            s.control.fault.store(true, Ordering::Release);
        }
    }
}
impl Pool {
    pub fn diagnostic(&self) -> serde_json::Value {
        let now = Instant::now();
        let registry = REGISTRY.lock().unwrap();
        let delayed = registry
            .slots
            .iter()
            .filter(|s| now.saturating_duration_since(s.control.due) > Duration::from_secs(2))
            .count();
        let failed = self.failed.load(Ordering::Acquire);
        let active = registry.slots.len();
        drop(registry);
        let last = self.last.lock().unwrap().map(|o| {
            let (status, reason) = match o.result {
                Ok(n) | Err(Failure::Status(n)) => (Some(n), None),
                Err(e) => (None, Some(format!("{e:?}"))),
            };
            serde_json::json!({"ms":o.elapsed.as_millis(),"status":status,"reason":reason})
        });
        serde_json::json!({"active":active,"suppressed":failed||delayed>0,"quarantined":failed,"overdue":delayed,"last":last})
    }
    pub fn record(&self, outcome: Outcome) {
        *self.last.lock().unwrap() = Some(outcome);
    }
    pub fn active(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }
    pub async fn drain(&self, deadline: Instant) -> io::Result<()> {
        while self.active() > 0 {
            tokio::time::timeout_at(deadline.into(), self.released.notified())
                .await
                .map_err(|_| io::Error::other("HTTP release unconfirmed"))?;
        }
        if self.failed.load(Ordering::Acquire) {
            return Err(io::Error::other("HTTP owner failed"));
        }
        Ok(())
    }
    fn release(&self, id: usize) {
        REGISTRY
            .lock()
            .unwrap()
            .slots
            .retain(|s| s.control.id != id);
        self.active.fetch_sub(1, Ordering::AcqRel);
        self.released.notify_one();
    }
    /// `request` is the current action of the immutable validated generation.
    pub fn submit(
        self: &Arc<Self>,
        key: Key,
        cfg: &ValidatedConfig,
        request: &Request,
        input: &[Value],
        index: Option<&Value>,
    ) -> Result<Ticket, Failure> {
        let accepted = Instant::now();
        if !cfg
            .http_requests
            .contains(&std::ptr::from_ref(request).addr())
            || cfg.chain(key.root).is_none()
        {
            return Err(Failure::Permission);
        }
        let profile = cfg
            .approved_http(request.profile_id, None)
            .ok_or(Failure::Permission)?;
        let port = profile.port().ok_or(Failure::Permission)?;
        let approval = cfg
            .config()
            .http
            .approvals
            .iter()
            .find(|a| a.profile_id == request.profile_id)
            .cloned()
            .ok_or(Failure::Permission)?;
        let due = accepted + Duration::from_millis(request.timeout_ms.into());
        let (control, rx) = self.reserve(accepted, due, port)?;
        let owner = control.clone();
        let (p, r, args, index) = (
            profile.clone(),
            request.clone(),
            input.to_vec(),
            index.cloned(),
        );
        self.spawn(owner, move |owner| {
            owner.check()?;
            let payload = render::Payload::build(&r, &p, &args, index.as_ref())?;
            owner.check()?;
            wire::run(owner, rx, &p, r.method, payload)
        })?;
        Ok(Ticket {
            key,
            approval,
            control,
        })
    }
    fn reserve(
        self: &Arc<Self>,
        accepted: Instant,
        due: Instant,
        port: u16,
    ) -> Result<(Arc<Control>, mpsc::Receiver<wire::Event>), Failure> {
        let (tx, rx) = mpsc::sync_channel(8);
        let control = {
            let mut r = REGISTRY.lock().unwrap();
            if r.listeners.contains(&port) {
                return Err(Failure::Permission);
            }
            if self.failed.load(Ordering::Acquire)
                || r.slots.iter().any(|s| {
                    accepted.saturating_duration_since(s.control.due) > Duration::from_secs(2)
                })
            {
                return Err(Failure::Internal);
            }
            if r.slots.len() >= 4 {
                return Err(Failure::Busy);
            }
            r.last = r.last.checked_add(1).ok_or(Failure::Internal)?;
            let control = Arc::new(Control {
                id: r.last,
                due,
                accepted,
                state: Mutex::default(),
                pool: self.clone(),
                tx,
                fault: AtomicBool::new(false),
                tls_error: AtomicBool::new(false),
            });
            r.slots.push(Slot {
                port,
                control: control.clone(),
            });
            self.active.fetch_add(1, Ordering::AcqRel);
            control
        };
        Ok((control, rx))
    }
    fn spawn(
        &self,
        owner: Arc<Control>,
        work: impl FnOnce(&Control) -> Result<bool, Failure> + Send + 'static,
    ) -> Result<(), Failure> {
        let id = owner.id;
        let spawned = std::thread::Builder::new()
            .name("HTTP".into())
            .spawn(move || {
                // Any unwinding native operation is quarantined. Never recycle an
                // uncertain slot, callback context or outstanding OS buffer.
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&owner)));
                match result {
                    Ok(Ok(true)) => (),
                    Ok(Err(reason)) => owner.complete(Err(reason)),
                    Ok(Ok(false)) | Err(_) => {
                        owner.pool.failed.store(true, Ordering::Release);
                        owner.complete(Err(Failure::Internal));
                        return;
                    }
                }
                owner.pool.release(owner.id);
            });
        if spawned.is_err() {
            self.release(id);
            return Err(Failure::Internal);
        }
        Ok(())
    }
    /// No request bytes or credentials. A stalled native connect retains its slot.
    pub async fn probe(self: &Arc<Self>, origin: String) -> Result<(), Failure> {
        use windows::Networking::{
            HostName,
            Sockets::{SocketProtectionLevel, StreamSocket},
        };
        let mut p = Profile::placeholder(Uuid::nil());
        p.origin = origin;
        let port = p.port().ok_or(Failure::Invalid)?;
        let now = Instant::now();
        let due = now + Duration::from_secs(3);
        let (owner, _rx) = self.reserve(now, due, port)?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.spawn(owner, move |c| {
            let mut release = true;
            let result = (|| {
                let host =
                    HostName::CreateHostName(&"127.0.0.1".into()).map_err(|_| Failure::Internal)?;
                let socket = StreamSocket::new().map_err(|_| Failure::Internal)?;
                let level = if p.origin.starts_with("https:") {
                    SocketProtectionLevel::Tls12
                } else {
                    SocketProtectionLevel::PlainSocket
                };
                c.start()?;
                let connected = socket
                    .ConnectWithProtectionLevelAsync(&host, &port.to_string().into(), level)
                    .and_then(|op| {
                        while op.Status() == Ok(windows_future::AsyncStatus::Started) {
                            if Instant::now() >= due {
                                let _ = op.Cancel();
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        op.join()
                    });
                release = socket.Close().is_ok();
                if !release {
                    return Err(Failure::Internal);
                }
                c.check()?;
                connected.map_err(|_| Failure::Connect)
            })();
            let _ = tx.send(result);
            Ok(release)
        })?;
        tokio::time::timeout_at(due.into(), rx)
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Internal)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn control(due: Instant) -> Control {
        Control {
            id: 1,
            due,
            accepted: Instant::now(),
            state: Mutex::default(),
            pool: Arc::default(),
            tx: mpsc::sync_channel(8).0,
            fault: AtomicBool::new(false),
            tls_error: AtomicBool::new(false),
        }
    }
    #[test]
    fn invalidation_and_deadline_precede_native_send() {
        let c = control(Instant::now() + Duration::from_secs(1));
        let stopped = c.cancel(Failure::Cancelled);
        assert!(!stopped.started);
        assert_eq!(c.start(), Err(Failure::Cancelled));
        assert_eq!(c.finish(Ok(200)), stopped);
        let c = control(Instant::now());
        assert_eq!(c.start(), Err(Failure::Timeout));
        assert_eq!(c.finish(Ok(200)).result, Err(Failure::Timeout));
        let c = control(Instant::now() + Duration::from_secs(1));
        c.start().unwrap();
        let cancelled = c.cancel(Failure::Cancelled);
        assert!(cancelled.started);
        assert_eq!(c.finish(Ok(200)), cancelled);
        let c = control(Instant::now() + Duration::from_secs(1));
        c.start().unwrap();
        let accepted = c.finish(Ok(202));
        assert_eq!(c.finish(Err(Failure::Transport)), accepted);
    }
    #[tokio::test]
    async fn release_unconfirmed_fails_shutdown() {
        let pool = Pool::default();
        pool.failed.store(true, Ordering::Release);
        assert_eq!(pool.diagnostic()["suppressed"], true);
        assert_eq!(pool.diagnostic()["quarantined"], true);
        pool.failed.store(false, Ordering::Release);
        pool.active.store(1, Ordering::Release);
        assert!(pool.drain(Instant::now()).await.is_err());
        assert_eq!(pool.active(), 1);
    }
}
