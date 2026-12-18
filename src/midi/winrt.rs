//! Phase 4.1-D: compiled only in the test assembly. No settings or live ledger.
//! The owner keeps its apartment, operations and handles. Only values cross
//! the boundary; completion handlers signal the owner, never extract ports.
use super::worker::Short;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use windows::{
    Devices::{
        Enumeration::DeviceInformation,
        Midi::{IMidiOutPort, MidiInPort, MidiMessageReceivedEventArgs, MidiOutPort},
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter},
    core::{Error, HSTRING, RuntimeType},
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

mod managed;
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Direction {
    Input,
    Output,
}

#[derive(Clone)]
struct Endpoint {
    direction: Direction,
    id: String,
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Initialize,
    Enumerate,
    Open,
    Verify,
    Subscribe,
    Receive,
    Send,
    Revoke,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Access,
    Busy,
    Disconnected,
    Cancelled,
    Null,
    Mismatch,
    Length,
    Data,
    Undefined,
    SysEx,
    Callback,
    Other,
}

// No driver-provided text (may contain endpoint IDs) in diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fault {
    stage: Stage,
    reason: Reason,
    code: Option<u32>,
}
type Result<T> = std::result::Result<T, Fault>;

impl Stage {
    fn fault(self, reason: Reason) -> Fault {
        Fault {
            stage: self,
            reason,
            code: None,
        }
    }
    fn api<T>(self, value: windows::core::Result<T>) -> Result<T> {
        value.map_err(|e| {
            let code = e.code().0 as u32;
            let reason = match code {
                // windows-core projects successful null interface results as Error::empty.
                0 => Reason::Null,
                0x80070005 => Reason::Access,
                0x80070020 | 0x800700aa => Reason::Busy,
                0x8007048f | 0x80000013 | 0x80010108 => Reason::Disconnected,
                0x800704c7 => Reason::Cancelled,
                _ => Reason::Other,
            };
            Fault {
                stage: self,
                reason,
                code: Some(code),
            }
        })
    }
}

// The projected RoInitialize returns Result<()> and loses S_FALSE.
#[link(name = "runtimeobject")]
unsafe extern "system" {
    fn RoInitialize(kind: u32) -> i32;
    fn RoUninitialize();
}

#[derive(Debug, PartialEq)]
enum Initialization {
    New,
    AlreadyInitialized,
}

// Rc is intentionally !Send and !Sync. Operations and sessions retain a
// reference, so an early return cannot uninitialize before their COM drops.
struct Apartment {
    state: Initialization,
}
impl Apartment {
    fn enter() -> Result<Rc<Self>> {
        // SAFETY: RO_INIT_MULTITHREADED, balanced once per successful call.
        let hr = unsafe { RoInitialize(1) };
        let state = match hr {
            0 => Initialization::New,
            1 => Initialization::AlreadyInitialized,
            _ => {
                return Stage::Initialize.api(Err(Error::from_hresult(windows::core::HRESULT(hr))));
            }
        };
        Ok(Rc::new(Self { state }))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: the last Rc is released on the initializing thread.
        unsafe { RoUninitialize() }
    }
}

fn guarded(f: impl FnOnce()) -> windows::core::Result<()> {
    catch_unwind(AssertUnwindSafe(f))
        .map_err(|_| Error::from_hresult(windows::core::HRESULT(0x80004005u32 as i32)))
}

fn register(
    stage: Stage,
    set: impl FnOnce(SyncSender<()>) -> windows::core::Result<()>,
) -> Result<Receiver<()>> {
    // Install the signal first: SetCompleted may invoke its delegate inline.
    let (signal, ready) = mpsc::sync_channel(1);
    stage.api(set(signal))?;
    Ok(ready)
}

fn completed<T>(
    stage: Stage,
    ready: Receiver<()>,
    get: impl FnOnce() -> windows::core::Result<T>,
) -> Result<T> {
    ready.recv().map_err(|_| stage.fault(Reason::Callback))?;
    stage.api(get())
}

// Keep the operation on the owner, separate from its notification. D3
// cancellation can be added to the wait without moving the result to a callback.
struct Pending<T: RuntimeType + 'static> {
    operation: IAsyncOperation<T>,
    ready: Receiver<()>,
    registration: Option<Fault>,
    stage: Stage,
    _owner: Rc<Apartment>,
}
impl<T: RuntimeType + 'static> Pending<T> {
    fn start(
        owner: &Rc<Apartment>,
        stage: Stage,
        op: windows::core::Result<IAsyncOperation<T>>,
    ) -> Result<Self> {
        let operation = stage.api(op)?;
        let ready = register(stage, |signal| {
            let callback = AsyncOperationCompletedHandler::<T>::new(move |_, _| {
                guarded(|| {
                    let _ = signal.try_send(());
                })
            });
            operation.SetCompleted(&callback)
        });
        // The operation already exists. Losing its completion delegate does
        // not release an acquired port. The managed owner recovers by Status.
        let (ready, registration) = match ready {
            Ok(rx) => (rx, None),
            Err(f) => (mpsc::sync_channel(1).1, Some(f)),
        };
        Ok(Self {
            operation,
            ready,
            registration,
            stage,
            _owner: owner.clone(),
        })
    }

    // Only called by the isolated owner, never a Tokio or tray thread.
    fn finish(self) -> Result<T> {
        if let Some(f) = self.registration {
            return Err(f);
        }
        completed(self.stage, self.ready, || self.operation.GetResults())
    }
}

enum Opening {
    Input(Pending<MidiInPort>),
    Output(Pending<IMidiOutPort>),
}

struct Driver(Rc<Apartment>);
impl Driver {
    fn list(&self, direction: Direction) -> Result<Vec<Endpoint>> {
        let stage = Stage::Enumerate;
        let selector = stage.api(match direction {
            Direction::Input => MidiInPort::GetDeviceSelector(),
            Direction::Output => MidiOutPort::GetDeviceSelector(),
        })?;
        let devices = Pending::start(
            &self.0,
            stage,
            DeviceInformation::FindAllAsyncAqsFilter(&selector),
        )?
        .finish()?;
        let mut result = Vec::new();
        for i in 0..stage.api(devices.Size())? {
            let device = stage.api(devices.GetAt(i))?;
            if !stage.api(device.IsEnabled())? {
                continue;
            }
            let id = String::from_utf16(&stage.api(device.Id())?)
                .map_err(|_| stage.fault(Reason::Data))?;
            if id.is_empty() || id.contains('\0') {
                continue;
            }
            result.push(Endpoint {
                direction,
                id,
                name: stage.api(device.Name())?.to_string_lossy(),
            });
        }
        Ok(result)
    }

    fn open(&self, endpoint: &Endpoint) -> Result<Opening> {
        let id = HSTRING::from(endpoint.id.as_str());
        Ok(match endpoint.direction {
            Direction::Input => Opening::Input(Pending::start(
                &self.0,
                Stage::Open,
                MidiInPort::FromIdAsync(&id),
            )?),
            Direction::Output => Opening::Output(Pending::start(
                &self.0,
                Stage::Open,
                MidiOutPort::FromIdAsync(&id),
            )?),
        })
    }
}

fn short(bytes: &[u8]) -> Result<Short> {
    let stage = Stage::Receive;
    let Some(&status) = bytes.first() else {
        return Err(stage.fault(Reason::Length));
    };
    Short::from_bytes(bytes).ok_or_else(|| {
        stage.fault(match status {
            0xf0 | 0xf7 => Reason::SysEx,
            _ => match super::worker::short_len(status) {
                None => Reason::Undefined,
                Some(n) if n as usize != bytes.len() => Reason::Length,
                _ => Reason::Data,
            },
        })
    })
}

fn read_raw(
    length: u32,
    capacity: u32,
    read: impl FnOnce(&mut [u8]) -> windows::core::Result<()>,
) -> Result<Short> {
    if length == 0 || length > capacity {
        return Err(Stage::Receive.fault(Reason::Length));
    }
    // Large SysEx notifications need only their status byte for classification.
    let mut bytes = [0; 3];
    let n = if length > 3 { 1 } else { length as usize };
    Stage::Receive.api(read(&mut bytes[..n]))?;
    if length > 3 && !matches!(bytes[0], 0xf0 | 0xf7) {
        return Err(Stage::Receive.fault(Reason::Length));
    }
    short(&bytes[..n])
}

fn receive(args: windows::core::Result<&MidiMessageReceivedEventArgs>) -> Result<Short> {
    let raw = Stage::Receive.api(args.and_then(|e| e.Message()?.RawData()))?;
    read_raw(
        Stage::Receive.api(raw.Length())?,
        Stage::Receive.api(raw.Capacity())?,
        |bytes| DataReader::FromBuffer(&raw)?.ReadBytes(bytes),
    )
}

// The reader owns the permit until it publishes the outcome. Dequeuing (or
// abandoning) an unfinished slot cannot make room while the reader is active.
struct Slot(Receiver<(OwnedSemaphorePermit, Result<Short>)>, u64);

impl Slot {
    fn finish(self, timeout: std::time::Duration) -> Result<Short> {
        let (_permit, result) = self
            .0
            .recv_timeout(timeout)
            .map_err(|_| Stage::Receive.fault(Reason::Callback))?;
        result
    }
}

// Reserve in callback entry order, before reading RawData. A later callback
// can finish first without overtaking an earlier slot. No wait on the ABI side.
struct Sink {
    gate: Option<Arc<managed::Gate>>,
    queue: SyncSender<Slot>,
    capacity: Arc<Semaphore>,
    rejected: [AtomicUsize; Reason::Other as usize + 1],
    lost: Arc<AtomicUsize>,
}
impl Sink {
    fn new() -> (Self, Receiver<Slot>) {
        let (queue, rx) = mpsc::sync_channel(super::CAP);
        (
            Self {
                gate: None,
                queue,
                capacity: Arc::new(Semaphore::new(super::CAP)),
                rejected: Default::default(),
                lost: Arc::default(),
            },
            rx,
        )
    }
    fn capture(&self, read: impl FnOnce() -> Result<Short>) {
        let entry = self.gate.as_ref().map(|g| g.enter());
        let generation = match &entry {
            Some(e) => match e.generation {
                Some(g) => g,
                None => return,
            },
            None => 0,
        };
        let Ok(permit) = self.capacity.clone().try_acquire_owned() else {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let (complete, slot) = mpsc::sync_channel(1);
        if self.queue.try_send(Slot(slot, generation)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // Complete even a panicking read in its original position. The outer
        // ABI guard still covers the rest of the callback.
        let result = catch_unwind(AssertUnwindSafe(read))
            .unwrap_or_else(|_| Err(Stage::Receive.fault(Reason::Callback)));
        if let Err(fault) = result {
            self.rejected[fault.reason as usize].fetch_add(1, Ordering::Relaxed);
        }
        // A disconnected consumer drops the same permit on the error path.
        let _ = complete.try_send((permit, result));
    }
}

enum Port {
    Input(MidiInPort),
    Output(IMidiOutPort),
}

// The fake and real ports use the same verify/subscribe/cleanup transaction.
trait PortOps {
    fn identity(&self) -> Result<(Direction, HSTRING)>;
    fn subscribe(&self, sink: Sink) -> Result<i64>;
    fn revoke(&self, token: i64) -> Result<()>;
    fn send(&self, bytes: &[u8]) -> Result<()>;
    fn close(&self) -> Result<()>;
}
impl PortOps for Port {
    fn identity(&self) -> Result<(Direction, HSTRING)> {
        Ok(match self {
            Self::Input(p) => (Direction::Input, Stage::Verify.api(p.DeviceId())?),
            Self::Output(p) => (Direction::Output, Stage::Verify.api(p.DeviceId())?),
        })
    }
    fn subscribe(&self, sink: Sink) -> Result<i64> {
        let Self::Input(port) = self else {
            return Err(Stage::Subscribe.fault(Reason::Mismatch));
        };
        let handler =
            TypedEventHandler::<MidiInPort, MidiMessageReceivedEventArgs>::new(move |_, args| {
                guarded(|| sink.capture(|| receive(args.ok())))
            });
        Stage::Subscribe.api(port.MessageReceived(&handler))
    }
    fn revoke(&self, token: i64) -> Result<()> {
        let Self::Input(port) = self else {
            return Err(Stage::Revoke.fault(Reason::Mismatch));
        };
        Stage::Revoke.api(port.RemoveMessageReceived(token))
    }
    fn send(&self, bytes: &[u8]) -> Result<()> {
        let Self::Output(port) = self else {
            return Err(Stage::Send.fault(Reason::Mismatch));
        };
        let writer = Stage::Send.api(DataWriter::new())?;
        Stage::Send.api(writer.WriteBytes(bytes))?;
        let buffer = Stage::Send.api(writer.DetachBuffer())?;
        if Stage::Send.api(buffer.Length())? != bytes.len() as u32 {
            return Err(Stage::Send.fault(Reason::Length));
        }
        Stage::Send.api(port.SendBuffer(&buffer))
    }
    fn close(&self) -> Result<()> {
        Stage::Close.api(match self {
            Self::Input(p) => p.Close(),
            Self::Output(p) => p.Close(),
        })
    }
}

struct Handle<P: PortOps> {
    port: P,
    token: Option<i64>,
    closed: bool,
    _owner: Rc<Apartment>,
}
impl<P: PortOps> Handle<P> {
    fn attach(
        owner: &Rc<Apartment>,
        port: P,
        endpoint: &Endpoint,
        sink: Option<Sink>,
    ) -> Result<Self> {
        let mut handle = Self {
            port,
            token: None,
            closed: false,
            _owner: owner.clone(),
        };
        let (direction, id) = handle.port.identity()?;
        if endpoint.direction != direction
            || id != endpoint.id.as_str()
            || sink.is_some() != (direction == Direction::Input)
        {
            return Err(Stage::Verify.fault(Reason::Mismatch));
        }
        if let Some(sink) = sink {
            handle.token = Some(handle.port.subscribe(sink)?);
        }
        Ok(handle)
    }
    fn send(&self, msg: Short) -> Result<()> {
        self.port.send(&msg.packed().to_le_bytes()[..msg.len()])
    }
    fn shutdown(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let stopped = self.token.take().map(|t| self.port.revoke(t)).transpose();
        let closed = self.port.close();
        closed.and(stopped.map(|_| ()))
    }
    fn close(mut self) -> Result<()> {
        self.shutdown()
    }
}
impl<P: PortOps> Drop for Handle<P> {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

impl Opening {
    fn finish(self, endpoint: &Endpoint, sink: Option<Sink>) -> Result<Handle<Port>> {
        match self {
            Self::Input(p) => {
                let owner = p._owner.clone();
                Handle::attach(&owner, Port::Input(p.finish()?), endpoint, sink)
            }
            Self::Output(p) => {
                let owner = p._owner.clone();
                Handle::attach(&owner, Port::Output(p.finish()?), endpoint, sink)
            }
        }
    }
}
