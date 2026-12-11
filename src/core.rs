use crate::{engine::Engine, logging::Log, startup};
use chainhub::{
    config::{ChainId, LogMode, ValidatedConfig},
    osc,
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
use tokio::sync::{mpsc, oneshot, watch};

struct State {
    phase: String,
    log_error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum StatusView {
    Tooltip,
    Menu,
}

pub struct Status {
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
        Arc::new(Self {
            state: Mutex::new(State {
                phase: "Starting".into(),
                log_error: None,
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
        self.state.lock().unwrap().phase = value;
        self.changed();
    }
    fn log_error(&self, e: io::Error) {
        self.state.lock().unwrap().log_error = Some(e.to_string());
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
    pub fn text(&self, view: StatusView) -> String {
        let state = self.state.lock().unwrap();
        let mut text = state.phase.clone();
        if view == StatusView::Menu && state.phase.starts_with("Receiving") {
            text.push_str(&format!(
                " | received: {} invalid: {} active: {}",
                self.received.load(Ordering::Relaxed),
                self.invalid.load(Ordering::Relaxed),
                self.active.load(Ordering::Relaxed)
            ));
        }
        if let Some(e) = &state.log_error {
            text.push_str(&format!(" | log error: {e}"));
        }
        let drops = self.drops.load(Ordering::Relaxed);
        if drops != 0 {
            match view {
                StatusView::Menu => text.push_str(&format!(" | log drops: {drops}")),
                StatusView::Tooltip => text.push_str(" | logs dropped"),
            }
        }
        text
    }
}

pub fn start(
    status: Arc<Status>,
    mut halt: mpsc::Receiver<()>,
) -> io::Result<(watch::Sender<bool>, thread::JoinHandle<()>)> {
    let (exit, mut stop) = watch::channel(false);
    let worker = thread::Builder::new()
        .name("ChainHub core".into())
        .spawn(move || {
            match tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
            {
                Ok(rt) => rt.block_on(async {
                    let result = run(&status, &mut stop, &mut halt).await;
                    if let Err(e) = result {
                        status.phase(format!("Error: {e}"));
                        if !*stop.borrow() {
                            let _ = stop.changed().await;
                        }
                    }
                }),
                Err(e) => status.phase(format!("Runtime startup failed: {e}")),
            }
        })?;
    Ok((exit, worker))
}

async fn run(
    status: &Arc<Status>,
    stop: &mut watch::Receiver<bool>,
    halt: &mut mpsc::Receiver<()>,
) -> io::Result<()> {
    let folder = PathBuf::from(
        std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?,
    )
    .join("ChainHub");
    let log_status = status.clone();
    let mut log = Log::open(folder.join("logs"), move |err| log_status.log_error(err))?;
    let result: io::Result<()> = async {
        let (tx, rx) = oneshot::channel();
        thread::Builder::new()
            .name("ChainHub config".into())
            .spawn(move || {
                let _ = tx.send(startup::load(&folder));
            })?;
        let config = tokio::select! {biased;
            _=stop.changed()=>return Ok(()),
            candidate=rx=>candidate.map_err(io::Error::other)??,
        };
        let receiver = Receiver::new(config.config().osc.receive.clone())?;
        log.record("INFO", "receiver", "started");
        listen(&receiver, &config, &mut log, status, stop, halt).await
    }
    .await;
    if let Err(e) = &result {
        log.record("ERROR", "receiver", e);
        status.phase(format!("Error: {e}"));
        if !*stop.borrow() {
            let _ = stop.changed().await;
        }
    }
    status.phase("Exiting".into());
    log.finish(Duration::from_secs(1));
    Ok(())
}

struct Dispatch<'a> {
    indices: std::slice::Iter<'a, usize>,
    input: Rc<[Value]>,
    seen: HashSet<ChainId>,
    targets: Vec<ChainId>,
    scanned: bool,
}
impl<'a> Dispatch<'a> {
    fn new(config: &'a ValidatedConfig, message: osc::Message) -> Self {
        Self {
            indices: config.candidate_indices(&message.address).iter(),
            input: message.arguments.into(),
            seen: HashSet::new(),
            targets: Vec::new(),
            scanned: false,
        }
    }
    // Return true only when the next datagram may be read.
    fn step(&mut self, config: &ValidatedConfig, engine: &mut Engine<'_>, log: &mut Log) -> bool {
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
            engine.request(id, self.input.clone(), log)
        }
        self.targets.is_empty()
    }
}

async fn listen(
    receiver: &Receiver,
    config: &ValidatedConfig,
    log: &mut Log,
    status: &Status,
    stop: &mut watch::Receiver<bool>,
    halt: &mut mpsc::Receiver<()>,
) -> io::Result<()> {
    let debug = config.config().log_mode == LogMode::Debug;
    let mut buffer = vec![0; 65536];
    let sender = Sender::new().await?;
    let mut engine = Engine::new(config);
    let mut dispatch = None;
    status.phase("Receiving".into());
    let result = 'service: loop {
        let batch = Instant::now();
        for _ in 0..32 {
            if *stop.borrow() || stop.has_changed().is_err() {
                break 'service Ok(());
            }
            if halt.try_recv().is_ok() {
                engine.stop("tray", || *stop.borrow(), log);
                if *stop.borrow() {
                    break 'service Ok(());
                }
            }
            let mut progress = false;
            if dispatch.is_none() {
                match receiver.try_recv(&mut buffer) {
                    Ok((n, peer)) => {
                        progress = true;
                        status.received.fetch_add(1, Ordering::Relaxed);
                        match osc::decode(&buffer[..n]) {
                            Ok(message) => {
                                if debug {
                                    log.record(
                                        "DEBUG",
                                        "osc",
                                        format_args!(
                                            "from={peer} address={:?} arguments={:?}",
                                            message.address, message.arguments
                                        ),
                                    )
                                }
                                dispatch = Some(Dispatch::new(config, message));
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
            status
                .active
                .store(engine.active_count() as u64, Ordering::Relaxed);
            if status.drops.swap(log.dropped, Ordering::Relaxed) == 0 && log.dropped != 0 {
                status.changed();
            }
            if !progress {
                let deadline = engine.deadline();
                tokio::select! {biased;
                    _=stop.changed()=>break 'service Ok(()),
                    Some(())=halt.recv()=>engine.stop("tray",||*stop.borrow(),log),
                    result=receiver.readable()=>if let Err(e)=result{break 'service Err(e)},
                    _=async{tokio::time::sleep_until(deadline.unwrap().into()).await},if deadline.is_some()=>{},
                    result=sender.writable(),if engine.has_pending_send()=>if let Err(e)=result{engine.writable(|_,_|Err(e),log)},
                }
            }
            if batch.elapsed() >= Duration::from_millis(1) {
                break;
            }
        }
        tokio::task::yield_now().await;
    };
    engine.terminate(
        if result.is_err() {
            "receiver failure"
        } else {
            "exit"
        },
        log,
    );
    status.active.store(0, Ordering::Relaxed);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chainhub::config::Receive;
    use std::net::UdpSocket;

    #[test]
    fn tooltip_contains_health_while_menu_reads_current_counters() {
        let status = Status::new(|| {});
        status.phase("Receiving".into());
        for n in [1, 9] {
            status.received.store(n, Ordering::Relaxed);
            status.invalid.store(n, Ordering::Relaxed);
            status.active.store(n, Ordering::Relaxed);
            status.drops.store(n, Ordering::Relaxed);
            assert_eq!(status.text(StatusView::Tooltip), "Receiving | logs dropped");
            assert_eq!(
                status.text(StatusView::Menu),
                format!("Receiving | received: {n} invalid: {n} active: {n} | log drops: {n}")
            );
        }
        status.log_error(io::Error::other("write failed"));
        for phase in ["Receiving", "Error: invalid schema", "Error: port in use"] {
            status.phase(phase.into());
            assert_eq!(
                status.text(StatusView::Tooltip),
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
        for as_action in [false, true] {
            // 4 candidates (2 per Chain); step 5 closes the scan; step 6 accepts one.
            for (steps, remaining) in [(1, 2), (5, 2), (6, 1)] {
                let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
                let mut log = Log::open(dir.clone(), |e| panic!("{e}")).unwrap();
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
        let receiver = Receiver::new(Receive {
            port: addr.port().try_into().unwrap(),
            ..config.config().osc.receive.clone()
        })
        .unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let folder = std::env::temp_dir().join(format!("ChainHub-{}", uuid::Uuid::new_v4()));
        let mut log = Log::open(folder.clone(), |e| panic!("{e}")).unwrap();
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
        let (result, ()) = tokio::join!(
            listen(&receiver, &config, &mut log, &status, &mut stop, &mut halt),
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
