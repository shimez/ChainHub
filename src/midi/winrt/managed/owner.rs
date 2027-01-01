use super::*;
use windows::Storage::Streams::IBuffer;
use windows_future::AsyncStatus;

// Completion is a hint. Only terminal status followed by a single GetResults
// can distinguish no acquisition from a late successful open.
pub(super) trait Operation {
    type Value;
    fn registration(&self) -> Option<Fault>;
    fn cancel(&self);
    fn terminal(&self) -> bool;
    fn wait(&self);
    fn take(self) -> Result<Self::Value>;
}
impl<T: RuntimeType + 'static> Operation for Pending<T> {
    type Value = T;
    fn registration(&self) -> Option<Fault> {
        self.registration
    }
    fn cancel(&self) {
        let _ = self.operation.Cancel();
    }
    fn terminal(&self) -> bool {
        self.operation.Status().is_ok_and(|s| {
            matches!(
                s,
                AsyncStatus::Completed | AsyncStatus::Canceled | AsyncStatus::Error
            )
        })
    }
    fn wait(&self) {
        // A failed SetCompleted leaves no reliable wakeup. Bound the poll to
        // the lifetime of this one outstanding operation, including Cancel.
        let delay = Duration::from_millis(10);
        if self.registration.is_some()
            || matches!(
                self.ready.recv_timeout(delay),
                Err(mpsc::RecvTimeoutError::Disconnected)
            )
        {
            thread::park_timeout(delay)
        }
    }
    fn take(self) -> Result<T> {
        self.stage.api(self.operation.GetResults())
    }
}
pub(super) fn recover<O: Operation>(
    op: O,
    mut stopped: impl FnMut() -> bool,
) -> (Result<O::Value>, Option<Fault>) {
    let mut reject = op.registration();
    let mut cancelled = false;
    loop {
        if stopped() {
            reject.get_or_insert(Stage::Open.fault(Reason::Cancelled));
        }
        if op.terminal() {
            return (op.take(), reject);
        }
        if reject.is_some() && !cancelled {
            cancelled = true;
            op.cancel();
            continue;
        }
        op.wait()
    }
}

pub(super) fn release<P: PortOps>(
    port: P,
    token: Option<i64>,
    gate: &Gate,
    mut phase: impl FnMut(Phase),
) -> Exit {
    phase(Phase::Stop);
    gate.publish(None);
    let revoked = token.is_none_or(|t| port.revoke(t).is_ok());
    gate.drain();
    phase(Phase::Close);
    let closed = port.close().is_ok();
    drop(port);
    if !closed {
        Exit::Unconfirmed(Stage::Close)
    } else if !revoked {
        Exit::Unconfirmed(Stage::Revoke)
    } else {
        Exit::Released
    }
}
fn prepare(msg: Short) -> Result<IBuffer> {
    let writer = Stage::Send.api(factories::writer())?;
    Stage::Send.api(writer.WriteBytes(&msg.packed().to_le_bytes()[..msg.len()]))?;
    let buffer = Stage::Send.api(writer.DetachBuffer())?;
    if Stage::Send.api(buffer.Length())? != msg.len() as u32 {
        return Err(Stage::Send.fault(Reason::Length));
    }
    Ok(buffer)
}
fn output(h: &Shared, s: Serial, p: &IMidiOutPort) -> Result<()> {
    loop {
        let mut state = h.state.lock().unwrap();
        let request = loop {
            if state.leases[&s].invalid {
                return Ok(());
            }
            if let Some(req) = state.prepare_head(s, h.start.elapsed()) {
                h.wake.notify_all();
                break req;
            }
            state = h.wake.wait(state).unwrap();
        };
        drop(state);
        send_one(h, request, prepare, |buffer| {
            Stage::Send.api(p.SendBuffer(buffer))
        })?;
    }
}
pub(super) fn send_one<B>(
    h: &Shared,
    request: Preparation,
    make: impl FnOnce(Short) -> Result<B>,
    send: impl FnOnce(&B) -> Result<()>,
) -> Result<()> {
    let buffer = make(request.msg);
    let start = h.edit(|st, now| st.prepared(request, buffer.is_ok(), now));
    let buffer = buffer?;
    if start {
        let result = send(&buffer);
        let at = std::time::Instant::now();
        h.edit(|st, now| st.returned_at(request.output, result, now, at));
        if result.is_err_and(|f| f.reason == Reason::Disconnected) {
            return result;
        }
    }
    Ok(())
}
pub(super) type Route = fn(Uuid, Short) -> (Vec<Uuid>, Option<Stamp>);
pub(super) fn input(h: &Shared, s: Serial, rx: Receiver<Slot>, route: Route) -> Result<()> {
    let gate = h.state.lock().unwrap().leases[&s].gate.clone();
    loop {
        // No periodic wakeup on idle inputs. Exit guards and invalidation
        // signal the same condition, so a hung read cannot delay Stop.
        let mut guard = gate.state.lock().unwrap();
        let slot = loop {
            if guard.0.is_none() {
                return Ok(());
            }
            match rx.try_recv() {
                Ok(slot) => break slot,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(Stage::Receive.fault(Reason::Disconnected));
                }
                Err(_) => guard = gate.drained.wait(guard).unwrap(),
            }
        };
        drop(guard);
        let Some((stamp, id)) = h.edit(|st, _| {
            let l = &st.leases[&s];
            if l.invalid || l.stamp.config != slot.1 {
                st.stats.entry(l.reg.id).or_default().stale_input += 1;
                None
            } else {
                Some((l.stamp, l.reg.id))
            }
        }) else {
            continue;
        };
        // Never abandon an earlier, still-live slot in favour of a later one.
        let mut guard = gate.state.lock().unwrap();
        while guard.0 == Some(stamp.config) {
            match slot.0.try_recv() {
                Ok((_permit, Ok(msg))) => {
                    drop(guard);
                    h.edit(|st, _| {
                        if st.live {
                            if let Some(at) = slot.3
                                && st.current(stamp)
                                && st.settings.enabled
                            {
                                h.admission.history().midi(
                                    at,
                                    crate::inputs::history::Midi {
                                        port: id,
                                        connection: stamp.connection,
                                        serial: stamp.serial,
                                        bytes: [msg.status, msg.data[0], msg.data[1]],
                                        len: msg.len,
                                    },
                                );
                            }
                            st.receive_observed(
                                stamp,
                                id,
                                msg,
                                slot.2,
                                slot.3.map(|at| (&h.admission, at)),
                            )
                        } else {
                            let (matches, forward) = route(id, msg);
                            st.route(stamp, msg, matches, forward);
                        }
                    });
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => guard = gate.drained.wait(guard).unwrap(),
                other => {
                    drop(guard);
                    h.edit(|st, _| {
                        let counts = st.stats.entry(id).or_default();
                        counts.unsupported += 1;
                        match other {
                            Ok((_, Err(f))) => match f.reason {
                                Reason::SysEx => counts.sysex += 1,
                                Reason::Undefined => counts.undefined += 1,
                                Reason::Length | Reason::Data => counts.invalid += 1,
                                _ => counts.driver_errors += 1,
                            },
                            _ => counts.driver_errors += 1,
                        }
                    });
                    break;
                }
            }
        }
    }
}
fn recheck(h: &Shared, s: Serial) -> bool {
    let mut state = h.state.lock().unwrap();
    let l = &state.leases[&s];
    if l.invalid {
        return false;
    }
    let d = l.reg.key.direction;
    let ble = l.reg.key.ble();
    for src in [Some(Source::Midi(d)), ble.then_some(Source::Bluetooth)]
        .into_iter()
        .flatten()
    {
        state.inventory.lanes[src.index()].request();
        h.wake.notify_all();
        while !state.leases[&s].invalid && state.inventory.get(src).dirty {
            state = h.wake.wait(state).unwrap();
        }
    }
    state.valid_open(s)
}
fn session(h: &Shared, s: Serial, route: Route) -> Result<Exit> {
    let driver = Driver(Apartment::enter()?);
    let (key, gate) = h.edit(|st, _| (st.leases[&s].reg.key.clone(), st.leases[&s].gate.clone()));
    let ep = Endpoint {
        direction: key.direction,
        id: key.id,
        #[cfg(test)]
        name: String::new(),
    };
    if !recheck(h, s) || !h.edit(|st, _| st.valid_open(s)) {
        return Ok(Exit::Released);
    }
    let stopped = || h.state.lock().unwrap().leases[&s].invalid;
    let (port, reject) = match driver.open(&ep)? {
        Opening::Input(op) => {
            let (p, f) = recover(op, stopped);
            if p.is_err() && stopped() {
                return Ok(Exit::Released);
            }
            (Port::Input(p?), f)
        }
        Opening::Output(op) => {
            let (p, f) = recover(op, stopped);
            if p.is_err() && stopped() {
                return Ok(Exit::Released);
            }
            (Port::Output(p?), f)
        }
    };
    let mut token = None;
    let result = (|| {
        if let Some(f) = reject {
            return Err(f);
        }
        let (direction, id) = port.identity()?;
        if direction != ep.direction || id != ep.id.as_str() {
            return Err(Stage::Verify.fault(Reason::Mismatch));
        }
        if !recheck(h, s) {
            return Ok(());
        }
        match &port {
            Port::Input(_) => {
                let (mut sink, rx) = Sink::new();
                sink.admission = h.admission.clone();
                h.edit(|st, _| st.leases.get_mut(&s).unwrap().attach_input(&mut sink));
                token = Some(port.subscribe(sink)?);
                if h.edit(|st, t| st.ready(s, t)) {
                    input(h, s, rx, route)?
                }
            }
            Port::Output(p) => {
                if h.edit(|st, t| st.ready(s, t)) {
                    output(h, s, p)?
                }
            }
        }
        Ok(())
    })();
    let exit = release(port, token, &gate, |phase| {
        h.edit(|st, t| {
            st.invalidate(s);
            st.leases.get_mut(&s).unwrap().transition(phase, t)
        })
    });
    if exit != Exit::Released {
        return Ok(exit);
    }
    match result {
        Err(f) if f.reason != Reason::Cancelled => Err(f),
        _ => Ok(exit),
    }
}
pub(super) fn run(h: Arc<Shared>, s: Serial, route: Route) -> Exit {
    session(&h, s, route).unwrap_or_else(Exit::Failed)
}
