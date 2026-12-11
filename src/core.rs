use crate::{logging::Log, startup};
use chainhub::{
    config::{LogMode, ValidatedConfig},
    osc,
    transport::Receiver,
};
use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use tokio::sync::{oneshot, watch};

struct State {
    phase: String,
    log_error: Option<String>,
}

pub struct Status {
    state: Mutex<State>,
    drops: AtomicU64,
    received: AtomicU64,
    invalid: AtomicU64,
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
    pub fn text(&self) -> String {
        let state = self.state.lock().unwrap();
        let mut text = state.phase.clone();
        if state.phase.starts_with("Receiving") {
            text.push_str(&format!(
                " | received: {} invalid: {}",
                self.received.load(Ordering::Relaxed),
                self.invalid.load(Ordering::Relaxed)
            ));
        }
        if let Some(e) = &state.log_error {
            text.push_str(&format!(" | log error: {e}"));
        }
        let drops = self.drops.load(Ordering::Relaxed);
        if drops != 0 {
            text.push_str(&format!(" | log drops: {drops}"));
        }
        text
    }
}

pub fn start(status: Arc<Status>) -> io::Result<(watch::Sender<bool>, thread::JoinHandle<()>)> {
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
                    let result = run(&status, &mut stop).await;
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

async fn run(status: &Arc<Status>, stop: &mut watch::Receiver<bool>) -> io::Result<()> {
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
        status.phase("Receiving (A2)".into());
        log.record("INFO", "receiver", "started");
        listen(&receiver, &config, &mut log, status, stop).await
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

async fn listen(
    receiver: &Receiver,
    config: &ValidatedConfig,
    log: &mut Log,
    status: &Status,
    stop: &mut watch::Receiver<bool>,
) -> io::Result<()> {
    let debug = config.config().log_mode == LogMode::Debug;
    let mut buffer = vec![0; 65536];
    loop {
        let received = tokio::select! {biased; _=stop.changed()=>return Ok(()),r=receiver.recv(&mut buffer)=>r};
        let (n, peer) = match received {
            Ok(r) => r,
            Err(e) if e.raw_os_error() == Some(10040) => {
                log.record("WARN", "osc", "truncated datagram");
                continue;
            }
            Err(e) => return Err(e),
        };
        status.received.fetch_add(1, Ordering::Relaxed);
        match osc::decode(&buffer[..n]) {
            Err(e) => {
                status.invalid.fetch_add(1, Ordering::Relaxed);
                log.record("WARN", "osc", e);
            }
            Ok(message) => {
                if debug {
                    log.record(
                        "DEBUG",
                        "osc",
                        format_args!(
                            "from={peer} address={:?} arguments={:?}",
                            message.address, message.arguments
                        ),
                    );
                }
                let mut destinations = HashSet::new();
                for (i, candidate) in config
                    .candidates(&message.address, &message.arguments)
                    .enumerate()
                {
                    if i % 32 == 0 && *stop.borrow() {
                        return Ok(());
                    }
                    if let Some(t) = candidate {
                        log.record("INFO", "trigger", format_args!("match {:?}", t.id()));
                        destinations.insert(t.chain_id);
                    }
                }
                if debug && destinations.is_empty() {
                    log.record("DEBUG", "trigger", "no match");
                }
                // A2 ends at dispatch: no chain execution or outgoing Action side effects.
            }
        }
        if status.drops.swap(log.dropped, Ordering::Relaxed) == 0 && log.dropped != 0 {
            status.changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chainhub::config::Receive;
    use std::net::UdpSocket;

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
        let driver = async {
            sender.send_to(b"/x\0\0,i\0\0\0\0\0\x01junk", addr).unwrap();
            sender.send_to(b"/x\0\0,i\0\0\0\0\0\x01", addr).unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                while status.received.load(Ordering::Relaxed) < 2 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            exit.send_replace(true);
        };
        let (result, ()) = tokio::join!(
            listen(&receiver, &config, &mut log, &status, &mut stop),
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
