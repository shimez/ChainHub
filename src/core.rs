use crate::{engine::Engine, logging::Log};
use chainhub::startup::{self, ApplyError, ApplyReply, Request};
use chainhub::{
    config::{ChainId, LogMode, ValidatedConfig},
    obs, osc,
    transport::{Receiver, Sender},
    value::Value,
};
use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

struct State {
    phase_detail: Option<serde_json::Value>,
    obs: obs::Monitor,
    obs_failure: Option<(String, Option<serde_json::Value>)>,
    obs_cancel: Option<(String, obs::Outcome)>,
    generation: u64,
    applied: Option<Arc<ValidatedConfig>>,
    phase: String,
    log_error: Option<String>,
    last_log_error: Option<String>,
    metrics: Option<crate::logging::Metrics>,
    disk_result: &'static str,
}

#[derive(serde::Serialize)]
pub struct Snapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    phase_detail: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    obs_failure_detail: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    obs_cancel_detail: Option<serde_json::Value>,
    obs: ObsStatus,
    obs_failure: Option<String>,
    obs_cancel: Option<String>,
    phase: String,
    receiving: bool,
    generation: u64,
    busy: bool,
    received: u64,
    invalid: u64,
    active: u64,
    disk_result: &'static str,
    log_error: Option<String>,
    log_drops: u64,
    log_dropping: bool,
}

#[derive(serde::Serialize)]
pub struct ObsStatus {
    state: &'static str,
    generation: u64,
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason_detail: Option<serde_json::Value>,
    close_code: Option<u16>,
    retry_ms: Option<u128>,
    pub(super) credential_unavailable: bool,
}
impl ObsStatus {
    fn from_client(client: &obs::Monitor) -> Self {
        use obs::State::*;
        let snapshot = client.snapshot().unwrap_or(obs::Snapshot {
            generation: 0,
            state: Disabled,
        });
        let (state, error, retry_ms) = match snapshot.state {
            Disabled => ("disabled", None, None),
            Disconnected => ("disconnected", None, None),
            Connecting => ("connecting", None, None),
            Identifying => ("identifying", None, None),
            Ready => ("ready", None, None),
            Stopped => ("stopped", None, None),
            Suspended(e) => ("suspended", Some(e), None),
            Retrying(e, when) => (
                "retrying",
                Some(e),
                Some(
                    when.saturating_duration_since(tokio::time::Instant::now())
                        .as_millis(),
                ),
            ),
        };
        Self {
            state,
            generation: snapshot.generation,
            reason: error.map(obs::Failure::description),
            reason_detail: error.map(obs::Failure::detail),
            close_code: match error {
                Some(obs::Failure::Close(code)) => Some(code),
                _ => None,
            },
            retry_ms,
            credential_unavailable: matches!(
                error,
                Some(obs::Failure::InvalidBlob | obs::Failure::Unprotect)
            ),
        }
    }
}

pub struct MenuStatus {
    pub summary: String,
    pub details: Vec<String>,
    pub busy: bool,
}

pub struct Status {
    pub inputs: Arc<crate::inputs::Port>,
    pub http: Arc<chainhub::config::http::Pool>,
    pub keyboard: Arc<crate::keyboard::Keyboard>,
    pub midi: Arc<crate::midi::Midi>,
    config_busy: AtomicBool,
    state: Mutex<State>,
    drops: AtomicU64,
    received: AtomicU64,
    invalid: AtomicU64,
    active: AtomicU64,
    pending: AtomicBool,
    notify: Box<dyn Fn() + Send + Sync>,
}
impl Status {
    pub fn new(notify: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let midi = crate::midi::Midi::new();
        let inputs = Arc::new(crate::inputs::Port::new(midi.admission()));
        Arc::new(Self {
            keyboard: crate::keyboard::Keyboard::with_inputs(inputs.clone()),
            inputs,
            midi,
            http: Arc::default(),
            config_busy: AtomicBool::new(false),
            state: Mutex::new(State {
                obs: obs::Monitor::default(),
                obs_failure: None,
                obs_cancel: None,
                generation: 0,
                applied: None,
                phase: "Starting".into(),
                phase_detail: Some(serde_json::json!({"code":"phase.starting"})),
                log_error: None,
                last_log_error: None,
                metrics: None,
                disk_result: "unread",
            }),
            drops: AtomicU64::new(0),
            received: AtomicU64::new(0),
            invalid: AtomicU64::new(0),
            active: AtomicU64::new(0),
            pending: AtomicBool::new(false),
            notify: Box::new(notify),
        })
    }
    fn phase(&self, value: String) {
        self.phase_with(value, None);
    }
    fn phase_with(&self, value: String, detail: Option<serde_json::Value>) {
        let mut state = self.state.lock().unwrap();
        state.phase = value;
        state.phase_detail = detail;
        self.changed();
    }
    fn log_error(&self, e: Option<io::Error>) {
        let mut state = self.state.lock().unwrap();
        let next = e.map(|e| e.to_string());
        if next.is_some() && state.log_error == next {
            return;
        }
        if next.is_some() {
            state.last_log_error.clone_from(&next);
        }
        state.log_error = next;
        drop(state);
        self.changed();
    }
    pub(crate) fn changed(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            (self.notify)();
        }
    }
    pub fn acknowledge(&self) {
        self.pending.store(false, Ordering::Release);
    }
    pub fn config_busy(&self) -> bool {
        self.config_busy.load(Ordering::Acquire)
    }
    pub fn configuration(&self) -> (u64, Option<Arc<ValidatedConfig>>) {
        let state = self.state.lock().unwrap();
        (state.generation, state.applied.clone())
    }
    pub fn candidates(
        &self,
        list: obs::List,
    ) -> Result<(obs::Key, u64, obs::Ticket), obs::Failure> {
        let state = self.state.lock().unwrap();
        let monitor = state.obs.clone();
        let generation = monitor.snapshot().ok_or(obs::Failure::NotReady)?.generation;
        let key = obs::Key {
            settings: state.generation,
            chain: uuid::Uuid::new_v4(),
            run: 0,
            wait: 0,
        };
        drop(state);
        let ticket = monitor.candidates(key, generation, list)?;
        Ok((key, generation, ticket))
    }
    pub fn still_ready(&self, settings: u64, generation: u64) -> bool {
        let state = self.state.lock().unwrap();
        state.generation == settings
            && state.obs.snapshot()
                == Some(obs::Snapshot {
                    generation,
                    state: obs::State::Ready,
                })
    }
    pub fn editor_snapshot(&self) -> (u64, Option<Arc<ValidatedConfig>>, ObsStatus) {
        let state = self.state.lock().unwrap();
        (
            state.generation,
            state.applied.clone(),
            ObsStatus::from_client(&state.obs),
        )
    }
    #[cfg(test)]
    pub fn obs_status(&self) -> ObsStatus {
        ObsStatus::from_client(&self.state.lock().unwrap().obs)
    }
    pub fn snapshot(&self) -> Snapshot {
        let state = self.state.lock().unwrap();
        let (_, _, log_drops, log_dropping) = state
            .metrics
            .as_ref()
            .map(|m| m.snapshot())
            .unwrap_or_default();
        Snapshot {
            obs: ObsStatus::from_client(&state.obs),
            obs_failure: state.obs_failure.as_ref().map(|v| v.0.clone()),
            obs_cancel: state.obs_cancel.as_ref().map(|v| v.0.clone()),
            obs_failure_detail: state.obs_failure.as_ref().and_then(|v| v.1.clone()),
            obs_cancel_detail: state.obs_cancel.as_ref().map(|v| v.1.detail()),
            phase: state.phase.clone(),
            phase_detail: state.phase_detail.clone(),
            receiving: state.phase.starts_with("Receiving"),
            generation: state.generation,
            busy: self.config_busy(),
            received: self.received.load(Ordering::Relaxed),
            invalid: self.invalid.load(Ordering::Relaxed),
            active: self.active.load(Ordering::Relaxed),
            disk_result: state.disk_result,
            log_error: state.log_error.clone(),
            log_drops,
            log_dropping,
        }
    }
    pub fn tooltip(&self) -> String {
        let state = self.state.lock().unwrap();
        let mut text = if state.metrics.is_some() {
            if state.phase.starts_with("Receiving") && state.phase.contains("reload failed") {
                String::from("Receiving | reload failed")
            } else if state.phase.starts_with("Receiving") {
                String::from("Receiving")
            } else {
                state.phase.chars().take(68).collect()
            }
        } else {
            state.phase.clone()
        };
        if let Some(e) = &state.log_error {
            if state.metrics.is_some() {
                text.push_str(" | log write failed")
            } else {
                text.push_str(&format!(" | log error: {e}"));
            }
        }
        let dropping = match &state.metrics {
            Some(metrics) => metrics.snapshot().3,
            None => self.drops.load(Ordering::Relaxed) != 0,
        };
        if dropping {
            text.push_str(" | logs dropped");
        }
        text
    }

    pub fn menu(&self) -> MenuStatus {
        let state = self.state.lock().unwrap();
        let mut details: Vec<_> = state.phase.split(" | ").map(String::from).collect();
        let mut summary = match details[0].as_str() {
            "Receiving" | "Starting" | "Exiting" => details[0].clone(),
            _ => "Error".into(),
        };
        if summary == "Receiving" {
            details.push(format!(
                "received: {}",
                self.received.load(Ordering::Relaxed)
            ));
            details.push(format!("invalid: {}", self.invalid.load(Ordering::Relaxed)));
            details.push(format!("active: {}", self.active.load(Ordering::Relaxed)));
        }
        if state.phase.contains(" | reload failed:") {
            summary.push_str(" | reload failed");
        } else if state.disk_result.ends_with("failed") && summary != "Error" {
            summary.push_str(" | config error");
        }
        if let Some(e) = &state.log_error {
            details.push(format!("log error: {e}"));
            summary.push_str(" | log error");
        }
        let (drops, dropping) = if let Some(metrics) = &state.metrics {
            let (slots, bytes, total, pending) = metrics.snapshot();
            details.push(format!("disk: {}", state.disk_result));
            details.push(format!("log queue: {slots}/1024 {bytes}/1048576 B"));
            let health = if state.log_error.is_some() {
                "write_failed"
            } else if pending {
                "dropping"
            } else {
                "ok"
            };
            details.push(format!("log: {health}"));
            if state.log_error.is_none()
                && let Some(last) = &state.last_log_error
            {
                details.push(format!("last log fault: {last}"));
            }
            (total, pending)
        } else {
            let total = self.drops.load(Ordering::Relaxed);
            (total, total != 0)
        };
        if dropping && state.log_error.is_none() {
            summary.push_str(" | logs dropped");
        }
        if drops != 0 {
            details.push(format!("log drops: {drops}"));
        }
        MenuStatus {
            summary,
            details,
            busy: self.config_busy(),
        }
    }
}

pub fn start(
    status: Arc<Status>,
    mut halt: mpsc::Receiver<()>,
    reload: mpsc::Receiver<Request>,
) -> io::Result<(watch::Sender<bool>, thread::JoinHandle<io::Result<()>>)> {
    let (exit, mut stop) = watch::channel(false);
    let worker = thread::Builder::new()
        .name("ChainHub core".into())
        .spawn(move || {
            match tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
            {
                Ok(rt) => {
                    let finished=rt.block_on(async {
                        let result = run(&status, &mut stop, &mut halt, reload).await;
                        if let Err(e) = result {
                            status.phase_with(format!("Error: {e}"),Some(serde_json::json!({"code":"phase.error","args":{"reason":e.to_string()}})));
                            if *stop.borrow(){return Err(e)}
                            let _ = stop.changed().await;
                        }
                        Ok(())
                    });
                    // A timed-out native DPAPI call must not extend the Exit budget.
                    rt.shutdown_background();
                    return finished;
                }
                Err(e) => status.phase_with(format!("Runtime startup failed: {e}"),Some(serde_json::json!({"code":"phase.startup_failed","args":{"reason":e.to_string()}}))),
            }
            Ok(())
        })?;
    Ok((exit, worker))
}

async fn run(
    status: &Arc<Status>,
    stop: &mut watch::Receiver<bool>,
    halt: &mut mpsc::Receiver<()>,
    reload: mpsc::Receiver<Request>,
) -> io::Result<()> {
    let folder = startup::folder()?;
    run_in(folder, status, stop, halt, reload).await
}

pub(super) async fn run_in(
    folder: PathBuf,
    status: &Arc<Status>,
    stop: &mut watch::Receiver<bool>,
    halt: &mut mpsc::Receiver<()>,
    reload: mpsc::Receiver<Request>,
) -> io::Result<()> {
    let log_status = status.clone();
    let mut log = Log::open(folder.join("logs"), move |err| log_status.log_error(err))?;
    let notify = status.clone();
    log.on_drop = Box::new(move || notify.changed());
    status.state.lock().unwrap().metrics = Some(log.metrics());
    let mut lifecycle = Lifecycle::new(folder, reload);
    lifecycle.http = status.http.clone();
    lifecycle.keyboard = Some(status.keyboard.receiver());
    status.midi.diagnostics(lifecycle.midi_tx.clone());
    lifecycle.prepare(status, true, Request::Reload);
    let mut sequence = (uuid::Uuid::new_v4(), 0);
    let mut applied: Option<Arc<ValidatedConfig>> = None;
    let mut sockets = None;
    while !*stop.borrow() && stop.has_changed().is_ok() {
        if let (Some(cfg), Some((socket, sender))) = (&applied, &mut sockets) {
            match listen(
                socket,
                sender,
                cfg,
                &mut log,
                status,
                stop,
                halt,
                &mut lifecycle,
                &mut sequence,
            )
            .await
            {
                Ok(Some(next)) if !*stop.borrow() => {
                    lifecycle.exit_start = None;
                    applied = Some(lifecycle.applied(status, &mut log, next));
                }
                Ok(_) => break,
                Err(error) => {
                    sockets = None;
                    lifecycle.request += 1;
                    lifecycle.failure(false, error, status, &mut log);
                }
            }
        } else {
            // Re-entering the offline service starts a separate lifecycle.
            // An exit already requested during failure cleanup keeps its origin.
            lifecycle.exit_start = None;
            tokio::select! {biased;
                _=stop.changed()=>break,
                Some(())=halt.recv()=>{},
                _=status.inputs.wake.notified()=>status.inputs.offline(),
                Some(event)=lifecycle.diagnostics.recv()=>obs_event(event,&mut log),
                Some(event)=lifecycle.midi_rx.recv()=>log.record("WARN","midi",event),
                Some(op)=lifecycle.reload.recv()=>lifecycle.prepare(status,false,op),
                Some(result)=lifecycle.rx.recv()=>{
                    if let Some(next)=lifecycle.candidate(result,false,status,&mut log){
                        let prepared=match Sender::new().await{
                            Ok(sender)=>Receiver::new(next.config().osc.receive.clone()).map(|receiver|(receiver,sender)),
                            Err(e)=>Err(e),
                        };
                        match prepared{
                            Ok(pair) if !*stop.borrow() && status.midi.activate(lifecycle.router.take())=>{
                                sockets=Some(pair);
                                applied=Some(lifecycle.applied(status,&mut log,next));
                            }
                            Ok(_) if *stop.borrow()=>break,
                            Ok(_)=>lifecycle.failure(false,io::Error::other("MIDI selection expired"),status,&mut log),
                            Err(error)=>lifecycle.failure(false,error,status,&mut log),
                        }
                    }
                }
            }
        }
    }
    status.phase_with(
        "Exiting".into(),
        Some(serde_json::json!({"code":"phase.exiting"})),
    );
    let start = lifecycle.exit_start.unwrap_or_else(Instant::now);
    let (deadline, midi_deadline) = exit_deadlines(start);
    #[cfg(test)]
    EXIT_TRACE.with(|v| v.borrow_mut().push(start));
    #[cfg(test)]
    println!(
        "R04 shutdown S={start:?} now={:?} OBS={deadline:?} MIDI/Keyboard/HTTP={midi_deadline:?}",
        Instant::now()
    );
    drop(sockets);
    let (keyboard_released, released, http_released, ()) = tokio::join!(
        status.keyboard.shutdown(midi_deadline),
        status.midi.shutdown(midi_deadline),
        lifecycle.http.drain(midi_deadline),
        async {
            if let Ok(client) = Arc::try_unwrap(lifecycle.obs) {
                let _ = tokio::time::timeout_at(deadline.into(), client.shutdown()).await;
            }
        }
    );
    drop(lifecycle.rx);
    if http_released.is_err() {
        log.record("ERROR", "http", "Exit: release unconfirmed");
    }
    if !keyboard_released {
        log.record("ERROR", "keyboard", "Exit: release unconfirmed");
    }
    if !released {
        log.record(
            "ERROR",
            "midi",
            format_args!("Exit: release unconfirmed: {}", status.midi.snapshot()),
        );
    }
    log.finish(deadline.saturating_duration_since(Instant::now()));
    if let Some(worker) = lifecycle.worker {
        if worker.is_finished() {
            let _ = worker.join();
        } else {
            let _ = lifecycle
                .done
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map(|_| worker.join());
        }
    }
    http_released
}

fn obs_event(event: obs::Diagnostic, log: &mut Log) {
    match event {
        obs::Diagnostic::Failed(error, count) => log.record(
            "WARN",
            "obs",
            format_args!("{error:?} {} count={count}", error.description()),
        ),
        obs::Diagnostic::Recovered => log.record("INFO", "obs", "connection recovered"),
    }
}
type Prepared = (
    ValidatedConfig,
    String,
    io::Result<Option<crate::midi::Router>>,
);
type Candidate = (u64, u64, Result<Option<Prepared>, ApplyError>);
enum Work {
    Reload,
    Save(String, tokio::sync::oneshot::Sender<io::Result<()>>),
    Apply(
        String,
        Option<startup::Edit>,
        chainhub::config::key_output::Capability,
    ),
}
fn exit_deadlines(start: Instant) -> (Instant, Instant) {
    (
        start + Duration::from_secs(1),
        start + Duration::from_secs(2),
    )
}
#[cfg(test)]
thread_local! {
    static EXIT_FAULT: std::cell::RefCell<Option<(bool,watch::Sender<bool>)>> = const { std::cell::RefCell::new(None) };
    static EXIT_TRACE: std::cell::RefCell<Vec<Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}
#[cfg(test)]
fn inject_exit(after_install: bool) -> bool {
    EXIT_FAULT.with(|fault| {
        let mut f = fault.borrow_mut();
        if f.as_ref().is_some_and(|(stage, _)| *stage == after_install) {
            f.take().unwrap().1.send_replace(true);
            return true;
        }
        false
    })
}
struct Lifecycle {
    exit_start: Option<Instant>,
    inputs: crate::inputs::Control,
    http: Arc<chainhub::config::http::Pool>,
    keyboard: Option<mpsc::Receiver<crate::keyboard::Ticket>>,
    router: Option<crate::midi::Router>,
    obs: Arc<obs::Client>,
    diagnostics: mpsc::Receiver<obs::Diagnostic>,
    midi_tx: mpsc::Sender<String>,
    midi_rx: mpsc::Receiver<String>,
    revision: String,
    folder: PathBuf,
    reload: mpsc::Receiver<Request>,
    tx: mpsc::Sender<Candidate>,
    rx: mpsc::Receiver<Candidate>,
    request: u64,
    generation: u64,
    worker: Option<thread::JoinHandle<()>>,
    saving: bool,
    reply: Option<ApplyReply>,
    done: std::sync::mpsc::Receiver<()>,
    phase: String,
}
impl Lifecycle {
    fn new(folder: PathBuf, reload: mpsc::Receiver<Request>) -> Self {
        let (midi_tx, midi_rx) = mpsc::channel(32);
        let (tx, rx) = mpsc::channel(1);
        let (events, diagnostics) = mpsc::channel(8);
        Self {
            exit_start: None,
            inputs: Default::default(),
            keyboard: None,
            http: Arc::default(),
            router: None,
            obs: Arc::new(obs::Client::new(move |event| {
                let _ = events.try_send(event);
            })),
            midi_tx,
            midi_rx,
            diagnostics,
            revision: String::new(),
            folder,
            reload,
            tx,
            rx,
            request: 0,
            generation: 0,
            worker: None,
            saving: false,
            reply: None,
            done: std::sync::mpsc::channel().1,
            phase: "Starting".into(),
        }
    }
    fn prepare(&mut self, status: &Status, initial: bool, op: Request) {
        if matches!(op, Request::Reload) {
            status.inputs.invalidate();
            self.inputs.close(&status.inputs);
        }
        if status.config_busy() || self.inputs.active() {
            match op {
                Request::Save { reply, .. } => {
                    let _ = reply.send(Err(io::Error::other("busy")));
                }
                Request::Apply { reply, .. } => {
                    let _ = reply.send(Err(ApplyError::Busy));
                }
                Request::Reload => {}
            }
            return;
        }
        self.saving = matches!(
            &op,
            Request::Save { .. } | Request::Apply { json: Some(_), .. }
        );
        let work = match op {
            Request::Apply {
                capability,
                base_generation,
                revision,
                json,
                reply,
            } => {
                if base_generation != self.generation {
                    let _ = reply.send(Err(ApplyError::Conflict));
                    return;
                }
                self.reply = Some(reply);
                Work::Apply(revision, json, capability)
            }
            Request::Reload => Work::Reload,
            Request::Save {
                base_generation,
                json,
                reply,
            } => {
                if base_generation != self.generation {
                    let _ = reply.send(Err(io::Error::other("stale generation")));
                    return;
                }
                Work::Save(json, reply)
            }
        };
        self.request += 1;
        status.config_busy.store(true, Ordering::Release);
        let (request, generation) = (self.request, self.generation);
        let path = self.folder.clone();
        let midi = status.midi.clone();
        let keyboard = status.keyboard.clone();
        let tx = self.tx.clone();
        status.phase_with(format!("{} | preparing request {request}", self.phase),Some(serde_json::json!({"code":"phase.preparing","args":{"phase":self.phase,"request":request.to_string()}})));
        let (end, done) = std::sync::mpsc::channel();
        self.done = done;
        match thread::Builder::new()
            .name("ChainHub config".into())
            .spawn(move || {
                let candidate = match work {
                    Work::Apply(revision, json, capability) => midi
                        .prepare_for(&path, Some(&revision), json, capability)
                        .map(Some),
                    Work::Reload => (|| {
                        if initial && !path.join("config.json").try_exists()? {
                            startup::load(&path)?;
                        }
                        midi.prepare(&path, None, None).map(Some).map_err(|_| {
                            io::Error::other("設定を読み込めません。設定ファイルを確認してください")
                        })
                    })()
                    .map_err(ApplyError::Prepare),
                    Work::Save(json, reply) => {
                        let result = midi.save_without_apply(&path, &json);
                        let outcome = result
                            .as_ref()
                            .map(|_| None)
                            .map_err(|e| io::Error::new(e.kind(), e.to_string()));
                        let _ = reply.send(result);
                        outcome.map_err(ApplyError::Prepare)
                    }
                };
                let candidate = candidate.map(|c| {
                    c.map(|(config, revision)| {
                        let router = crate::midi::Router::prepare(&config).and_then(|router| {
                            if let Err(e) = keyboard.prepare(&config, generation + 1)
                                && generation != 0
                            {
                                return Err(e);
                            }
                            Ok(router)
                        });
                        (config, revision, router)
                    })
                });
                let _ = tx.try_send((request, generation, candidate));
                let _ = end.send(());
            }) {
            Ok(worker) => self.worker = Some(worker),
            Err(error) => {
                let _ = self
                    .tx
                    .try_send((request, generation, Err(ApplyError::Prepare(error))));
            }
        }
    }
    fn failure(&mut self, running: bool, error: io::Error, status: &Status, log: &mut Log) {
        status.keyboard.discard();
        status.midi.discard();
        self.router = None;
        status
            .config_busy
            .store(self.worker.is_some(), Ordering::Release);
        log.record(
            "ERROR",
            "config",
            format_args!(
                "request={} generation={} {error}",
                self.request, self.generation
            ),
        );
        self.phase = if running {
            format!(
                "Receiving | generation {} | reload failed: {error}",
                self.generation
            )
        } else {
            if self.generation == 0 {
                format!("Error: {error} | no applied generation")
            } else {
                format!("Error: {error} | retained generation {}", self.generation)
            }
        };
        let mut args = serde_json::json!({"reason":error.to_string()});
        if running || self.generation != 0 {
            args["generation"] = self.generation.to_string().into();
        }
        let code = if running {
            "phase.receiving_reload"
        } else if self.generation == 0 {
            "phase.inactive_error"
        } else {
            "phase.retained"
        };
        status.phase_with(
            self.phase.clone(),
            Some(serde_json::json!({"code":code,"args":args})),
        );
        if self.worker.is_none()
            && let Some(reply) = self.reply.take()
        {
            let _ = reply.send(Err(ApplyError::Switch(
                error.to_string(),
                self.revision.clone(),
            )));
        }
    }
    fn candidate(
        &mut self,
        (id, base, result): Candidate,
        running: bool,
        status: &Status,
        log: &mut Log,
    ) -> Option<ValidatedConfig> {
        self.worker.take();
        if (id, base) != (self.request, self.generation) {
            status.keyboard.discard();
            status.midi.discard();
            status.config_busy.store(false, Ordering::Release);
            if let Some(reply) = self.reply.take() {
                // The write may have completed before a receiver failure
                // invalidated this candidate. Keep its exact revision.
                match result {
                    Ok(Some((_, revision, _))) => {
                        let _ =
                            reply.send(Err(ApplyError::Switch("stale request".into(), revision)));
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                    Ok(None) => {} // no confirmed publication: outcome unknown
                }
            }
            return None;
        }
        match result {
            Ok(None) => {
                status.config_busy.store(false, Ordering::Release);
                status.state.lock().unwrap().disk_result = "saved";
                log.record("INFO", "config", "saved without applying");
                status.phase(self.phase.clone());
                None
            }
            Ok(Some((c, revision, router))) => {
                self.revision = revision;
                match router {
                    Ok(r) => self.router = r,
                    Err(e) => {
                        self.failure(running, e, status, log);
                        return None;
                    }
                }
                status.state.lock().unwrap().disk_result = "validated";
                status.phase_with(
                    format!("{} | switching", self.phase),
                    Some(serde_json::json!({"code":"phase.switching","args":{"phase":self.phase}})),
                );
                Some(c)
            }
            Err(e) => {
                if let Some(reply) = self.reply.take() {
                    status.config_busy.store(false, Ordering::Release);
                    if matches!(e, ApplyError::Prepare(_)) {
                        status.state.lock().unwrap().disk_result = if self.saving {
                            "save failed"
                        } else {
                            "read failed"
                        };
                    }
                    if !matches!(e, ApplyError::Conflict) {
                        log.record("ERROR", "config", format_args!("request={id} {e:?}"));
                    }
                    status.phase(self.phase.clone());
                    let _ = reply.send(Err(e));
                    return None;
                }
                let ApplyError::Prepare(e) = e else {
                    unreachable!()
                };
                if self.saving {
                    status.config_busy.store(false, Ordering::Release);
                    status.state.lock().unwrap().disk_result = "save failed";
                    log.record("ERROR", "config", format_args!("save failed: {e}"));
                    status.phase_with(format!("{} | save failed: {e}", self.phase),Some(serde_json::json!({"code":"phase.phase_save_failed","args":{"phase":self.phase,"reason":e.to_string()}})));
                } else {
                    status.state.lock().unwrap().disk_result = "read or validation failed";
                    self.failure(running, e, status, log);
                }
                None
            }
        }
    }
    fn applied(
        &mut self,
        status: &Status,
        log: &mut Log,
        config: ValidatedConfig,
    ) -> Arc<ValidatedConfig> {
        let config = Arc::new(config);
        self.generation += 1;
        self.phase = format!("Receiving | generation {}", self.generation);
        log.record(
            "INFO",
            "config",
            format_args!(
                "applied request={} generation={}",
                self.request, self.generation
            ),
        );
        {
            let mut state = status.state.lock().unwrap();
            state.generation = self.generation;
            self.obs
                .apply(self.generation, config.config().obs.connection());
            state.obs = self.obs.monitor();
            state.obs_failure = None;
            state.applied = Some(config.clone());
            status.keyboard.publish(self.generation);
            state.phase = self.phase.clone();
            state.phase_detail = Some(
                serde_json::json!({"code":"phase.receiving","args":{"generation":self.generation.to_string()}}),
            );
            status.config_busy.store(false, Ordering::Release);
        }
        status.changed();
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(Ok((self.generation, self.revision.clone())));
        }
        config
    }
}

struct Dispatch<'a> {
    observed: Option<crate::inputs::history::Arrival>,
    stamp: u64,
    indices: std::slice::Iter<'a, usize>,
    input: Rc<[Value]>,
    seen: HashSet<ChainId>,
    targets: Vec<ChainId>,
    scanned: bool,
}
#[cfg(test)]
pub(crate) fn dispatch_test_datagram(
    config: &ValidatedConfig,
    engine: &mut Engine<'_>,
    log: &mut Log,
    packet: &[u8],
) {
    let mut dispatch = Dispatch::new(config, osc::decode(packet).unwrap());
    while !dispatch.step(config, engine, log) {}
}
impl<'a> Dispatch<'a> {
    fn new(config: &'a ValidatedConfig, message: osc::Message) -> Self {
        Self {
            stamp: 0,
            observed: None,
            indices: config.candidate_indices(&message.address).iter(),
            input: message.arguments.into(),
            seen: HashSet::new(),
            targets: Vec::new(),
            scanned: false,
        }
    }
    // Return true only when the next datagram may be read.
    fn step(&mut self, config: &ValidatedConfig, engine: &mut Engine<'_>, log: &mut Log) -> bool {
        if !engine.admission.accepts(self.stamp) {
            return true;
        }
        if !self.scanned {
            if let Some(&i) = self.indices.next() {
                let trigger = &config.config().triggers[i];
                if trigger.condition.accepts(&self.input) {
                    log.record("INFO", "trigger", format_args!("match {:?}", trigger.id()));
                    if self.seen.insert(trigger.chain_id) {
                        self.targets.push(trigger.chain_id);
                    }
                } else if config.config().log_mode == LogMode::Debug {
                    log.record(
                        "DEBUG",
                        "trigger",
                        format_args!("no match {:?}", trigger.id()),
                    );
                }
                return false;
            }
            self.scanned = true;
            if self.targets.is_empty() && config.config().log_mode == LogMode::Debug {
                log.record("DEBUG", "trigger", "no match")
            }
            return self.targets.is_empty();
        }
        if let Some(id) = self.targets.pop() {
            engine.request_from(id, self.input.clone(), log, None, self.observed)
        }
        self.targets.is_empty()
    }
}

#[allow(clippy::too_many_arguments)]
async fn listen(
    receiver: &mut Receiver,
    sender: &Sender,
    config: &ValidatedConfig,
    log: &mut Log,
    status: &Status,
    stop: &mut watch::Receiver<bool>,
    halt: &mut mpsc::Receiver<()>,
    lifecycle: &mut Lifecycle,
    sequence: &mut (uuid::Uuid, u64),
) -> io::Result<Option<ValidatedConfig>> {
    let debug = config.config().log_mode == LogMode::Debug;
    let mut buffer = vec![0; 65536];
    let mut engine = Engine::resume(config, sequence.0, sequence.1);
    engine.admission = status.inputs.admission.clone();
    engine.attach_obs(lifecycle.obs.clone(), lifecycle.generation);
    if config.config().http.enabled {
        engine.http = Some(lifecycle.http.clone())
    }
    engine.midi = Some(status.midi.clone());
    engine.keyboard = Some(status.keyboard.clone());
    let has_output = status.keyboard.has_output();
    #[cfg(feature = "trial")]
    let mut key_expiry = has_output.then(|| {
        Instant::now() + Duration::from_millis(crate::trial::sample().remaining_ms.into())
    });
    let mut completing = false;
    let mut terminal = None;
    let mut dispatch = None;
    let mut candidate = None;
    let mut midi_pending = false;
    use futures_util::FutureExt;
    let result = 'service: loop {
        let batch = Instant::now();
        for _ in 0..32 {
            #[cfg(test)]
            if inject_exit(false) {
                break 'service Err(io::Error::other("test receiver failure"));
            }
            if *stop.borrow() || stop.has_changed().is_err() {
                break 'service Ok(None);
            }
            if halt.try_recv().is_ok() {
                engine.stop("tray", || *stop.borrow(), log);
                if *stop.borrow() {
                    break 'service Ok(None);
                }
            }
            if let Ok(op) = lifecycle.reload.try_recv() {
                lifecycle.prepare(status, false, op);
            }
            if let Some(result) = candidate.take().or_else(|| lifecycle.rx.try_recv().ok())
                && let Some(next) = lifecycle.candidate(result, true, status, log)
            {
                if !status.keyboard.before_switch() {
                    engine.cancel_key_waits(log);
                    lifecycle.failure(
                        true,
                        io::Error::other("Keyboard release unconfirmed"),
                        status,
                        log,
                    );
                    continue;
                }
                match receiver.rebind(next.config().osc.receive.clone()) {
                    Ok(()) if !*stop.borrow() => {
                        let mut switched = None;
                        if status.midi.activate_with(lifecycle.router.take(), || {
                            let now = Instant::now();
                            let end = now + Duration::from_millis(500);
                            switched = Some((now, end));
                            #[cfg(test)]
                            EXIT_TRACE.with(|v| v.borrow_mut().push(now));
                            engine.release_before_switch(now, end, log);
                        }) {
                            let (start, end) = switched.unwrap();
                            lifecycle.exit_start = Some(start);
                            #[cfg(test)]
                            println!(
                                "R04 installed after S={start:?} now={:?} Keyboard={end:?}",
                                Instant::now()
                            );
                            engine.finish_releases(log);
                            engine.invalidate_http(log);
                            #[cfg(test)]
                            if inject_exit(true) {
                                break 'service Err(io::Error::other("test retirement failure"));
                            }
                            if !status.keyboard.retire_output(end) {
                                break 'service Err(io::Error::other(
                                    "Keyboard worker exit unconfirmed",
                                ));
                            }
                            break 'service Ok(Some(next));
                        }
                        if let Err(e) = receiver.rebind(config.config().osc.receive.clone()) {
                            break 'service Err(e);
                        }
                        lifecycle.failure(
                            true,
                            io::Error::other("MIDI selection expired"),
                            status,
                            log,
                        );
                    }
                    Ok(()) => break 'service Ok(None),
                    Err(error) if receiver.connected() => {
                        let recovery =
                            if config.config().osc.receive.port == next.config().osc.receive.port {
                                "old receiver restored"
                            } else {
                                "old receiver retained"
                            };
                        lifecycle.failure(
                            true,
                            io::Error::other(format!("{error}; {recovery}")),
                            status,
                            log,
                        )
                    }
                    Err(error) => break 'service Err(error),
                }
                engine.cancel_key_waits(log);
                status.keyboard.switch_failed();
            }
            let mut progress = lifecycle.inputs.service(status, lifecycle.generation);
            if has_output {
                status.keyboard.service_output();
                #[cfg(feature = "trial")]
                if key_expiry.is_some() && crate::trial::sample().remaining_ms == 0 {
                    status.keyboard.expire_output();
                    key_expiry = None;
                }
                progress |= engine.poll_keys(log);
            }
            if let Some(rx) = &mut lifecycle.keyboard
                && let Ok(ticket) = rx.try_recv()
            {
                status
                    .keyboard
                    .accept(ticket, lifecycle.generation, config, &mut engine, log);
                progress = true;
            }
            if let Ok(event) = lifecycle.diagnostics.try_recv() {
                obs_event(event, log);
                progress = true;
            }
            if let Ok(event) = lifecycle.midi_rx.try_recv() {
                log.record("WARN", "midi", event);
                progress = true;
            }
            if completing || status.midi.completed.notified().now_or_never().is_some() {
                completing = engine.finish_midi(log);
                progress |= completing;
            }
            if engine.has_obs() && terminal.is_none() {
                terminal = engine.next_obs().now_or_never();
            }
            if let Some(done) = terminal.take() {
                engine.finish_obs(done, log);
                progress = true;
            }
            if engine.http.is_some() {
                progress |= engine.poll_http(log);
            }
            if lifecycle.inputs.retrying() {
                dispatch = None;
            } else if lifecycle.inputs.draining {
                dispatch = None;
                lifecycle
                    .inputs
                    .drain(&status.inputs, || receiver.discard(&mut buffer));
                progress = true;
            } else if dispatch.is_none() {
                match receiver.try_recv(&mut buffer) {
                    Ok((n, peer)) => {
                        let arrival = engine.admission.history().arrival();
                        progress = true;
                        status.received.fetch_add(1, Ordering::Relaxed);
                        match osc::decode(&buffer[..n]) {
                            Ok(message) => {
                                if let Some(at) = arrival {
                                    engine.admission.history().osc(at, peer, &buffer[..n]);
                                }
                                if debug && !config.config().http.enabled {
                                    log.record(
                                        "DEBUG",
                                        "osc",
                                        format_args!(
                                            "from={peer} address={:?} arguments={:?}",
                                            message.address, message.arguments
                                        ),
                                    )
                                }
                                let mut cursor = Dispatch::new(config, message);
                                cursor.observed = arrival;
                                cursor.stamp = engine.admission.stamp();
                                dispatch = Some(cursor);
                            }
                            Err(e) => {
                                status.invalid.fetch_add(1, Ordering::Relaxed);
                                log.record("WARN", "osc", e);
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) if e.raw_os_error() == Some(10040) => {
                        log.record("WARN", "osc", "truncated datagram");
                        progress = true;
                    }
                    Err(e) => break 'service Err(e),
                }
            }
            if let Some(cursor) = &mut dispatch {
                progress = true;
                if cursor.step(config, &mut engine, log) {
                    dispatch = None;
                }
            }
            if midi_pending {
                use crate::midi::Step;
                let (step, source, observed) = status.midi.step_observed(lifecycle.generation);
                match step {
                    Step::Idle => midi_pending = false,
                    Step::Continue => progress = true,
                    Step::Request(root, args, len) => {
                        if let Some(serial) = source {
                            engine.request_from(
                                root,
                                Rc::from(&args.map(Value::Int32)[..len]),
                                log,
                                Some(serial),
                                observed,
                            );
                        }
                        progress = true;
                    }
                }
            } else if config.config().midi.enabled
                && status.midi.wake.notified().now_or_never().is_some()
            {
                midi_pending = true;
                progress = true;
            }
            let now = Instant::now();
            if engine.deadline().is_some_and(|d| d <= now) {
                engine.expire(now, log);
                progress = true
            }
            if engine.has_pending_send() {
                tokio::select! {biased;
                    readiness=sender.writable()=>{
                        engine.writable(|bytes,target|readiness.and_then(|_|sender.try_packet(bytes,target)),log);
                        progress=true;
                    }
                    _=std::future::ready(())=>{}
                }
            }
            if engine.has_ready() {
                engine.step(
                    Instant::now(),
                    || *stop.borrow(),
                    |bytes, target| sender.try_packet(bytes, target),
                    log,
                );
                progress = true
            }
            if let Some(error) = engine.obs_failure.take() {
                status.state.lock().unwrap().obs_failure = Some(error);
            }
            if let Some(text) = engine.obs_cancel.take() {
                status.state.lock().unwrap().obs_cancel = Some(text);
            }
            status
                .active
                .store(engine.active_count() as u64, Ordering::Relaxed);
            if !progress {
                let deadline = engine
                    .deadline()
                    .into_iter()
                    .chain(engine.http_deadline())
                    .chain(lifecycle.inputs.deadline())
                    .chain(if has_output {
                        status.keyboard.reset_deadline()
                    } else {
                        None
                    })
                    .min();
                #[cfg(feature = "trial")]
                let deadline = deadline.into_iter().chain(key_expiry).min();
                let writing = engine.has_pending_send();
                let observing = engine.has_obs();
                tokio::select! {biased;
                    _=stop.changed()=>break 'service Ok(None),
                    Some(())=halt.recv()=>engine.stop("tray",||*stop.borrow(),log),
                    Some(op)=lifecycle.reload.recv()=>lifecycle.prepare(status,false,op),
                    Some(result)=lifecycle.rx.recv()=>candidate=Some(result),
                    // Wake only: leave all tickets in the bounded FIFO until
                    // stop and configuration barriers have been serviced.
                    _=status.keyboard.notified()=>{},
                    _=status.inputs.wake.notified()=>{},
                    Some(event)=lifecycle.diagnostics.recv()=>obs_event(event,log),
                    Some(event)=lifecycle.midi_rx.recv()=>log.record("WARN","midi",event),
                    _=status.midi.wake.notified(),if config.config().midi.enabled=>midi_pending=true,
                    done=engine.next_obs(),if observing=>terminal=Some(done),
                    _=status.midi.completed.notified()=>completing=true,
                    _=lifecycle.http.changed.notified(),if engine.http.is_some()=>{},
                    result=receiver.readable(),if !lifecycle.inputs.draining=>if let Err(e)=result{break 'service Err(e)},
                    _=async{tokio::time::sleep_until(deadline.unwrap().into()).await},if deadline.is_some()=>{},
                    result=sender.writable(),if writing=>if let Err(e)=result{engine.writable(|_,_|Err(e),log)},
                }
            }
            if batch.elapsed() >= Duration::from_millis(1) {
                break;
            }
        }
        tokio::task::yield_now().await;
    };
    if result.is_err() {
        lifecycle.inputs.failed(&status.inputs)
    } else {
        lifecycle.inputs.close(&status.inputs)
    }
    engine.invalidate_http(log);
    status.keyboard.close();
    if !matches!(&result, Ok(Some(_))) {
        // A failed retirement after install already consumed the release
        // opportunity. Never open a second window on the new generation.
        if lifecycle.exit_start.is_none() {
            let start = Instant::now();
            lifecycle.exit_start = Some(start);
            #[cfg(test)]
            EXIT_TRACE.with(|v| v.borrow_mut().push(start));
            engine.release_before_switch(start, exit_deadlines(start).0, log);
        }
        status.midi.pause();
        engine.finish_releases(log);
    }
    engine.terminate(
        if result.is_err() {
            "receiver failure"
        } else if matches!(&result, Ok(Some(_))) {
            "reload"
        } else {
            "exit"
        },
        log,
    );
    if let Some(text) = engine.obs_cancel.take() {
        status.state.lock().unwrap().obs_cancel = Some(text);
    }
    status.active.store(0, Ordering::Relaxed);
    *sequence = engine.sequence();
    result
}

#[cfg(test)]
pub(crate) mod obs_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use chainhub::config::Receive;
    use std::net::UdpSocket;

    #[test]
    fn loss_after_empty_wake_clears_tooltip_without_more_input() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let (notify, events) = std::sync::mpsc::channel();
        let status = Status::new(move || notify.send(()).unwrap());
        let health = status.clone();
        let mut log = Log::open(dir.clone(), move |e| health.log_error(e)).unwrap();
        let changed = status.clone();
        log.on_drop = Box::new(move || changed.changed());
        status.state.lock().unwrap().metrics = Some(log.metrics());
        status.phase("Receiving".into());
        let observe = || {
            events.recv_timeout(Duration::from_secs(2)).unwrap();
            status.acknowledge();
            status.tooltip()
        };
        assert_eq!(observe(), "Receiving");
        let (entered, paused) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        // Model a redundant wake whose original loss was already summarized.
        log.gate_empty_summary(move || {
            entered.send(()).unwrap();
            resume.recv().unwrap();
        });
        paused.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(log.metrics().snapshot(), (0, 0, 0, false));
        log.record("WARN", "osc", "x".repeat(1024 * 1024));
        assert_eq!(observe(), "Receiving | logs dropped");
        release.send(()).unwrap();
        assert_eq!(observe(), "Receiving");
        assert_eq!(log.metrics().snapshot(), (0, 0, 1, false));
        let text = std::fs::read_to_string(dir.join("chainhub.log")).unwrap();
        assert_eq!(text.matches("omitted=1 reason=detail_budget").count(), 1);
        assert!(log.finish(Duration::from_secs(1)));
        assert!(events.try_recv().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn save_busy_stale_and_late_completion_never_apply() {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let old = startup::load(&folder).unwrap().to_json().unwrap();
        let next = old.replace("19000", "19001");
        let status = Status::new(|| {});
        let mut log = Log::open(folder.join("logs"), |_| {}).unwrap();
        let (_tx, reload) = mpsc::channel(1);
        let mut life = Lifecycle::new(folder.clone(), reload);
        life.applied(&status, &mut log, startup::read(&folder).unwrap());
        let save = |base| {
            let (reply, rx) = tokio::sync::oneshot::channel();
            (
                Request::Save {
                    base_generation: base,
                    json: next.clone(),
                    reply,
                },
                rx,
            )
        };
        let (op, reply) = save(0);
        life.prepare(&status, false, op);
        assert!(
            reply
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("stale")
        );
        assert_eq!(startup::read(&folder).unwrap().to_json().unwrap(), old);
        let (op, saved) = save(1);
        life.prepare(&status, false, op);
        let (op, busy) = save(1);
        life.prepare(&status, false, op);
        assert!(
            busy.await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("busy")
        );
        saved.await.unwrap().unwrap();
        let result = life.rx.recv().await.unwrap();
        assert!(life.candidate(result, true, &status, &mut log).is_none());
        assert_eq!(life.generation, 1);
        // Exit closes the result receiver. Even if the OS finishes publishing
        // the accepted save, there is no path from the worker to the engine.
        let (op, saved) = save(1);
        life.prepare(&status, false, op);
        let worker = life.worker.take().unwrap();
        drop(life);
        saved.await.unwrap().unwrap();
        worker.join().unwrap();
        assert_eq!(startup::read(&folder).unwrap().to_json().unwrap(), next);
        assert!(log.finish(Duration::from_secs(1)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn exit_and_completed_candidate_in_both_orders() {
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let mut raw = chainhub::config::RawConfig::default();
        raw.osc.receive.port = port.try_into().unwrap();
        let cfg = raw.validate().unwrap();
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut log = Log::open(folder.clone(), |_| {}).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config.json"), cfg.to_json().unwrap()).unwrap();
        for exit_first in [true, false] {
            let status = Status::new(|| {});
            let (_halt, mut halt) = mpsc::channel(1);
            let (_reload, reload) = mpsc::channel(1);
            let mut life = Lifecycle::new(folder.clone(), reload);
            status.midi.prepare(&folder, None, None).unwrap();
            assert!(status.midi.activate(None));
            status.midi.prepare(&folder, None, None).unwrap();
            life.applied(
                &status,
                &mut log,
                ValidatedConfig::from_json(&cfg.to_json().unwrap()).unwrap(),
            );
            let (exit, mut stop) = watch::channel(false);
            let mut rx = Receiver::new(cfg.config().osc.receive.clone()).unwrap();
            let tx = Sender::new().await.unwrap();
            let mut seq = (uuid::Uuid::new_v4(), 123);
            life.tx
                .try_send((
                    0,
                    1,
                    Ok(Some((
                        ValidatedConfig::from_json(&cfg.to_json().unwrap()).unwrap(),
                        String::new(),
                        Ok(None),
                    ))),
                ))
                .unwrap();
            if exit_first {
                exit.send_replace(true);
            }
            let next = listen(
                &mut rx, &tx, &cfg, &mut log, &status, &mut stop, &mut halt, &mut life, &mut seq,
            )
            .await
            .unwrap();
            assert_eq!(next.is_some(), !exit_first);
            if let Some(next) = next {
                life.applied(&status, &mut log, next);
                exit.send_replace(true);
                assert!(
                    listen(
                        &mut rx, &tx, &cfg, &mut log, &status, &mut stop, &mut halt, &mut life,
                        &mut seq
                    )
                    .await
                    .unwrap()
                    .is_none()
                );
            }
            assert_eq!(life.generation, if exit_first { 1 } else { 2 });
            assert_eq!(seq.1, 123);
        }
        assert!(log.finish(Duration::from_secs(1)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn menu_separates_current_faults_from_history_and_keeps_tooltip() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let log = Log::open(dir.clone(), |_| {}).unwrap();
        let status = Status::new(|| {});
        status.state.lock().unwrap().metrics = Some(log.metrics());
        status.phase(
            "Receiving | generation 7 | reload failed: bad port | preparing request 9".into(),
        );
        status.config_busy.store(true, Ordering::Release);
        status.log_error(Some(io::Error::other("access denied")));
        let menu = status.menu();
        assert!(menu.busy);
        assert_eq!(menu.summary, "Receiving | reload failed | log error");
        assert_eq!(
            status.tooltip(),
            "Receiving | reload failed | log write failed"
        );
        assert_eq!(
            menu.details,
            [
                "Receiving",
                "generation 7",
                "reload failed: bad port",
                "preparing request 9",
                "received: 0",
                "invalid: 0",
                "active: 0",
                "log error: access denied",
                "disk: unread",
                "log queue: 0/1024 0/1048576 B",
                "log: write_failed",
            ]
        );
        status.log_error(None);
        status.phase("Error: bind failed | retained generation 7".into());
        let menu = status.menu();
        assert_eq!(menu.summary, "Error");
        assert_eq!(menu.details[1], "retained generation 7");
        assert_eq!(
            menu.details.last().unwrap(),
            "last log fault: access denied"
        );
        assert_eq!(
            status.tooltip(),
            "Error: bind failed | retained generation 7"
        );
        status.phase("Receiving | generation 8".into());
        assert_eq!(status.menu().summary, "Receiving");
        assert_eq!(status.tooltip(), "Receiving");
        assert!(log.finish(Duration::from_secs(1)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tooltip_contains_health_while_menu_reads_current_counters() {
        let status = Status::new(|| {});
        status.phase("Receiving".into());
        for n in [1, 9] {
            status.received.store(n, Ordering::Relaxed);
            status.invalid.store(n, Ordering::Relaxed);
            status.active.store(n, Ordering::Relaxed);
            status.drops.store(n, Ordering::Relaxed);
            assert_eq!(status.tooltip(), "Receiving | logs dropped");
            assert_eq!(
                status.menu().details.join(" | "),
                format!("Receiving | received: {n} | invalid: {n} | active: {n} | log drops: {n}")
            );
        }
        status.log_error(Some(io::Error::other("write failed")));
        for phase in ["Receiving", "Error: invalid schema", "Error: port in use"] {
            status.phase(phase.into());
            assert_eq!(
                status.tooltip(),
                format!("{phase} | log error: write failed | logs dropped")
            );
        }
    }

    #[test]
    fn stop_boundaries_do_not_discard_unaccepted_targets() {
        use chainhub::config::{Action, Chain, Match, RawConfig, Trigger};
        use chainhub::value::ValueSource;
        let mut raw = RawConfig::default();
        for name in ["a", "b"] {
            let mut chain = Chain::new(name.into());
            chain.actions.push(Action::Wait {
                duration_ms: ValueSource::Fixed {
                    value: Value::Int32(1000),
                },
            });
            let mut t = Trigger::new(name.into(), "/go".into(), chain.id());
            raw.triggers.push(t.clone());
            t = Trigger::new(name.into(), "/go".into(), chain.id());
            t.condition = Match::AddressOnly {
                address: "/go".into(),
            };
            raw.triggers.push(t);
            raw.chains.push(chain);
        }
        let mut stopper = Chain::new("stop".into());
        stopper.actions.push(Action::StopAllChains);
        let sid = stopper.id();
        raw.chains.push(stopper);
        let cfg = raw.validate().unwrap();
        // Learn, unlike Stop, invalidates the unaccepted suffix of a datagram.
        for steps in [0, 1, 5, 6] {
            let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            let mut log = Log::open(folder.clone(), |_| {}).unwrap();
            let mut engine = Engine::new(&cfg);
            let mut cursor = Dispatch::new(
                &cfg,
                osc::Message {
                    address: "/go".into(),
                    arguments: vec![],
                },
            );
            for _ in 0..steps {
                assert!(!cursor.step(&cfg, &mut engine, &mut log))
            }
            let before = (engine.sequence(), engine.counts());
            engine.admission.transition();
            engine.request(sid, Rc::from([]), &mut log);
            engine.admission.transition();
            assert!(cursor.step(&cfg, &mut engine, &mut log));
            assert_eq!((engine.sequence(), engine.counts()), before);
            assert!(log.finish(Duration::from_secs(1)));
            if folder.exists() {
                std::fs::remove_dir_all(folder).unwrap();
            }
        }
        for reason in ["exit", "reload"] {
            for steps in [1, 5, 6] {
                let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
                let mut log = Log::open(folder.clone(), |_| {}).unwrap();
                let mut engine = Engine::new(&cfg);
                let mut cursor = Dispatch::new(
                    &cfg,
                    osc::Message {
                        address: "/go".into(),
                        arguments: vec![],
                    },
                );
                for _ in 0..steps {
                    assert!(!cursor.step(&cfg, &mut engine, &mut log))
                }
                let before = engine.sequence();
                engine.terminate(reason, &mut log);
                while !cursor.step(&cfg, &mut engine, &mut log) {}
                assert_eq!(engine.sequence(), before);
                assert_eq!(engine.counts(), [0; 4]);
                assert!(log.finish(Duration::from_secs(1)));
                std::fs::remove_dir_all(folder).unwrap();
            }
        }
        for as_action in [false, true] {
            // 4 candidates (2 per Chain); step 5 closes the scan; step 6 accepts one.
            for (steps, remaining) in [(1, 2), (5, 2), (6, 1)] {
                let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
                let mut log = Log::open(dir.clone(), |e| panic!("{e:?}")).unwrap();
                let mut engine = Engine::new(&cfg);
                let message = || osc::Message {
                    address: "/go".into(),
                    arguments: vec![],
                };
                let mut cursor = Dispatch::new(&cfg, message());
                if as_action {
                    engine.request(sid, Rc::from([]), &mut log)
                }
                for _ in 0..steps {
                    assert!(!cursor.step(&cfg, &mut engine, &mut log))
                }
                if as_action {
                    engine.step(Instant::now(), || false, |_, _| panic!(), &mut log)
                } else {
                    engine.stop("tray", || false, &mut log)
                }
                assert_eq!(engine.counts(), [0; 4]);
                while !cursor.step(&cfg, &mut engine, &mut log) {}
                assert_eq!(engine.counts(), [remaining, remaining, 0, 0]);
                // Even a retained test cursor cannot submit work after Exit.
                let mut next = Dispatch::new(&cfg, message());
                next.step(&cfg, &mut engine, &mut log);
                engine.terminate("exit", &mut log);
                while !next.step(&cfg, &mut engine, &mut log) {}
                assert_eq!(engine.counts(), [0; 4]);
                assert!(log.finish(Duration::from_secs(1)));
                let file = dir.join("chainhub.log");
                let lines = std::fs::read_to_string(&file).unwrap();
                assert_eq!(lines.matches("message=\"match ").count(), 8);
                assert_eq!(
                    lines.matches(" started\"").count(),
                    2 + usize::from(as_action)
                );
                std::fs::remove_file(file).unwrap();
                std::fs::remove_dir(dir).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn invalid_packet_then_valid_packet_matches_only_the_valid_message() {
        let text = include_str!("../docs/phase1-technical-design.md")
            .split("```json")
            .nth(2)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let mut json: serde_json::Value = serde_json::from_str(text).unwrap();
        let output = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        json["osc"]["default_destination"]["port"] = output.local_addr().unwrap().port().into();
        json["chains"][0]["actions"] =
            serde_json::json!([{"kind":"osc","address":"/ok","arguments":[]}]);
        json["triggers"][0]["match"] = serde_json::json!({"mode":"exact","address":"/x","arguments":[{"type":"int32","value":1}]});
        let config = ValidatedConfig::from_json(&json.to_string()).unwrap();
        let temporary = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = temporary.local_addr().unwrap();
        drop(temporary);
        let mut receiver = Receiver::new(Receive {
            port: addr.port().try_into().unwrap(),
            ..config.config().osc.receive.clone()
        })
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let folder = std::env::temp_dir().join(format!("ChainHub-{}", uuid::Uuid::new_v4()));
        let mut log = Log::open(folder.clone(), |e| panic!("{e:?}")).unwrap();
        let status = Status::new(|| {});
        let (exit, mut stop) = watch::channel(false);
        let (_halt_tx, mut halt) = mpsc::channel(1);
        let driver = async {
            sender.send_to(b"/x\0\0,i\0\0\0\0\0\x01junk", addr).unwrap();
            sender.send_to(b"/x\0\0,i\0\0\0\0\0\x01", addr).unwrap();
            let mut bytes = [0; 32];
            let (size, _) =
                tokio::time::timeout(Duration::from_secs(2), output.recv_from(&mut bytes))
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(&bytes[..size], b"/ok\0,\0\0\0");
            exit.send_replace(true);
        };
        let (_reload, reload_rx) = mpsc::channel(1);
        let mut lifecycle = Lifecycle::new(folder.clone(), reload_rx);
        let mut sequence = (uuid::Uuid::new_v4(), 0);
        let output_socket = Sender::new().await.unwrap();
        let (result, ()) = tokio::join!(
            listen(
                &mut receiver,
                &output_socket,
                &config,
                &mut log,
                &status,
                &mut stop,
                &mut halt,
                &mut lifecycle,
                &mut sequence
            ),
            driver
        );
        result.unwrap();
        assert_eq!(status.invalid.load(Ordering::Relaxed), 1);
        assert!(log.finish(Duration::from_secs(1)));
        let file = folder.join("chainhub.log");
        let lines = std::fs::read_to_string(&file).unwrap();
        assert!(lines.contains("trailing bytes"));
        assert_eq!(lines.matches("message=\"match ").count(), 1);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
