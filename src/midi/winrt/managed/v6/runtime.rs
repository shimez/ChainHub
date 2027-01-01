//! Product bridge. Disk and discovery waits stay on configuration/HTTP workers.
//! Only the core commits a prepared generation, after successful OSC rebind.
use super::super::{
    Stamp,
    queue::{Outcome as ResultCode, Ticket},
    supervisor,
};
use super::*;
use crate::midi::{Outcome, Request, Router, Short, Step, short_len};
use chainhub::{
    config::{ValidatedConfig, midi::Route},
    startup::{ApplyError, Edit},
};
use tokio::sync::Notify;
#[cfg(test)]
mod product_tests;
#[cfg(test)]
mod simulation;
#[cfg(test)]
pub(crate) use simulation::Gates;
#[cfg(test)]
pub(crate) use simulation::simulated_io;

struct Prepared {
    check_loopback: bool,
    model: Model,
    picks: Selections,
    regs: Vec<Registration>,
    _demand: discovery::Scope,
}
pub(crate) struct Midi {
    pub(super) h: Arc<Shared>,
    pub(super) management: loopback::Control,
    pub wake: Arc<Notify>,
    pub completed: Arc<Notify>,
    pub(super) editor: Mutex<Editor>,
    next: Mutex<Option<Prepared>>,
    saved: Mutex<Option<(String, Value)>>,
}
pub(crate) struct Receipt {
    request: Request,
    ticket: Ticket,
    h: Arc<Shared>,
}
impl Receipt {
    pub fn wait_until(&self, end: Instant) {
        let mut state = self.h.state.lock().unwrap();
        while self.ticket.result.get().is_none() {
            let until = end.min(self.deadline());
            let now = Instant::now();
            let left = until.saturating_duration_since(now);
            if left.is_zero() {
                break;
            }
            state = self.h.wake.wait_timeout(state, left).unwrap().0;
            #[cfg(test)]
            crate::engine::PAIR_WAITS.with(|w| w.borrow_mut().push((now, left, Instant::now())));
        }
    }
    pub fn sent_at(&self) -> Option<Instant> {
        (self.result() == Some(Outcome::Success))
            .then(|| *self.ticket.progress.sent_at.get().unwrap())
    }
    pub fn release(&self, id: u64, word: u32) -> Result<Self, &'static str> {
        let request = Request { id, ..self.request };
        let msg = Short::from_bytes(&word.to_le_bytes()[..3]).ok_or("Invalid Note Off")?;
        self.h.edit(|s, t| {
            if s.release_until.is_some_and(|end| t >= end) {
                return Err("release deadline");
            }
            if !s.settings.enabled
                || s.exit.is_some()
                || s.config != request.generation
                || s.output(request.output) != Some(self.ticket.output)
                || !self.ticket.continues(s, Some(request.execution))
            {
                return Err("MIDI connection changed");
            }
            let ticket = s
                .enqueue_action(self.ticket.output, request.execution, msg, t, true)
                .ok_or(Midi::QUEUE_FULL)?;
            Ok(Self {
                request,
                ticket,
                h: self.h.clone(),
            })
        })
    }
    pub fn started(&self) -> bool {
        self.ticket.progress.started.get().is_some()
    }
    pub fn deadline(&self) -> Instant {
        self.h.start + self.ticket.deadline
    }
    pub fn connection(&self) -> u64 {
        self.ticket.output.connection
    }
    pub fn key(&self) -> Request {
        self.request
    }
    pub fn result(&self) -> Option<Outcome> {
        if self.ticket.result.get().is_none() && Instant::now() >= self.deadline() {
            self.h.edit(|_, _| ());
        }
        Some(match *self.ticket.result.get()? {
            ResultCode::Sent => Outcome::Success,
            ResultCode::Stopped => Outcome::Cancelled,
            ResultCode::Failed => Outcome::Failed(
                self.ticket
                    .progress
                    .detail
                    .get()
                    .copied()
                    .flatten()
                    .unwrap_or_default(),
            ),
            ResultCode::Unknown => Outcome::Unknown,
            ResultCode::Unsent if self.ticket.progress.detail.get() == Some(&None) => {
                Outcome::Expired
            }
            ResultCode::Unsent => Outcome::Disconnected,
        })
    }
    pub fn cancel(&self) -> Outcome {
        self.h
            .edit(|s, t| s.stop_origin(Some(self.ticket.origin), t));
        self.result().unwrap_or(Outcome::Cancelled)
    }
}
fn convert(e: Error) -> ApplyError {
    match e {
        Error::Config(c) => ApplyError::Invalid(c),
        Error::Conflict => ApplyError::Conflict,
        Error::Busy => ApplyError::Busy,
        Error::Selection => ApplyError::Selection,
        Error::Request => ApplyError::Request,
        Error::Invalid => ApplyError::Invalid(ConfigError {
            detail: Some(Box::new(json!({"code":"midi.registration"}))),
            path: "midi".into(),
            reason: "MIDI 登録を確認してください".into(),
            related_triggers: vec![],
        }),
        _ => ApplyError::Prepare(io::Error::other("設定の読込・退避・保存に失敗しました")),
    }
}
impl Midi {
    pub fn management_changing(&self) -> bool {
        self.management.changing()
    }
    pub fn admission(&self) -> crate::inputs::Admission {
        self.h.admission.clone()
    }
    pub fn new() -> Arc<Self> {
        let h = Shared::new();
        let (wake, completed) = h.edit(|s, _| {
            s.live = true;
            (s.wake.clone(), s.completed.clone())
        });
        let editor = Editor {
            manager: h.clone(),
            folder: PathBuf::new(),
            generation: 0,
            active: Model {
                raw: RawConfig::default(),
                bindings: HashMap::new(),
                legacy: false,
            },
            salt: Uuid::new_v4(),
            search: Search::default(),
            pending: None,
            inject: Inject::None,
            #[cfg(test)]
            names: HashMap::new(),
        };
        Arc::new(Self {
            h,
            management: Default::default(),
            wake,
            completed,
            editor: Mutex::new(editor),
            next: Mutex::new(None),
            saved: Mutex::default(),
        })
    }
    pub fn diagnostics(&self, tx: tokio::sync::mpsc::Sender<String>) {
        self.h.edit(|s, _| s.diagnostics = Some(tx))
    }
    pub fn diagnose(&self, message: String, detail: Value) {
        self.h.edit(|s, _| {
            s.last_error = Some(message);
            s.last_detail = Some(detail)
        })
    }
    pub const QUEUE_FULL: &'static str = "送信キュー満杯";
    pub fn submit(&self, request: Request, word: u32) -> Result<Receipt, &'static str> {
        let bytes = word.to_le_bytes();
        let len = short_len(bytes[0]).ok_or("不正なMIDIメッセージ")?;
        let msg = Short::from_bytes(&bytes[..len as usize]).ok_or("不正なMIDIデータ")?;
        self.h.edit(|s, t| {
            if request.generation != s.config
                || s.exit.is_some()
                || !s.settings.enabled
                || s.switching
            {
                s.drops.action += 1;
                return Err("MIDI無効または設定切替中");
            }
            let Some(stamp) = s.output(request.output) else {
                s.drops.action += 1;
                return Err("出力が未接続です");
            };
            let ticket = s
                .action(stamp, request.execution, msg, t)
                .ok_or(Self::QUEUE_FULL)?;
            Ok(Receipt {
                ticket,
                request,
                h: self.h.clone(),
            })
        })
    }
    pub fn current(&self, r: &Receipt) -> bool {
        self.h.edit(|s, _| {
            s.config == r.request.generation && r.ticket.continues(s, Some(r.request.execution))
        })
    }
    #[cfg(test)]
    pub fn step(&self, generation: u64) -> Step {
        self.step_source(generation).0
    }
    pub fn learned_input_current(
        &self,
        generation: u64,
        port: Uuid,
        serial: u64,
        connection: u64,
    ) -> bool {
        let s = self.h.state.lock().unwrap();
        s.config == generation
            && s.settings.enabled
            && s.leases.get(&serial).is_some_and(|l| {
                l.reg.key.direction == Input
                    && l.reg.id == port
                    && l.stamp.config == generation
                    && l.stamp.connection == connection
                    && s.current(l.stamp)
            })
    }
    pub fn input_current(&self, generation: u64, serial: u64) -> bool {
        let s = self.h.state.lock().unwrap();
        s.config == generation
            && s.settings.enabled
            && s.leases.get(&serial).is_some_and(|l| {
                l.reg.key.direction == Input && l.stamp.config == generation && s.current(l.stamp)
            })
    }
    #[cfg(test)]
    pub fn step_source(&self, generation: u64) -> (Step, Option<u64>) {
        let (step, source, _) = self.step_observed(generation);
        (step, source)
    }
    pub fn step_observed(
        &self,
        generation: u64,
    ) -> (Step, Option<u64>, Option<crate::inputs::history::Arrival>) {
        let mut s = self.h.state.lock().unwrap();
        if s.config != generation {
            return (Step::Idle, None, None);
        }
        let State {
            router,
            leases,
            inventory,
            ..
        } = &mut *s;
        let mut source = None;
        let step = router.as_mut().map_or(Step::Idle, |r| {
            r.step(|n| {
                source = Some(n as u64);
                leases.get(&(n as u64)).is_some_and(|l| {
                    !l.invalid
                        && l.phase == Phase::Ready
                        && l.stamp.config == generation
                        && (!matches!(l.reg.key.proof, Proof::UsbGroup(_))
                            || !inventory.lane(Input).uncertain)
                })
            })
        });
        (
            step,
            source,
            router.as_ref().and_then(Router::current_input),
        )
    }
    pub fn release_window(&self, end: Instant) {
        self.h.edit(|s, t| {
            s.switching = true;
            s.release_until = Some(end.saturating_duration_since(self.h.start));
            s.stop_origin(None, t);
        });
    }
    pub fn pause(&self) {
        self.h.edit(|s, _| {
            s.switching = false;
            s.release_until = None;
            s.router = None;
            s.settings.enabled = false;
            for l in s.leases.values_mut() {
                l.invalidate()
            }
            s.regs.clear();
        })
    }
    pub async fn shutdown(&self, deadline: Instant) -> bool {
        self.management.cancel();
        self.discard();
        self.h.edit(|s, t| {
            let normal = s.shutdown(t);
            s.exit = Some(normal.min(deadline.saturating_duration_since(self.h.start)));
        });
        let h = self.h.clone();
        let done = tokio::task::spawn_blocking(move || {
            let (s, _) = h
                .wake
                .wait_timeout_while(
                    h.state.lock().unwrap(),
                    deadline.saturating_duration_since(Instant::now()),
                    |s| s.supervised,
                )
                .unwrap();
            !s.supervised
                && s.leases.is_empty()
                && s.inventory
                    .lanes
                    .iter()
                    .all(|l| !l.running && l.recovery != super::super::watch::Recovery::Unconfirmed)
        });
        let released = matches!(
            tokio::time::timeout_at(deadline.into(), done).await,
            Ok(Ok(true))
        );
        while self.management.running() && Instant::now() < deadline {
            tokio::time::sleep_until(
                (Instant::now() + Duration::from_millis(10))
                    .min(deadline)
                    .into(),
            )
            .await;
        }
        released && !self.management.running()
    }
    pub fn snapshot(&self) -> Value {
        self.editor.try_lock().map(|e|e.midi_status()).unwrap_or_else(|_|self.h.edit(|s,_|json!({"devices":[],"busy":true,"generation":s.config,"owners":s.leases.len(),"watchers":s.inventory.lanes.iter().filter(|l|l.running).count()})))
    }
    #[cfg(test)]
    pub fn inspect(&self, path: &str, body: &[u8], start: Instant) -> (u16, Value) {
        self.inspect_for(path, body, start, Capability::Legacy)
    }
    pub fn inspect_for(
        &self,
        path: &str,
        body: &[u8],
        start: Instant,
        cap: Capability,
    ) -> (u16, Value) {
        let work = || {
            let mut e = self.editor.try_lock().map_err(|_| Error::Busy)?;
            if e.folder.as_os_str().is_empty() || self.next.lock().unwrap().is_some() {
                return Err(Error::Busy);
            }
            if path == "config" {
                let mut view = match e.view_for(cap) {
                    Ok(v) => v,
                    Err(Error::Request) => return Err(Error::Request),
                    Err(_) => {
                        let data = fs::read(e.folder.join("config.json"))?;
                        let rev = startup::revision(&data)?;
                        let (reason, detail) = match Model::disk(&data) {
                            Err(Error::Config(c)) if c.obsolete() => (
                                format!("{}: 廃止された設定です", c.path),
                                json!({"code":"disk.obsolete","args":{"path":c.path}}),
                            ),
                            _ => (
                                "設定ファイルを読み込めません".into(),
                                json!({"code":"disk.read"}),
                            ),
                        };
                        json!({"format":FORMAT,"config":null,"applied":e.active.document(Some((&rev,e.salt))),"revision":rev,"generation":e.generation,"pending":true,"disk_error":reason,"disk_detail":detail})
                    }
                };
                view["format"] = json!(cap.format());
                if !cap.http() && e.active.raw.requires_http_v1()
                    || !cap.pair() && e.active.raw.requires_pair()
                    || !cap.layout() && e.active.raw.list_layout.is_some()
                {
                    return Err(Error::Request);
                }
                if !cap.output()
                    && (e.active.raw.requires_keyboard_v2()
                        || Disk::load(&e.folder).is_ok_and(|d| d.model.raw.requires_keyboard_v2()))
                {
                    return Err(Error::Request);
                }
                if cap == Capability::Legacy {
                    if view["config"].is_null() {
                        // Keep the disk diagnostic, never expose either document.
                        view["applied"] = Value::Null;
                    } else if view["config"].get("keyboard").is_some()
                        || e.active.raw.keyboard.is_some()
                    {
                        return Err(Error::Request);
                    }
                }
                if cap != Capability::Legacy {
                    for key in ["config", "applied"] {
                        if cap.output()
                            && view[key].is_object()
                            && view[key].get("keyboard_output").is_none()
                        {
                            view[key]["keyboard_output"] = json!({"enabled":false});
                        }
                        if view[key].is_object() && view[key].get("keyboard").is_none() {
                            view[key]["keyboard"] = json!({"enabled":false});
                        }
                    }
                }
                if e.generation == 0 {
                    view["applied"] = Value::Null;
                    view["pending"] = json!(true);
                }
                return Ok((200, view));
            }
            if self.management.changing() && path == "midi/connect" {
                return Err(Error::Busy);
            }
            if path == "config/validate" {
                let c: Change<Intent> = serde_json::from_slice(body)?;
                if c.format != cap.format() {
                    return Err(Error::Request);
                }
                let disk = e.base(FORMAT, &c.base)?;
                let (doc, _) = http::unpack(c.config, cap.http(), true)?;
                e.check_capability(&disk, Some(doc), cap)?;
                let mut scope = discovery::Scope::new(self.h.clone());
                let result = e.validate_change(c, &disk);
                scope.finish();
                return result;
            }
            e.request_at(path, body, start)
        };
        work().unwrap_or_else(Error::reply)
    }
    pub fn disk(path: &Path, expected: &str) -> Result<RawConfig, ApplyError> {
        let d = Disk::load(path).map_err(convert)?;
        if d.revision != expected {
            return Err(ApplyError::Conflict);
        }
        Ok(d.model.raw)
    }
    pub fn save_without_apply(&self, path: &Path, text: &str) -> io::Result<()> {
        let editor = self
            .editor
            .try_lock()
            .map_err(|_| io::Error::other("busy"))?;
        if self.management.changing() {
            return Err(io::Error::other("busy"));
        }
        let old = Disk::load(path).map_err(|_| io::Error::other("invalid disk"))?;
        let candidate = ValidatedConfig::from_json(text).map_err(io::Error::other)?;
        if editor.active.raw.requires_pair()
            || editor.active.raw.list_layout.is_some()
            || old.model.raw.list_layout.is_some()
            || candidate.config().list_layout.is_some()
            || old.model.raw.requires_pair()
            || candidate.config().requires_pair()
            || editor.active.raw.requires_http_v1()
            || old.model.raw.requires_http_v1()
            || candidate.config().requires_http_v1()
        {
            return Err(io::Error::other("HTTP edits require http_v1"));
        }
        if editor.active.raw.keyboard.is_some()
            || editor.active.raw.requires_keyboard_v2()
            || old.model.raw.requires_keyboard_v2()
            || candidate.config().requires_keyboard_v2()
            || old.model.raw.keyboard.is_some()
            || candidate.config().keyboard.is_some()
        {
            return Err(io::Error::other("Keyboard edits require keyboard_v1"));
        }
        if !old.model.bindings.is_empty() || candidate.config().midi.devices().next().is_some() {
            return Err(io::Error::other("MIDI edits require midi_v6"));
        }
        store::save(path, &old, text.as_bytes(), Inject::None, || Ok(()))
            .map(|revision| loopback::saved(path, &old, &revision))
            .map_err(|_| io::Error::other("save failed"))
    }
    pub fn prepare(
        &self,
        path: &Path,
        expected: Option<&str>,
        edit: Option<Edit>,
    ) -> Result<(ValidatedConfig, String), ApplyError> {
        self.prepare_for(path, expected, edit, Capability::Legacy)
    }
    pub fn prepare_for(
        &self,
        path: &Path,
        expected: Option<&str>,
        edit: Option<Edit>,
        cap: Capability,
    ) -> Result<(ValidatedConfig, String), ApplyError> {
        let mut e = self.editor.try_lock().map_err(|_| ApplyError::Busy)?;
        if self.management.changing() {
            return Err(ApplyError::Busy);
        }
        e.folder = path.into();
        let scope = discovery::Scope::new(self.h.clone());
        let disk = Disk::load(path).map_err(convert)?;
        if expected.is_some_and(|r| r != disk.revision) {
            return Err(ApplyError::Conflict);
        }
        // A pending enable must still be confirmed when it is applied.
        let needs_confirmation = matches!(
            cap,
            Capability::Output
                | Capability::Http {
                    keyboard_confirmed: false,
                    ..
                }
        ) && (e.generation == 0
            || !e.active.raw.keyboard_output.enabled
            || !disk.model.raw.keyboard_output.enabled);
        let (model, picks, revision) = if let Some(edit) = edit {
            let config = serde_json::from_str(&edit.config).map_err(|_| ApplyError::Request)?;
            let (config, mut edits) = http::unpack(config, cap.http(), false).map_err(convert)?;
            e.check_capability(&disk, Some(config), cap)
                .map_err(convert)?;
            if needs_confirmation
                && serde_json::from_str::<Value>(config.get()).map_err(|_| ApplyError::Request)?["keyboard_output"]
                    ["enabled"]
                    == true
            {
                return Err(ApplyError::Request);
            }
            let result = e
                .save(&disk, config, edit.secret, edits.as_mut())
                .map_err(convert)?;
            loopback::saved(path, &disk, &result.2);
            result
        } else {
            if expected.is_some() {
                e.check_capability(&disk, None, cap).map_err(convert)?;
                if needs_confirmation && disk.model.raw.keyboard_output.enabled {
                    return Err(ApplyError::Request);
                }
            }
            (disk.model, Selections::new(), disk.revision)
        };
        #[cfg(test)]
        let model = simulation::project(&self.h, model);
        if expected.is_some() {
            let mut public = model.document(Some((&revision, e.salt)));
            if cap.output() {
                public["keyboard_output"] = json!(model.raw.keyboard_output)
            }
            if cap != Capability::Legacy && public.get("keyboard").is_none() {
                public["keyboard"] = json!({"enabled":false});
            }
            *self.saved.lock().unwrap() = Some((revision.clone(), public));
        }
        let valid = model.raw.clone().validate().map_err(ApplyError::Invalid)?;
        e.pending = Some(revision.clone());
        e.search = Search::default();
        let late = || {
            ApplyError::Switch(
                "MIDI選択が失効しました。再検索してください。".into(),
                revision.clone(),
            )
        };
        e.recheck(&picks).map_err(|_| late())?;
        let regs = model
            .registrations(&e.manual(&model, &picks))
            .map_err(|_| late())?;
        *self.next.lock().unwrap() = Some(Prepared {
            check_loopback: e.generation == 0 && expected.is_none() && loopback::recorded(path),
            model,
            picks,
            regs,
            _demand: scope,
        });
        Ok((valid, revision))
    }
    pub fn discard(&self) {
        self.next.lock().unwrap().take();
    }
    pub fn saved(&self, revision: &str) -> Option<Value> {
        self.saved
            .lock()
            .unwrap()
            .take()
            .filter(|(r, _)| r == revision)
            .map(|(_, v)| v)
    }
    pub fn activate(self: &Arc<Self>, router: Option<Router>) -> bool {
        self.activate_with(router, || {})
    }
    pub fn activate_with(self: &Arc<Self>, router: Option<Router>, release: impl FnOnce()) -> bool {
        let Ok(mut e) = self.editor.try_lock() else {
            return false;
        };
        let Some(plan) = self.next.lock().unwrap().take() else {
            return false;
        };
        let Prepared {
            check_loopback,
            model,
            picks,
            regs,
            _demand,
        } = plan;
        let settings = model.raw.midi.clone();
        let enabled = settings.enabled;
        let regs = if enabled { regs } else { vec![] };
        let reserved = self.h.edit(|s, _| {
            if e.verify(s, &picks).is_err() {
                return false;
            }
            if enabled && !regs.is_empty() && !self.h.ensure(s) {
                return false;
            }
            if !s.can_apply(&regs) {
                return false;
            }
            s.switching = true;
            s.last_error = None;
            s.last_detail = None;
            true
        });
        if !reserved {
            return false;
        }
        // Only Core can install or shut down. Keep the editor and discovery
        // demand, but release Shared so old workers can publish completions.
        release();
        self.h.edit(|s, _| {
            s.install(regs);
            if enabled {
                Editor::transfer(s, &picks)
            }
            s.stats.retain(|id, _| model.bindings.contains_key(id));
            s.settings = settings;
            s.refresh_cycles();
            s.router = router.map(|mut r| {
                r.admission = self.admission();
                r
            });
        });
        e.generation += 1;
        e.active = model;
        e.pending = None;
        if check_loopback {
            drop(e);
            self.loopback_start();
        }
        true
    }
}
impl Shared {
    pub(in crate::midi::winrt::managed) fn ensure(self: &Arc<Self>, s: &mut State) -> bool {
        if s.exit.is_some() {
            return false;
        }
        if s.supervised || !s.live {
            return true;
        }
        #[cfg(test)]
        if let Some(g) = s.fake.clone() {
            let h = self.clone();
            s.supervised = true;
            std::thread::spawn(move || g.run(h));
            return true;
        }
        let h = self.clone();
        s.supervised = std::thread::Builder::new()
            .name("MIDI supervisor".into())
            .spawn(move || {
                let report = supervisor::supervise(h.clone(), |_, _| unreachable!());
                if !report.ports.is_empty() || !report.watchers.is_empty() {
                    h.edit(|s, _| {
                        s.last_detail=Some(json!({"reason":{"code":"midi.release_pending","args":{"ports":format!("{:?}",report.ports),"watchers":format!("{:?}",report.watchers)}}}));
                        s.last_error = Some(format!(
                            "解放未確認: {:?} {:?}",
                            report.ports, report.watchers
                        ))
                    });
                }
            })
            .is_ok();
        s.supervised
    }
}
impl State {
    fn output(&self, id: Uuid) -> Option<Stamp> {
        self.leases
            .values()
            .find(|l| l.reg.id == id && l.reg.key.direction == Output && self.current(l.stamp))
            .map(|l| l.stamp)
    }
    #[cfg(test)]
    pub(in crate::midi::winrt::managed) fn receive(&mut self, stamp: Stamp, id: Uuid, msg: Short) {
        self.receive_at(stamp, id, msg, 0)
    }
    #[cfg(test)]
    pub(in crate::midi::winrt::managed) fn receive_at(
        &mut self,
        stamp: Stamp,
        id: Uuid,
        msg: Short,
        epoch: u64,
    ) {
        self.receive_observed(stamp, id, msg, epoch, None)
    }
    pub(in crate::midi::winrt::managed) fn receive_observed(
        &mut self,
        stamp: Stamp,
        id: Uuid,
        msg: Short,
        epoch: u64,
        observed: Option<(&crate::inputs::Admission, crate::inputs::history::Arrival)>,
    ) {
        if self.switching
            || !self.current(stamp)
            || !self.settings.enabled
            || self.leases[&stamp.serial].reg.id != id
            || self.leases[&stamp.serial].reg.key.direction != Input
        {
            return;
        }
        #[cfg(test)]
        if let Some(tx) = &self.observation {
            let _ = tx.send(msg);
        }
        let mut matched = false;
        if let Some(router) = &mut self.router {
            router.begin_at(id, stamp.serial as usize, msg, epoch);
            router.observe(observed.map(|(_, at)| at));
            while router.busy() {
                if let Some((_, _, _, hit)) = router.advance() {
                    matched = hit;
                }
            }
        }
        let flow = self.stats.entry(id).or_default();
        flow.ok += 1;
        flow.matched += usize::from(matched);
        if let Some(d) = self.settings.inputs.iter().find(|d| d.id == id)
            && let Some(dest) = d.destination()
        {
            if matched && matches!(d.route, Some(Route::Filtered { .. })) {
                flow.suppressed += 1
            } else {
                let trace = observed.and_then(|(a, input)| {
                    super::super::queue::ForwardTrace::new(a, input, stamp.config, id, dest, msg)
                });
                if self.cycles.contains_key(&id) {
                    if let Some(t) = trace {
                        t.reject("protected")
                    }
                    flow.cycle += 1;
                    self.drops.forward += 1
                } else if let Some(out) = self.output(dest) {
                    let before = self.drops.forward;
                    self.route_traced(stamp, msg, vec![], Some(out), trace);
                    if self.drops.forward != before {
                        self.stats.entry(id).or_default().full += 1
                    }
                } else {
                    self.stats.entry(id).or_default().offline += 1;
                    if let Some(t) = trace {
                        t.reject("transport")
                    }
                    self.drops.forward += 1
                }
            }
        }
        if let Some(r) = &mut self.router {
            r.dispatch(&self.wake);
            self.drops.starts = r.lost as usize;
            if let Some(tx) = &self.diagnostics {
                r.report(tx, Instant::now())
            }
        }
    }
}
