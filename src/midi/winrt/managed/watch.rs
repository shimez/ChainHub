use super::*;
use windows::{
    Devices::{
        Bluetooth::{BluetoothAddressType, BluetoothConnectionStatus, BluetoothLEDevice as Le},
        Enumeration::{DeviceInformationUpdate, DeviceWatcher},
    },
    Foundation::IPropertyValue,
    core::{IInspectable, Interface},
};
use windows_collections::IIterable;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Source {
    Midi(Direction),
    Bluetooth,
}
use Source::*;
pub(super) const SOURCES: [Source; 3] = [Midi(Input), Midi(Output), Bluetooth];
#[derive(Default, PartialEq, Eq, Debug)]
pub(super) enum Recovery {
    #[default]
    Available,
    Retryable,
    Unconfirmed,
}
#[derive(Default)]
pub(super) struct Lane {
    pub names: HashMap<String, String>,
    // A request borrows the same native owner as continuous monitoring.
    pub requested: bool,
    pub suspended: Option<Fault>,
    pub running: bool,
    pub draining: bool,
    // Unlike a live manual lease, a search ticket survives a clean teardown.
    pub discovery: u64,
    pub recovery: Recovery,
    pub epoch: u64,
    pub revision: u64,
    pub selection: u64,
    monitor: u64,
    active: HashMap<String, u64>,
    pub complete: bool,
    pub stopped: bool,
    pub dirty: bool,
    // A verification scan alone does not interrupt an established connection.
    pub uncertain: bool,
    pub fault: Option<Fault>,
    pub rows: Vec<Row>,
}
impl Lane {
    pub fn request(&mut self) {
        self.revision += 1;
        self.dirty = true
    }
    pub fn usable(&self) -> bool {
        self.complete && !self.stopped && !self.dirty && self.fault.is_none()
    }
}
#[derive(Default)]
pub(super) struct Inventory {
    pub lanes: [Lane; 3],
    pub devices: Vec<Aep>,
}
impl Inventory {
    pub fn get(&self, src: Source) -> &Lane {
        &self.lanes[src.index()]
    }
    pub fn lane(&self, d: Direction) -> &Lane {
        self.get(Midi(d))
    }
    pub fn refresh(&mut self) {
        for lane in &mut self.lanes {
            lane.request()
        }
    }
    pub fn check(&self, key: &Key) -> Option<Match> {
        let lane = self.lane(key.direction);
        if !lane.usable() || key.ble() && !self.get(Bluetooth).usable() {
            return None;
        }
        Some(assess(key, &lane.rows, &self.devices))
    }
}
impl Source {
    pub fn index(self) -> usize {
        match self {
            Midi(Input) => 0,
            Midi(Output) => 1,
            Bluetooth => 2,
        }
    }
    pub fn needed(self, state: &State) -> bool {
        let lane = state.inventory.get(self);
        state.exit.is_none()
            && (lane.requested || lane.suspended.is_none() && self.registered(state))
    }
    pub fn registered(self, state: &State) -> bool {
        state.regs.iter().any(|r| match self {
            Midi(d) => r.key.direction == d,
            Bluetooth => r.key.ble(),
        })
    }
}
pub(super) enum Event {
    Change,
    Identity(String),
    Status(u64, String),
    Removed(String),
    Complete,
    Stopped,
}
pub(super) enum Snapshot {
    Ports(Vec<Row>),
    BluetoothDevices(Vec<Aep>),
}
impl State {
    // A later snapshot can supply metadata unavailable at selection time.
    // Quiesce only the affected routes; never promote a manual registration.
    pub fn refresh_cycles(&mut self) {
        use crate::midi::thru::{Endpoint, cycles_for};
        let mut endpoints = HashMap::new();
        for r in &self.regs {
            let mut rows = self
                .inventory
                .lane(r.key.direction)
                .rows
                .iter()
                .filter(|row| row.key.id == r.key.id && row.key.direction == r.key.direction);
            let Some(row) = rows.next() else { continue };
            if rows.next().is_none()
                && let Proof::Loop { pair, a } = row.key.proof
            {
                endpoints.insert(
                    r.id,
                    Endpoint {
                        pair: pair.to_string(),
                        side_a: a,
                    },
                );
            }
        }
        self.cycles = cycles_for(&self.settings, |_, d| endpoints.get(&d.id));
        if !self.cycles.is_empty() {
            let paused = self
                .leases
                .values()
                .filter(|l| self.cycles.contains_key(&l.reg.id))
                .map(|l| l.stamp.serial)
                .collect::<Vec<_>>();
            for l in self.leases.values_mut() {
                l.fifo
                    .retain(|j| !j.source().is_some_and(|n| paused.contains(&n)));
            }
        }
    }
    // Keep a subscription across ordinary refreshes. Retirement and
    // invalidation share the same lock; there is never a live MIDI generation
    // that relies on a token we have already stopped listening to.
    pub fn reconcile_monitors(&mut self, devices: &[Aep]) -> Vec<(String, u64)> {
        let wanted = devices
            .iter()
            .filter(|d| {
                d.connected
                    && self.regs.iter().any(|r| {
                        matches!(&r.key.proof,Proof::Ble{aep,..} if *aep==d.id)
                            && assess(&r.key, &self.inventory.lane(r.key.direction).rows, devices)
                                == Match::Available
                    })
            })
            .map(|d| d.id.clone())
            .collect::<Vec<_>>();
        let lane = &mut self.inventory.lanes[Bluetooth.index()];
        let retired = lane
            .active
            .keys()
            .filter(|id| !wanted.contains(id))
            .cloned()
            .collect::<Vec<_>>();
        for id in &retired {
            lane.active.remove(id);
        }
        let mut plan = vec![];
        for id in wanted {
            let serial = *lane.active.entry(id.clone()).or_insert_with(|| {
                lane.monitor += 1;
                lane.monitor
            });
            plan.push((id, serial));
        }
        for id in retired {
            self.invalidate_ble(&id)
        }
        plan
    }
    fn invalidate_ble(&mut self, id: &str) {
        let targets = self
            .leases
            .iter()
            .filter_map(|(&s, l)| {
                matches!(&l.reg.key.proof,Proof::Ble{aep,..} if aep==id).then_some(s)
            })
            .collect::<Vec<_>>();
        for s in targets {
            self.invalidate(s)
        }
    }
    // Called only after native thread exit (or failed spawn). An unexpected
    // Stopped event alone is never proof that callbacks were released.
    pub fn watch_finished(&mut self, src: Source, result: Result<()>) {
        let lane = &mut self.inventory.lanes[src.index()];
        lane.running = false;
        lane.draining = false;
        if result.is_err() {
            lane.discovery += 1;
        }
        lane.complete = false;
        lane.uncertain = true;
        lane.stopped = true;
        lane.fault = result.err().or(lane.suspended.take());
        lane.recovery = match lane.fault {
            None => Recovery::Available,
            Some(f)
                if matches!(f.stage, Stage::Close | Stage::Revoke)
                    || f.reason == Reason::Callback =>
            {
                Recovery::Unconfirmed
            }
            Some(_) => Recovery::Retryable,
        };
    }
    pub fn retry_watch(&mut self, src: Source) -> bool {
        if !src.needed(self) {
            return false;
        }
        let lane = &mut self.inventory.lanes[src.index()];
        if lane.recovery != Recovery::Retryable {
            return false;
        }
        lane.recovery = Recovery::Available;
        true
    }
    pub fn restart(&mut self, src: Source) -> u64 {
        let lane = &mut self.inventory.lanes[src.index()];
        lane.epoch += 1;
        lane.active.clear();
        lane.selection += 1;
        lane.stopped = false;
        lane.complete = false;
        lane.uncertain = true;
        lane.request();
        lane.epoch
    }
    pub fn signal(&mut self, src: Source, epoch: u64, event: Event) {
        let lane = &mut self.inventory.lanes[src.index()];
        if lane.epoch != epoch || lane.stopped || self.exit.is_some() {
            return;
        }
        let event = match event {
            Event::Status(serial, id) if lane.active.get(&id) == Some(&serial) => {
                Event::Removed(id)
            }
            Event::Status(..) => return,
            other => other,
        };
        if lane.complete && !(lane.draining && matches!(event, Event::Stopped))
            || matches!(event, Event::Removed(_))
        {
            lane.discovery += 1;
        }
        lane.selection += 1;
        lane.request();
        lane.uncertain = true;
        if let Midi(d) = src {
            for l in self.leases.values().filter(|l| {
                !l.invalid
                    && l.phase == Phase::Ready
                    && l.reg.key.direction == d
                    && matches!(l.reg.key.proof, Proof::UsbGroup(_))
            }) {
                // Zero is never an applied generation. Keep the reader alive
                // but reject callbacks arriving during uncertain enumeration.
                l.gate.publish(Some(0));
            }
        }
        match event {
            Event::Complete => lane.complete = true,
            Event::Change => return,
            Event::Stopped => {
                lane.stopped = true;
                lane.fault = Some(Stage::Enumerate.fault(Reason::Disconnected))
            }
            Event::Removed(ref id) | Event::Identity(ref id) => {
                lane.active.retain(|key, _| !key.eq_ignore_ascii_case(id));
            }
            Event::Status(..) => unreachable!(),
        }
        if matches!(event, Event::Complete) {
            return;
        }
        let affected = self
            .leases
            .iter()
            .filter_map(|(&s, l)| {
                let id = match (&l.reg.key.proof, src) {
                    (Proof::Ble { aep, .. }, Bluetooth) => aep,
                    (_, Midi(d)) if d == l.reg.key.direction => &l.reg.key.id,
                    _ => return None,
                };
                let ump = matches!((&l.reg.key.proof,&event),
                    (Proof::UsbGroup(g),Event::Removed(v)|Event::Identity(v)) if g.ump.eq_ignore_ascii_case(v));
                match &event {
                    Event::Identity(v) => (ump || (matches!(l.reg.key.proof,Proof::UsbGroup(_)) && v.eq_ignore_ascii_case(id))).then_some(s),
                    Event::Removed(v) if !ump && !v.eq_ignore_ascii_case(id)=>None,
                    _=>Some(s)
                }
            })
            .collect::<Vec<_>>();
        for s in affected {
            self.invalidate(s)
        }
    }
    pub fn publish(&mut self, src: Source, epoch: u64, revision: u64, result: Result<Snapshot>) {
        let lane = &mut self.inventory.lanes[src.index()];
        if !lane.complete
            || lane.stopped
            || epoch != lane.epoch
            || revision != lane.revision
            || self.exit.is_some()
        {
            return;
        }
        lane.dirty = false;
        lane.fault = result.as_ref().err().copied();
        match result {
            Err(_) => {
                lane.discovery += 1;
                lane.uncertain = true;
                if let Midi(d) = src {
                    let stale: Vec<_> = self
                        .leases
                        .iter()
                        .filter_map(|(&n, l)| {
                            (l.reg.key.direction == d
                                && matches!(l.reg.key.proof, Proof::UsbGroup(_)))
                            .then_some(n)
                        })
                        .collect();
                    for n in stale {
                        self.invalidate(n)
                    }
                }
                return;
            } // a failed query is not an empty snapshot
            Ok(Snapshot::Ports(rows)) => {
                lane.uncertain = false;
                let changed = rows.len() != lane.rows.len()
                    || rows.iter().any(|r| {
                        !lane
                            .rows
                            .iter()
                            .any(|p| p.key == r.key && p.container == r.container && p.usb == r.usb)
                    });
                lane.rows = rows;
                if changed {
                    lane.discovery += 1;
                    lane.selection += 1;
                    self.refresh_cycles();
                    if Bluetooth.needed(self) {
                        self.inventory.lanes[Bluetooth.index()].request()
                    }
                }
            }
            Ok(Snapshot::BluetoothDevices(devices)) => {
                if devices.len() != self.inventory.devices.len()
                    || devices.iter().any(|a| {
                        !self.inventory.devices.iter().any(|b| {
                            a.id == b.id
                                && a.container == b.container
                                && a.address == b.address
                                && a.kind == b.kind
                                && a.connected == b.connected
                                && a.paired == b.paired
                        })
                    })
                {
                    lane.discovery += 1;
                }
                self.inventory.devices = devices
            }
        }
        let stale = self
            .leases
            .iter()
            .filter_map(|(&s, l)| {
                self.inventory
                    .check(&l.reg.key)
                    .is_some_and(|m| m != Match::Available)
                    .then_some(s)
            })
            .collect::<Vec<_>>();
        for s in stale {
            self.invalidate(s)
        }
        if let Midi(d) = src {
            for l in self.leases.values().filter(|l| {
                !l.invalid
                    && l.phase == Phase::Ready
                    && l.reg.key.direction == d
                    && matches!(l.reg.key.proof, Proof::UsbGroup(_))
            }) {
                l.gate.publish(Some(l.stamp.config));
            }
        }
    }
}

const CONTAINER: &str = "System.Devices.ContainerId";
const INSTANCE: &str = "System.Devices.DeviceInstanceId";
const MIDI_PROPERTIES: [&str; 5] = [
    CONTAINER,
    INSTANCE,
    "{3F114A6A-11FA-4BD0-9D2C-6B7780CD80AD} 18",
    "{3F114A6A-11FA-4BD0-9D2C-6B7780CD80AD} 52",
    "{3F114A6A-11FA-4BD0-9D2C-6B7780CD80AD} 1",
];
const AEP: [&str; 5] = [
    "System.Devices.Aep.ContainerId",
    "System.Devices.Aep.DeviceAddress",
    "System.Devices.Aep.Bluetooth.Le.AddressType",
    "System.Devices.Aep.IsPaired",
    "System.Devices.Aep.IsConnected",
];
fn properties(src: Source) -> IIterable<HSTRING> {
    let names: &[&str] = match src {
        Bluetooth => &AEP,
        _ => &MIDI_PROPERTIES,
    };
    names
        .iter()
        .map(|s| HSTRING::from(*s))
        .collect::<Vec<_>>()
        .into()
}
fn value(d: &DeviceInformation, k: &str) -> Option<IPropertyValue> {
    d.Properties()
        .ok()?
        .Lookup(&HSTRING::from(k))
        .ok()?
        .cast()
        .ok()
}
fn updated(src: Source, update: windows::core::Result<&DeviceInformationUpdate>) -> Event {
    let Ok(update) = update else {
        return Event::Stopped;
    };
    if src != Bluetooth {
        if let Ok(props) = update.Properties()
            && MIDI_PROPERTIES
                .iter()
                .any(|k| props.HasKey(&HSTRING::from(*k)).unwrap_or(true))
        {
            return update
                .Id()
                .ok()
                .and_then(|id| text(&id))
                .map_or(Event::Stopped, Event::Identity);
        }
        return Event::Change;
    }
    // Latch an explicit disconnect or unpair before the next connected
    // snapshot can mask it. Missing properties mean "not updated".
    if let Ok(props) = update.Properties() {
        for key in &AEP[3..] {
            if props
                .Lookup(&HSTRING::from(*key))
                .and_then(|v| v.cast::<IPropertyValue>())
                .and_then(|v| v.GetBoolean())
                == Ok(false)
            {
                return update
                    .Id()
                    .ok()
                    .and_then(|v| text(&v))
                    .map_or(Event::Stopped, Event::Removed);
            }
        }
    }
    Event::Change
}
fn guid(d: &DeviceInformation, k: &str) -> Option<Uuid> {
    let id = Uuid::from_u128(value(d, k)?.GetGuid().ok()?.to_u128());
    (!id.is_nil()).then_some(id)
}
fn text(s: &HSTRING) -> Option<String> {
    String::from_utf16(s)
        .ok()
        .filter(|s| !s.trim().is_empty() && !s.contains('\0'))
}
fn aep(d: &DeviceInformation, id: String) -> Option<Aep> {
    let prop = |i| value(d, AEP[i]);
    let hex = text(&prop(1)?.GetString().ok()?)?.replace([':', '-'], "");
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let kind = match prop(2).and_then(|v| {
        v.GetUInt32()
            .or_else(|_| v.GetUInt16().map(u32::from))
            .or_else(|_| v.GetUInt8().map(u32::from))
            .ok()
    }) {
        Some(0) => AddressType::Public,
        Some(1) => AddressType::Random,
        _ => AddressType::Unknown,
    };
    Some(Aep {
        id,
        container: guid(d, AEP[0])?,
        address: u64::from_str_radix(&hex, 16).ok()?,
        kind,
        paired: prop(3)?.GetBoolean().ok()?,
        connected: prop(4)?.GetBoolean().ok()?,
    })
}
struct Monitor(Le, Option<i64>, bool);
// Shared by WinRT and controlled subscription tests. Never install a
// replacement until every obsolete subscription has been released.
pub(super) fn sync_monitors<T>(
    monitors: &mut HashMap<u64, T>,
    plan: &[(String, u64)],
    mut close: impl FnMut(&mut T) -> Result<()>,
    mut subscribe: impl FnMut(&str, u64) -> Result<T>,
) -> Result<()> {
    let obsolete = monitors
        .keys()
        .filter(|k| !plan.iter().any(|(_, v)| v == *k))
        .copied()
        .collect::<Vec<_>>();
    for k in obsolete {
        close(&mut monitors.remove(&k).unwrap())?;
    }
    for (id, serial) in plan {
        if let std::collections::hash_map::Entry::Vacant(entry) = monitors.entry(*serial) {
            entry.insert(subscribe(id, *serial)?);
        }
    }
    Ok(())
}
impl Monitor {
    fn close(&mut self) -> Result<()> {
        self.2 = true;
        let revoke = self
            .1
            .take()
            .map(|t| self.0.RemoveConnectionStatusChanged(t))
            .transpose();
        Stage::Close.api(self.0.Close())?;
        Stage::Revoke.api(revoke).map(|_| ())
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        if !self.2 {
            let _ = self.close();
        }
    }
}
struct Watch {
    src: Source,
    epoch: u64,
    selector: HSTRING,
    watcher: DeviceWatcher,
    tokens: [Option<i64>; 5],
    monitors: HashMap<u64, Monitor>,
    shared: Arc<Shared>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.tokens.iter().any(Option::is_some) {
            let _ = self.stop();
        }
    }
}
impl Watch {
    fn clear_monitors(&mut self) -> Result<()> {
        let mut result = Ok(());
        for (_, mut monitor) in self.monitors.drain() {
            result = result.and(monitor.close())
        }
        result
    }
    fn stop(&mut self) -> Result<()> {
        let mut result = self.clear_monitors();
        let w = &self.watcher;
        let status = Stage::Revoke.api(w.Status());
        if status.as_ref().is_ok_and(|&s| {
            matches!(
                s,
                windows::Devices::Enumeration::DeviceWatcherStatus::Started
                    | windows::Devices::Enumeration::DeviceWatcherStatus::EnumerationCompleted
            )
        }) {
            result = result.and(Stage::Revoke.api(w.Stop()));
        }
        result = result.and(status.map(|_| ()));
        for (t, remove) in std::mem::take(&mut self.tokens).into_iter().zip([
            DeviceWatcher::RemoveAdded,
            DeviceWatcher::RemoveUpdated,
            DeviceWatcher::RemoveRemoved,
            DeviceWatcher::RemoveEnumerationCompleted,
            DeviceWatcher::RemoveStopped,
        ]) {
            if let Some(t) = t {
                result = result.and(Stage::Revoke.api(remove(w, t)));
            }
        }
        result
    }
    fn create(shared: Arc<Shared>, src: Source, epoch: u64) -> windows::core::Result<Self> {
        let selector = factories::selector(match src {
            Midi(d) => Some(d),
            Bluetooth => None,
        })?;
        // Include UMP transport updates in the existing watcher, but keep
        // enumeration/open strictly on the original MIDI 1.0 selector.
        let filter = if src == Bluetooth {
            selector.clone()
        } else {
            let selector = selector.to_string_lossy();
            HSTRING::from(format!(
                "({selector}) OR System.Devices.InterfaceClassGuid:=\"{{E7CCE071-3C03-423F-88D3-F1045D02552B}}\" OR System.Devices.InterfaceClassGuid:=\"{{AE174174-6396-4DEE-AC9E-1E9C6F403230}}\" OR System.Devices.InterfaceClassGuid:=\"{{3705DC2B-17A7-4452-98CE-BF12C6F48A0B}}\""
            ))
        };
        let watcher = factories::watcher(&filter, properties(src), src == Bluetooth)?;
        Ok(Self {
            src,
            epoch,
            selector,
            watcher,
            tokens: [None; 5],
            monitors: HashMap::new(),
            shared,
        })
    }
    fn install(&mut self) -> windows::core::Result<()> {
        let this = self;
        let (src, epoch) = (this.src, this.epoch);
        let w = &this.watcher;
        macro_rules! handler {
            ($ty:ty,$args:ident,$event:expr) => {{
                let weak = Arc::downgrade(&this.shared);
                TypedEventHandler::<DeviceWatcher, $ty>::new(move |_, $args| {
                    guarded(|| {
                        let event = $event;
                        if let Some(h) = weak.upgrade() {
                            h.edit(|s, _| s.signal(src, epoch, event))
                        }
                    })
                })
            }};
        }
        this.tokens[0] = Some(w.Added(&handler!(DeviceInformation, _a, Event::Change))?);
        this.tokens[1] =
            Some(w.Updated(&handler!(DeviceInformationUpdate, a, updated(src, a.ok())))?);
        this.tokens[2] = Some(w.Removed(&handler!(
                DeviceInformationUpdate,
                a,
                a.ok()
                    .and_then(|d| d.Id())
                    .ok()
                    .and_then(|s| text(&s))
                    .map_or(Event::Stopped, Event::Removed)
            ))?);
        this.tokens[3] =
            Some(w.EnumerationCompleted(&handler!(IInspectable, _a, Event::Complete))?);
        this.tokens[4] = Some(w.Stopped(&handler!(IInspectable, _a, Event::Stopped))?);
        w.Start()?;
        Ok(())
    }
    fn scan(&mut self, owner: &Rc<Apartment>, revision: u64) -> Result<Snapshot> {
        let api = Stage::Enumerate;
        let op = factories::find(&self.selector, properties(self.src), self.src == Bluetooth);
        let list = Pending::start(owner, api, op)?.finish()?;
        let mut rows = vec![];
        let mut names = HashMap::new();
        let mut devices = vec![];
        for i in 0..api.api(list.Size())? {
            let d = api.api(list.GetAt(i))?;
            let id = text(&api.api(d.Id())?).ok_or(api.fault(Reason::Data))?;
            match self.src {
                Midi(dir) if api.api(d.IsEnabled())? => {
                    if let Some(name) = d.Name().ok().and_then(|v| text(&v)) {
                        names.insert(id.clone(), name);
                    }
                    let instance = value(&d, INSTANCE).and_then(|v| text(&v.GetString().ok()?));
                    rows.push(describe(dir, id, instance, guid(&d, CONTAINER)));
                }
                Midi(_) => (),
                Bluetooth => devices.push(aep(&d, id).ok_or(api.fault(Reason::Data))?),
            }
        }
        if self.src != Bluetooth {
            self.shared.edit(|s, _| {
                let lane = &mut s.inventory.lanes[self.src.index()];
                if lane.epoch == self.epoch && !lane.stopped && lane.revision == revision {
                    lane.names = names;
                }
            });
            return Ok(Snapshot::Ports(rows));
        }
        let plan = self
            .shared
            .edit(|s, _| {
                let lane = s.inventory.get(Bluetooth);
                (lane.epoch == self.epoch
                    && !lane.stopped
                    && revision == lane.revision
                    && s.exit.is_none())
                .then(|| s.reconcile_monitors(&devices))
            })
            .ok_or(api.fault(Reason::Cancelled))?;
        sync_monitors(
            &mut self.monitors,
            &plan,
            Monitor::close,
            |id, monitor_generation| {
                let le =
                    Pending::start(owner, api, factories::monitor(&HSTRING::from(id)))?.finish()?;
                let mut monitor = Monitor(le, None, false);
                let le = &monitor.0;
                let weak = Arc::downgrade(&self.shared);
                let epoch = self.epoch;
                let id = id.to_owned();
                let token =
                    api.api(le.ConnectionStatusChanged(
                        &TypedEventHandler::<Le, IInspectable>::new(move |_, _| {
                            guarded(|| {
                                // Even a rapid disconnect/reconnect invalidates the old owner.
                                if let Some(h) = weak.upgrade() {
                                    h.edit(|s, _| {
                                        s.signal(
                                            Bluetooth,
                                            epoch,
                                            Event::Status(monitor_generation, id.clone()),
                                        )
                                    })
                                }
                            })
                        }),
                    ));
                match token {
                    Ok(t) => monitor.1 = Some(t),
                    Err(f) => {
                        monitor.close()?;
                        return Err(f);
                    }
                }
                Ok(monitor)
            },
        )?;
        for (id, monitor_generation) in plan {
            let d = devices.iter().find(|d| d.id == id).unwrap();
            let le = &self.monitors[&monitor_generation].0;
            if api.api(le.DeviceId())? != d.id.as_str()
                || api.api(le.BluetoothAddress())? != d.address
                || api.api(le.BluetoothAddressType())? != BluetoothAddressType::Public
                || api.api(le.ConnectionStatus())? != BluetoothConnectionStatus::Connected
            {
                self.shared.edit(|s, _| {
                    s.inventory.lanes[Bluetooth.index()].active.remove(&d.id);
                    s.invalidate_ble(&d.id)
                });
                return Err(api.fault(Reason::Mismatch));
            }
        }
        Ok(Snapshot::BluetoothDevices(devices))
    }
}

// One owner per source. Wait for enumeration completion and coalesce rescans.
pub(super) fn run(h: Arc<Shared>, src: Source, epoch: u64) -> Result<()> {
    let owner = Apartment::enter()?;
    let mut w = Stage::Enumerate.api(Watch::create(h.clone(), src, epoch))?;
    if let Err(f) = Stage::Enumerate.api(w.install()) {
        w.stop()?;
        return Err(f);
    }
    loop {
        let mut state = h.state.lock().unwrap();
        let revision = loop {
            let lane = state.inventory.get(src);
            if !src.needed(&state) || lane.epoch != epoch || lane.stopped {
                let abnormal = lane.stopped && src.needed(&state);
                drop(state);
                w.stop()?;
                return if abnormal {
                    Err(Stage::Enumerate.fault(Reason::Disconnected))
                } else {
                    Ok(())
                };
            }
            if lane.complete && lane.dirty {
                break lane.revision;
            }
            state = h.wake.wait(state).unwrap();
        };
        drop(state);
        let result = w.scan(&owner, revision);
        if let Err(f) = result
            && matches!(f.stage, Stage::Close | Stage::Revoke)
        {
            return Err(f);
        }
        h.edit(|s, _| s.publish(src, epoch, revision, result));
    }
}
