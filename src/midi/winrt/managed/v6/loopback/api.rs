use super::*;
use chainhub::startup::Request;
use std::sync::OnceLock;
use tokio::sync::mpsc::WeakSender;

#[derive(Default)]
struct Cache {
    current: Option<Uuid>,
    starting: bool,
    last: Option<(u16, Value)>,
    ticket: Option<Ticket>,
    nonce: Option<Uuid>,
}
struct Ticket {
    token: Uuid,
    management: Uuid,
    generation: u64,
    revision: String,
    absent: bool,
    until: Instant,
}
#[derive(Default)]
pub(in crate::midi::winrt::managed::v6) struct Control {
    #[cfg(test)]
    pub(super) substitute: OnceLock<Box<dyn Backend + Send + Sync>>,
    cache: Mutex<Cache>,
    changing: AtomicBool,
    stop: AtomicBool,
    channel: OnceLock<WeakSender<Request>>,
}
impl Control {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release)
    }
    pub fn running(&self) -> bool {
        self.cache.lock().unwrap().current.is_some()
    }
    pub fn changing(&self) -> bool {
        self.changing.load(Ordering::Acquire)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    generation: u64,
    revision: String,
    management_generation: Uuid,
    request_id: Uuid,
    edit_version: Option<u64>,
    mode: Option<String>,
    step: Option<String>,
    dirty: Option<bool>,
    confirmation_token: Option<Uuid>,
}
enum Task {
    Start,
    Refresh,
    Create(Change),
    Remove(Change, bool),
}
struct Windows<'a> {
    tools: cli::Tools<'a>,
    midi: &'a Midi,
}
impl Backend for Windows<'_> {
    fn inspect(&self, old: Option<Uuid>) -> Fallible<Snapshot> {
        let seen = self.tools.inspect(old)?;
        self.midi.winrt_check(seen.pair, old)?;
        Ok(seen)
    }
    fn create(&self) -> Fallible<Uuid> {
        self.tools.create()
    }
    fn idle(&self) -> Fallible<()> {
        self.tools.idle()?;
        // Recheck local ownership (including quarantine) after the CLI wait.
        // Removal already requires no remaining target registrations.
        self.midi.free(&[])
    }
    fn remove(&self, id: Uuid) -> Fallible<()> {
        self.tools.remove(id)
    }
}
fn error(status: u16, message: &str) -> (u16, Value) {
    let mut data = json!({"message":message,"reason":message,"result":"held","availability":"unknown","tools":cli::availability(message),"nextAction":"refresh"});
    let code = match message {
        RECORD => Some("loopback.record"),
        CONFLICT => Some("loopback.conflict"),
        REFERENCED => Some("loopback.references"),
        IN_USE => Some("loopback.in_use"),
        NOT_RELEASED => Some("loopback.unconfirmed"),
        USAGE_UNKNOWN => Some("loopback.usage_unknown"),
        DELETE_UNKNOWN => Some("loopback.delete_unknown"),
        _ if status == 400 => Some("loopback.request"),
        _ => cli::diagnostic(message),
    };
    if let Some(code) = code {
        data["detail"] = json!({"code":code});
    }
    (status, data)
}
fn accepted(id: Uuid) -> (u16, Value) {
    (202, json!({"operationId":id,"result":"running"}))
}
impl Midi {
    pub fn loopback_channel(&self, channel: WeakSender<Request>) {
        let _ = self.management.channel.set(channel);
    }
    pub(in crate::midi::winrt::managed::v6) fn loopback_start(self: &Arc<Self>) {
        if self.management.channel.get().is_some() {
            self.launch(Task::Start);
        }
    }
    pub fn loopback(
        self: &Arc<Self>,
        path: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> (u16, Value) {
        let invalid = || error(400, "管理要求が正しくありません。");
        if path == "/api/loopback" {
            let cache = self.management.cache.lock().unwrap();
            if query == Some("refresh=1") {
                if let Some(id) = cache.current {
                    let (_, mut result) = accepted(id);
                    result["stage"] = json!(if cache.starting { "startup" } else { "busy" });
                    return (202, result);
                }
                drop(cache);
                return self.launch(Task::Refresh);
            }
            if let Some(q) = query {
                let Some(id) = q
                    .strip_prefix("operationId=")
                    .and_then(|x| Uuid::parse_str(x).ok())
                else {
                    return invalid();
                };
                if cache.current != Some(id)
                    && cache
                        .last
                        .as_ref()
                        .is_none_or(|(_, v)| v["operationId"] != json!(id))
                {
                    return error(409, CONFLICT);
                }
            }
            if let Some(id) = cache.current {
                return accepted(id);
            }
            return cache.last.clone().unwrap_or((
                200,
                json!({"availability":"unknown","nextAction":"refresh"}),
            ));
        }
        let Ok(req) = serde_json::from_slice::<Change>(body) else {
            return invalid();
        };
        if query.is_some() {
            return invalid();
        }
        let task = match path {
            "/api/loopback/create"
                if req.edit_version.is_some()
                    && req.mode.is_none()
                    && req.step.is_none()
                    && req.confirmation_token.is_none() =>
            {
                Task::Create(req)
            }
            "/api/loopback/remove"
                if matches!(req.step.as_deref(), Some("prepare" | "confirm"))
                    && req.dirty == Some(false) =>
            {
                let absent = match req.mode.as_deref() {
                    Some("releaseAbsent") => true,
                    Some("remove") => false,
                    _ => return invalid(),
                };
                Task::Remove(req, absent)
            }
            "/api/loopback/remove" if req.dirty == Some(true) => return error(422, REFERENCED),
            _ => return invalid(),
        };
        self.launch(task)
    }
    fn launch(self: &Arc<Self>, task: Task) -> (u16, Value) {
        let c = &self.management;
        let mut cache = c.cache.lock().unwrap();
        if cache.current.is_some() || c.stop.load(Ordering::Acquire) {
            return error(409, CONFLICT);
        }
        if let Task::Create(r) | Task::Remove(r, _) = &task
            && cache.nonce != Some(r.request_id)
        {
            return error(409, CONFLICT);
        }
        cache.nonce = None;
        if !matches!(&task, Task::Remove(req, _) if req.step.as_deref()==Some("confirm")) {
            cache.ticket = None;
        }
        let id = Uuid::new_v4();
        cache.current = Some(id);
        cache.starting = matches!(task, Task::Start);
        cache.last = None;
        c.changing
            .store(!matches!(task, Task::Refresh), Ordering::Release);
        let midi = self.clone();
        if std::thread::Builder::new()
            .name("Loopback operation".into())
            .spawn(move || {
                let outcome = midi.manage(task);
                let c = &midi.management;
                let mut cache = c.cache.lock().unwrap();
                let (code, mut data) = match outcome {
                    Ok(v) => (200, v),
                    Err(e) => error(
                        match e {
                            CONFLICT | IN_USE => 409,
                            REFERENCED | NOT_RELEASED => 422,
                            _ => 503,
                        },
                        e,
                    ),
                };
                let nonce = Uuid::new_v4();
                data["operationId"] = json!(id);
                data["requestId"] = json!(nonce);
                cache.nonce = (code == 200).then_some(nonce);
                cache.last = Some((code, data));
                cache.current = None;
                c.changing.store(false, Ordering::Release);
            })
            .is_err()
        {
            c.changing.store(false, Ordering::Release);
            cache.current = None;
            return error(503, CONFLICT);
        }
        accepted(id)
    }
    fn manage(&self, task: Task) -> Fallible<Value> {
        let folder = self.editor.try_lock().map_err(|_| CONFLICT)?.folder.clone();
        let _exclusive = Exclusive::acquire()?;
        let mut journal = Journal::load(&folder)?;
        if matches!(task, Task::Start) && journal.r.phase == Phase::Unmanaged {
            return Ok(json!({"phase":"Unmanaged"}));
        }
        let disk = Disk::load(&folder).map_err(|_| CONFLICT)?;
        let generation = {
            let e = self.editor.try_lock().map_err(|_| CONFLICT)?;
            if e.generation == 0 || e.pending.is_some() && !matches!(task, Task::Refresh) {
                return Err(CONFLICT);
            }
            if let Task::Create(r) | Task::Remove(r, _) = &task
                && (r.revision != disk.revision
                    || r.generation != e.generation
                    || r.management_generation != journal.r.generation)
            {
                return Err(CONFLICT);
            }
            e.generation
        };
        if matches!(task, Task::Start) && journal.r.phase == Phase::Creating {
            journal.recover_response()?
        }
        let windows;
        #[cfg(test)]
        let simulated = self
            .management
            .substitute
            .get()
            .map(|b| &**b as &dyn Backend);
        #[cfg(not(test))]
        let simulated: Option<&dyn Backend> = None;
        let backend = if let Some(b) = simulated {
            b
        } else {
            windows = Windows {
                tools: cli::Tools::detect(&self.management.stop)?,
                midi: self,
            };
            &windows
        };
        let mut tx = Transaction {
            journal,
            backend,
            stop: &self.management.stop,
        };
        let r = &tx.journal.r;
        let seen = backend.inspect(r.response.or(r.pair))?;
        let mut result = json!({"tools":"ready","result":"complete","generation":generation,"availability":"unknown","owned":false,"registration":null,"reason":null,"nextAction":"refresh"});
        let mut present = seen.pair;
        match task {
            Task::Start => {
                match r.phase {
                    Phase::Active => {
                        compatible(r, &disk)?;
                        if seen.pair.is_none() {
                            self.free(&r.targets)?;
                            tx.create(&disk, &seen, false, clock()?)?
                        } else if seen.pair != r.pair {
                            return Err(CONFLICT);
                        } else {
                            let now = clock()?;
                            if new_boot(r, now) {
                                tx.guard(&disk.revision)?;
                                tx.journal.r.observed = now.0;
                                tx.journal.r.boot = now.1;
                                tx.journal.publish(Phase::Active)?;
                            }
                        }
                    }
                    Phase::Verifying | Phase::Pending => {
                        if r.phase == Phase::Verifying {
                            self.free(&r.targets)?
                        }
                        tx.finish(&disk, &seen)?
                    }
                    _ => return Err(CONFLICT),
                }
                present = tx.journal.r.pair;
                if tx.journal.r.revision != disk.revision {
                    let (reply, _) = tokio::sync::oneshot::channel();
                    let request = Request::Apply {
                        capability: chainhub::config::key_output::Capability::Confirmed, // Internal reapply preserves the complete disk model.
                        base_generation: generation,
                        revision: tx.journal.r.revision.clone(),
                        json: None,
                        reply,
                    };
                    self.management.changing.store(false, Ordering::Release);
                    self.management
                        .channel
                        .get()
                        .and_then(WeakSender::upgrade)
                        .ok_or(CONFLICT)?
                        .try_send(request)
                        .map_err(|_| CONFLICT)?;
                    result["apply"] = json!("requested");
                }
            }
            Task::Refresh => (),
            Task::Create(req) => {
                tx.create(&disk, &seen, true, clock()?)?;
                present = tx.journal.r.pair;
                result["editVersion"] = json!(req.edit_version)
            }
            Task::Remove(req, absent) => {
                if !removable(r, &seen, absent) {
                    return Err(CONFLICT);
                }
                if !absent {
                    compatible(r, &disk)?
                }
                self.unreferenced(r, &disk)?;
                let mut cache = self.management.cache.lock().unwrap();
                if req.step.as_deref() == Some("prepare") {
                    let token = Uuid::new_v4();
                    cache.ticket = Some(Ticket {
                        token,
                        management: r.generation,
                        generation,
                        revision: disk.revision.clone(),
                        absent,
                        until: Instant::now() + Duration::from_secs(60),
                    });
                    result["confirmationToken"] = json!(token);
                    result["association"] = json!(r.response.or(r.pair));
                    result["endpoints"] = json!(NAMES);
                    result["impact"] = json!(if absent {
                        "OS操作なしで管理と自動再作成を停止します。"
                    } else {
                        "他アプリ・他ユーザーの通信が切断される可能性があります。"
                    });
                } else {
                    let Some(ticket) = cache.ticket.take() else {
                        return Err(CONFLICT);
                    };
                    drop(cache);
                    if Some(ticket.token) != req.confirmation_token
                        || ticket.management != r.generation
                        || ticket.generation != generation
                        || ticket.revision != disk.revision
                        || ticket.absent != absent
                        || ticket.until <= Instant::now()
                    {
                        return Err(CONFLICT);
                    }
                    tx.remove(&disk, &seen, absent)?;
                    present = None;
                    self.editor
                        .lock()
                        .unwrap()
                        .search
                        .tokens
                        .retain(|_, (_, p)| !standard(&p.key.id));
                }
            }
        }
        let r = &tx.journal.r;
        result["phase"] = json!(r.phase);
        result["managementGeneration"] = json!(r.generation);
        result["revision"] = json!(disk.revision);
        if result.get("apply").is_some() {
            result["detail"] = json!({"code":"loopback.reapply"});
            result["revision"] = json!(r.revision);
            result["owned"] = json!(true);
            result["availability"] = json!("available");
            result["reason"] = json!(
                "再作成後の設定適用を要求しました。設定を再取得し、適用状態を確認してください。"
            );
            return Ok(result);
        }
        if r.phase == Phase::Unmanaged {
            result["availability"] = json!(if present.is_some() {
                "external"
            } else {
                "absent"
            });
            result["nextAction"] = json!(if present.is_none() {
                "create"
            } else {
                "refresh"
            });
        } else if r.phase == Phase::Active
            && present.is_some()
            && present == r.pair
            && compatible(r, &disk).is_ok()
        {
            result["availability"] = json!("available");
            result["owned"] = json!(true);
            result["nextAction"] = json!("remove");
            result["registration"] = self.suggest(&disk, r).unwrap_or(Value::Null);
        } else {
            result["availability"] = json!("held");
            result["reason"] = json!(CONFLICT);
            result["detail"] = json!({"code":"loopback.conflict"});
            if removable(r, &seen, true) {
                result["nextAction"] = json!("releaseAbsent")
            }
        }
        Ok(result)
    }
    fn free(&self, targets: &[(Uuid, String)]) -> Fallible<()> {
        if self.h.edit(|s, _| {
            s.exit.is_some()
                || s.leases.values().any(|l| {
                    standard(&l.reg.key.id) || targets.iter().any(|(id, _)| *id == l.reg.id)
                })
        }) {
            return Err(REFERENCED);
        }
        Ok(())
    }
    fn winrt_check(&self, pair: Option<Uuid>, old: Option<Uuid>) -> Fallible<u64> {
        let e = self.editor.try_lock().map_err(|_| CONFLICT)?;
        let mut scope = discovery::Scope::new(self.h.clone());
        if e.acquire([true, true, false], Instant::now() + Duration::from_secs(2))
            .iter()
            .any(Option::is_some)
        {
            return Err(CONFLICT);
        }
        let epoch = self.h.edit(|s, _| {
            for dir in [Input, Output] {
                let lane = s.inventory.lane(dir);
                if !lane.usable() {
                    return Err(CONFLICT);
                }
                let mut sides = [false; 2];
                for row in &lane.rows {
                    let k = &row.key;
                    let name = lane.names.get(&k.id);
                    if !standard(&k.id)
                        && !name.is_some_and(|n| NAMES.iter().any(|t| n.eq_ignore_ascii_case(t)))
                        && !matches!(k.proof,Proof::Loop{pair:p,..} if Some(p)==old||Some(p)==pair)
                    {
                        continue;
                    }
                    let Proof::Loop { pair: p, a } = k.proof else {
                        return Err(CONFLICT);
                    };
                    let index = usize::from(!a);
                    if Some(p) != pair
                        || sides[index]
                        || k.id != endpoint(a, dir == Input)
                        || name.map(String::as_str) != Some(NAMES[index])
                    {
                        return Err(CONFLICT);
                    }
                    sides[index] = true;
                }
                if sides != [pair.is_some(); 2] {
                    return Err(CONFLICT);
                }
            }
            Ok(s.inventory.lane(Output).discovery)
        })?;
        if scope.finish().contains(&true) {
            return Err(CONFLICT);
        }
        Ok(epoch)
    }
    fn unreferenced(&self, r: &Record, d: &Disk) -> Fallible<()> {
        let e = self.editor.try_lock().map_err(|_| CONFLICT)?;
        if e.pending.is_some()
            || e.active != d.model
            || !targets(&d.model, r.pair)?.is_empty()
            || r.targets
                .iter()
                .any(|(id, _)| d.model.bindings.contains_key(id))
        {
            return Err(REFERENCED);
        }
        self.free(&r.targets)
    }
    fn suggest(&self, d: &Disk, r: &Record) -> Option<Value> {
        if let Some((id, _)) = r.targets.iter().find(|(_, k)| k == &endpoint(true, false)) {
            return Some(json!({"existing":id}));
        }
        if d.model.raw.midi.outputs.len() >= 16 {
            return None;
        }
        let mut e = self.editor.try_lock().ok()?;
        let key = Key {
            direction: Output,
            id: endpoint(true, false),
            proof: Proof::Loop {
                a: true,
                pair: r.pair?,
            },
        };
        let epoch = self.h.edit(|s, _| s.inventory.lane(Output).discovery);
        let token = Uuid::new_v4();
        let id = Uuid::new_v4();
        if e.search.revision != d.revision {
            e.search = Search::default();
            e.search.revision = d.revision.clone()
        }
        e.search
            .tokens
            .retain(|_, (_, p)| p.expires > Instant::now());
        if e.search.tokens.len() >= 2048 {
            return None;
        }
        e.search.tokens.insert(
            token,
            (
                id,
                Pick {
                    key,
                    epoch,
                    ble_epoch: 0,
                    expires: Instant::now() + Duration::from_secs(120),
                },
            ),
        );
        Some(json!({"newId":id,"token":token,"name":NAMES[0]}))
    }
}

#[cfg(test)]
impl Midi {
    pub(super) fn simulate_unavailable(
        &self,
        entered: std::sync::mpsc::Sender<()>,
        wait: std::sync::mpsc::Receiver<()>,
    ) {
        struct Block(
            Mutex<std::sync::mpsc::Receiver<()>>,
            std::sync::mpsc::Sender<()>,
        );
        impl Backend for Block {
            fn inspect(&self, _: Option<Uuid>) -> Fallible<Snapshot> {
                self.1.send(()).map_err(|_| CONFLICT)?;
                self.0
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(|_| CONFLICT)?;
                Err(cli::MISSING)
            }
            fn create(&self) -> Fallible<Uuid> {
                unreachable!()
            }
            fn remove(&self, _: Uuid) -> Fallible<()> {
                unreachable!()
            }
            fn idle(&self) -> Fallible<()> {
                unreachable!()
            }
        }
        assert!(
            self.management
                .substitute
                .set(Box::new(Block(Mutex::new(wait), entered)))
                .is_ok()
        );
    }
    pub fn simulate_loopback(&self) {
        struct Sim(Mutex<Option<Uuid>>);
        impl Backend for Sim {
            fn inspect(&self, _: Option<Uuid>) -> Fallible<Snapshot> {
                let pair = *self.0.lock().unwrap();
                Ok(Snapshot {
                    ids: pair.into_iter().collect(),
                    pair,
                })
            }
            fn create(&self) -> Fallible<Uuid> {
                let mut pair = self.0.lock().unwrap();
                if pair.is_some() {
                    return Err(CONFLICT);
                }
                let id = Uuid::new_v4();
                *pair = Some(id);
                Ok(id)
            }
            fn idle(&self) -> Fallible<()> {
                Ok(())
            }
            fn remove(&self, id: Uuid) -> Fallible<()> {
                let mut pair = self.0.lock().unwrap();
                if *pair != Some(id) {
                    return Err(CONFLICT);
                }
                *pair = None;
                Ok(())
            }
        }
        assert!(
            self.management
                .substitute
                .set(Box::new(Sim(Mutex::default())))
                .is_ok()
        );
    }
}
