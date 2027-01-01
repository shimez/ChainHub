//! The real run_in loop, independent UDP observer and a loopback OBS peer.
use super::*;
use chainhub::value::FiniteF32;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value as Json, json};
use std::{fs, net::SocketAddr};
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    time::timeout,
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async,
    tungstenite::{Message, handshake::server},
};
use uuid::Uuid;

type Peer = WebSocketStream<TcpStream>;
mod edition;
mod http;

#[tokio::test]
async fn obs_failure_policy_controls_one_step_and_ignores_consumed_ticket() {
    for stop in [true, false] {
        let mut f = Fixture::new().await;
        f.chain("/control","ignore",json!([{"kind":"obs","operation":"pause_record","stop_on_failure":stop},{"kind":"obs","operation":"resume_record"}]));
        f.save();
        let status = Status::new(|| {});
        let (_tx, rx) = mpsc::channel(1);
        let mut lifecycle = Lifecycle::new(f.folder.clone(), rx);
        let mut log = Log::open(f.folder.join("logs"), |_| {}).unwrap();
        let cfg = lifecycle.applied(&status, &mut log, startup::read(&f.folder).unwrap());
        timeout(Duration::from_secs(6), async {
            let mut peer = f.peer(&status).await;
            let mut engine = Engine::resume(&cfg, Uuid::new_v4(), 0);
            engine.attach_obs(lifecycle.obs.clone(), 1);
            engine.request(cfg.config().chains[0].id(), Rc::from([]), &mut log);
            let drain = |e: &mut Engine<'_>, l: &mut Log| {
                while e.has_ready() {
                    e.step(Instant::now(), || false, |_, _| panic!(), l);
                }
            };
            drain(&mut engine, &mut log);
            let first = read(&mut peer).await;
            respond(&mut peer, &first, 600, json!({})).await;
            let (reg, r) = engine.next_obs().await;
            let copy = obs::Completion {
                key: r.key,
                generation: r.generation,
                request: r.request,
                stage: r.stage,
                outcome: r.outcome,
                candidates: None,
            };
            engine.finish_obs((reg.clone(), r), &mut log);
            engine.finish_obs((reg, copy), &mut log);
            assert_eq!(engine.has_ready(), !stop);
            drain(&mut engine, &mut log);
            assert_eq!(engine.has_obs(), !stop);
            if !stop {
                let next = read(&mut peer).await;
                assert_eq!(next["d"]["requestType"], "ResumeRecord");
                respond(&mut peer, &next, 100, json!({})).await;
                let done = engine.next_obs().await;
                engine.finish_obs(done, &mut log);
                assert!(!engine.has_ready() && !engine.has_obs());
            }
            engine.terminate("exit", &mut log);
        })
        .await
        .unwrap();
        log.finish(Duration::from_secs(1));
    }
}

#[tokio::test]
async fn consumed_terminal_cannot_complete_a_new_registration_at_the_same_position() {
    let mut f = Fixture::new().await;
    f.chain(
        "/loop",
        "restart",
        json!([{"kind":"loop","count":fixed("int32",json!(2)),
        "actions":[{"kind":"obs","operation":"pause_record"}]},marker("/done")]),
    );
    f.save();
    let status = Status::new(|| {});
    let (_tx, rx) = mpsc::channel(1);
    let mut lifecycle = Lifecycle::new(f.folder.clone(), rx);
    let mut log = Log::open(f.folder.join("logs"), |_| {}).unwrap();
    let cfg = lifecycle.applied(&status, &mut log, startup::read(&f.folder).unwrap());
    let test = async {
        let mut peer = f.peer(&status).await;
        let id = cfg.config().chains[0].id();
        let mut engine = Engine::resume(&cfg, Uuid::new_v4(), 0);
        engine.attach_obs(lifecycle.obs.clone(), 1);
        engine.request(id, Rc::from([]), &mut log);
        let drain = |e: &mut Engine<'_>, log: &mut Log| {
            while e.has_ready() {
                e.step(
                    Instant::now(),
                    || false,
                    |_, _| panic!("unexpected continuation"),
                    log,
                );
            }
        };
        drain(&mut engine, &mut log);
        let first = read(&mut peer).await;
        respond(&mut peer, &first, 100, json!({})).await;
        let (registration, result) = engine.next_obs().await;
        let duplicate = obs::Completion {
            key: result.key,
            generation: result.generation,
            request: result.request,
            stage: result.stage,
            outcome: result.outcome,
            candidates: None,
        };
        engine.finish_obs((registration.clone(), result), &mut log);
        drain(&mut engine, &mut log);
        let second = read(&mut peer).await;
        engine.finish_obs((registration, duplicate), &mut log);
        assert!(!engine.has_ready() && engine.has_obs());
        respond(&mut peer, &second, 100, json!({})).await;
        let late = engine.next_obs().await;
        engine.request(id, Rc::from([]), &mut log);
        drain(&mut engine, &mut log);
        engine.finish_obs(late, &mut log);
        assert!(engine.has_obs() && !engine.has_ready());
        engine.terminate("exit", &mut log);
        assert!(!engine.has_obs());
    };
    timeout(Duration::from_secs(6), test).await.unwrap();
    log.finish(Duration::from_secs(1));
}

struct Fixture {
    folder: PathBuf,
    config: Json,
    listener: TcpListener,
    udp: UdpSocket,
    input: SocketAddr,
}

fn arg(index: usize) -> Json {
    json!({"source":"input_argument","index":index})
}
fn fixed(kind: &str, value: Json) -> Json {
    json!({"source":"fixed","value":{"type":kind,"value":value}})
}
fn marker(address: &str) -> Json {
    json!({"kind":"osc","address":address,"arguments":[]})
}
fn db(n: f32) -> Value {
    Value::Float32(FiniteF32::new(n).unwrap())
}
fn text(s: &str) -> Value {
    Value::String(s.into())
}

impl Fixture {
    async fn new() -> Self {
        let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&folder).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let input = UdpSocket::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        let mut config = json!(chainhub::config::RawConfig::default());
        config["obs"]["enabled"] = json!(true);
        config["obs"]["port"] = json!(listener.local_addr().unwrap().port());
        config["osc"]["receive"]["port"] = json!(input.port());
        config["osc"]["default_destination"]["port"] = json!(udp.local_addr().unwrap().port());
        Self {
            folder,
            listener,
            udp,
            input,
            config,
        }
    }
    fn chain(&mut self, address: &str, mode: &str, actions: Json) -> Uuid {
        let id = Uuid::new_v4();
        self.config["chains"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":id,"name":address,"retrigger":mode,"actions":actions}));
        self.config["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":address,"enabled":true,"match":{"mode":"address_only","address":address},"chain_id":id}));
        id
    }
    fn save(&self) {
        let valid = ValidatedConfig::from_json(&self.config.to_string()).unwrap();
        let disk = valid.to_json().unwrap();
        assert_eq!(
            ValidatedConfig::from_json(&disk).unwrap().config(),
            valid.config()
        );
        fs::write(self.folder.join("config.json"), disk).unwrap();
    }
    async fn trigger(&self, address: &str, args: Vec<Value>) {
        let bytes = osc::encode(&osc::Message {
            address: address.into(),
            arguments: args,
        })
        .unwrap();
        self.udp.send_to(&bytes, self.input).await.unwrap();
    }
    async fn output(&self, expected: &str) {
        let mut buffer = [0; 128];
        let n = self.udp.recv(&mut buffer).await.unwrap();
        assert_eq!(osc::decode(&buffer[..n]).unwrap().address, expected);
    }
    async fn upgrade(&self) -> Peer {
        let (tcp, _) = self.listener.accept().await.unwrap();
        accept_hdr_async(tcp, |_: &server::Request, mut r: server::Response| {
            r.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                "obswebsocket.json".parse().unwrap(),
            );
            Ok(r)
        })
        .await
        .unwrap()
    }
    async fn peer(&self, status: &Status) -> Peer {
        let mut peer = self.upgrade().await;
        send(
            &mut peer,
            json!({"op":0,"d":{"rpcVersion":1,"obsWebSocketVersion":"5.7.6"}}),
        )
        .await;
        assert_eq!(read(&mut peer).await["op"], 1);
        send(&mut peer, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
        until(|| status.obs_status().state == "ready").await;
        peer
    }
}

#[tokio::test]
async fn unusable_secret_isolated_and_authentication_recovers_on_apply() {
    let mut f = Fixture::new().await;
    f.chain("/osc", "ignore", json!([marker("/ok")]));
    f.chain(
        "/obs",
        "ignore",
        json!([{"kind":"obs","operation":"start_record"},marker("/unexpected")]),
    );
    f.config["obs"]["password_dpapi"] = json!("YWJj");
    f.save();
    let status = Status::new(|| {});
    let (exit, mut stop) = watch::channel(false);
    let (_tray, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        let challenge = json!({"op":0,"d":{"rpcVersion":1,"obsWebSocketVersion":"5.7.6","authentication":{"salt":"Salt","challenge":"Challenge"}}});
        let mut bad = f.upgrade().await;
        send(&mut bad, challenge.clone()).await;
        until(|| status.obs_status().credential_unavailable).await;
        f.trigger("/obs", vec![]).await;
        f.trigger("/osc", vec![]).await;
        f.output("/ok").await;
        assert!(status.snapshot().obs_failure.unwrap().contains("NotReady"));
        let file = f.folder.join("config.json");
        let mut config = f.config.clone();
        config["obs"]
            .as_object_mut()
            .unwrap()
            .remove("password_dpapi");
        let (reply, result) = tokio::sync::oneshot::channel();
        tx.send(Request::Apply {
            capability: chainhub::config::key_output::Capability::Legacy,
            base_generation: 1,
            revision: startup::revision(&fs::read(&file).unwrap()).unwrap(),
            json: Some(startup::Edit {
                config: config.to_string(),
                secret: serde_json::from_value(json!({"action":"replace","password":"秘密abc"}))
                    .unwrap(),
            }),
            reply,
        })
        .await
        .unwrap();
        let (generation, revision) = result.await.unwrap().unwrap();
        assert_eq!(generation, 2);
        let bytes = fs::read(&file).unwrap();
        assert_eq!(revision, startup::revision(&bytes).unwrap());
        assert!(!std::str::from_utf8(&bytes).unwrap().contains("秘密abc"));
        let mut peer = f.upgrade().await;
        send(&mut peer, challenge).await;
        let identify = read(&mut peer).await;
        assert!(identify["d"]["authentication"] == "D6G2+fxbmK7sh9n9uT3oOFxuLNifaE7gCWoQE1Dvo7U=");
        send(&mut peer, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
        until(|| status.obs_status().state == "ready").await;
        // A new command is the first request: the failed one was not replayed.
        f.trigger("/obs", vec![]).await;
        let request = read(&mut peer).await;
        expect(&request, "StartRecord", &Json::Null);
        drop(peer);
        until(|| status.snapshot().obs_failure.is_some()).await;
        assert!(status.snapshot().obs_failure.unwrap().contains("Unknown"));
        f.trigger("/osc", vec![]).await;
        f.output("/ok").await;
        exit.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(8), async { tokio::join!(core, driver) })
        .await
        .unwrap();
    result.unwrap();
    let log = fs::read_to_string(f.folder.join("logs/chainhub.log")).unwrap();
    assert!(!log.contains("秘密abc") && !log.contains("D6G2+fx") && !log.contains("YWJj"));
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn interrupted_root_runs_and_stale_results() {
    let mut f = Fixture::new().await;
    let program = json!({"kind":"obs","operation":"set_current_program_scene","scene_name":fixed("string",json!("old"))});
    let relative = json!({"kind":"obs","operation":"set_input_volume","input_name":fixed("string",json!("Mic")),"volume_db":arg(2),"mode":"relative"});
    let child = f.chain("/child", "ignore", json!([program, marker("/child_done")]));
    let repeat = json!({"kind":"loop","count":fixed("int32",json!(2)),"actions":[{"kind":"call_chain","chain_id":child}]});
    f.chain("/root", "ignore", json!([repeat, marker("/root_done")]));
    f.chain(
        "/restart",
        "restart",
        json!([program, marker("/restart_done")]),
    );
    f.chain("/vol", "restart", json!([relative, marker("/vol_done")]));
    let mut scaled = relative.clone();
    scaled["volume_db"]["convert"] = json!({"kind":"linear","from":"int32","to":"float32","in_min":0,"in_max":127,"out_start":-60,"out_end":0});
    f.chain("/scaled", "ignore", json!([scaled, marker("/scaled_done")]));
    f.chain(
        "/independent",
        "ignore",
        json!([{"kind":"wait","duration_ms":fixed("int32",json!(2))},marker("/independent")]),
    );
    f.chain(
        "/stop",
        "ignore",
        json!([{"kind":"stop_all_chains"},marker("/stop")]),
    );
    f.save();
    let status = Status::new(|| {});
    let (exit, mut stop) = watch::channel(false);
    let (tray, mut halt) = mpsc::channel(1);
    let (reload, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        let mut peer = f.peer(&status).await;
        let barrier = || async {
            f.trigger("/independent", vec![]).await;
            f.output("/independent").await;
        };
        // A later marker orders observations without using silence as the oracle.
        for args in [
            vec![],
            vec![text("A")],
            vec![text("A"), Value::Int32(1)],
            vec![text("A"), db(127.)],
        ] {
            f.trigger("/vol", args).await;
            barrier().await;
        }
        f.trigger("/scaled", vec![text("ignored"), Value::Int32(128)])
            .await;
        barrier().await;
        // A failed conversion must not even enqueue the relative volume Get.
        f.trigger("/root", vec![text("old")]).await;
        let first = read(&mut peer).await;
        expect(
            &first,
            "SetCurrentProgramScene",
            &json!({"sceneName":"old"}),
        );
        f.trigger("/root", vec![text("ignored")]).await;
        barrier().await;
        respond(&mut peer, &first, 100, json!({})).await;
        f.output("/child_done").await;
        let second = read(&mut peer).await;
        expect(
            &second,
            "SetCurrentProgramScene",
            &json!({"sceneName":"old"}),
        );
        assert_ne!(first["d"]["requestId"], second["d"]["requestId"]);
        respond(&mut peer, &first, 100, json!({})).await;
        respond(&mut peer, &second, 500, json!({})).await;
        until(|| status.snapshot().active == 0).await;
        assert!(
            status
                .snapshot()
                .obs_failure
                .unwrap()
                .contains("Rejected(500)")
        );
        barrier().await;
        for code in [204, 207, 501, 600, 604] {
            f.trigger("/root", vec![text("reject")]).await;
            let req = read(&mut peer).await;
            respond(&mut peer, &req, code, json!({})).await;
            until(|| status.snapshot().active == 0).await;
            assert!(
                status
                    .snapshot()
                    .obs_failure
                    .unwrap()
                    .contains(&format!("Rejected({code})"))
            );
            barrier().await;
        }
        f.trigger("/restart", vec![text("old")]).await;
        let old = read(&mut peer).await;
        f.trigger("/restart", vec![text("new")]).await;
        barrier().await;
        respond(&mut peer, &old, 100, json!({})).await;
        let new = read(&mut peer).await;
        assert_ne!(old["d"]["requestId"], new["d"]["requestId"]);
        expect(&new, "SetCurrentProgramScene", &json!({"sceneName":"old"}));
        barrier().await;
        respond(&mut peer, &new, 100, json!({})).await;
        f.output("/restart_done").await;
        f.trigger("/vol", vec![text("Mic"), db(2.)]).await;
        let get = read(&mut peer).await;
        expect(&get, "GetInputVolume", &json!({"inputName":"Mic"}));
        respond(&mut peer, &get, 600, json!({})).await;
        until(|| status.snapshot().active == 0).await;
        assert!(
            status
                .snapshot()
                .obs_failure
                .unwrap()
                .contains("Rejected(600)")
        );
        f.trigger("/vol", vec![text("Mic"), db(3.)]).await;
        let get = read(&mut peer).await;
        expect(&get, "GetInputVolume", &json!({"inputName":"Mic"}));
        respond(&mut peer, &get, 100, json!({"inputVolumeDb":-4.0})).await;
        let set = read(&mut peer).await;
        expect(
            &set,
            "SetInputVolume",
            &json!({"inputName":"Mic","inputVolumeDb":-1.0}),
        );
        respond(&mut peer, &set, 402, json!({})).await;
        until(|| status.snapshot().active == 0).await;
        assert!(
            status
                .snapshot()
                .obs_failure
                .unwrap()
                .contains("Rejected(402)")
        );
        barrier().await;
        for reason in ["action", "tray", "reload"] {
            f.trigger("/vol", vec![text("Mic"), db(1.)]).await;
            let get = read(&mut peer).await;
            expect(&get, "GetInputVolume", &json!({"inputName":"Mic"}));
            f.trigger("/root", vec![text("cancel queued")]).await;
            barrier().await;
            match reason {
                "action" => {
                    f.trigger("/stop", vec![]).await;
                    f.output("/stop").await;
                }
                "tray" => tray.send(()).await.unwrap(),
                _ => {
                    reload.send(Request::Reload).await.unwrap();
                    until(|| status.configuration().0 == 2).await;
                }
            }
            until(|| status.snapshot().active == 0).await;
            respond(&mut peer, &get, 100, json!({"inputVolumeDb":0})).await;
            barrier().await;
        }
        // A failed reload leaves the live Get, its input, and the connection intact.
        f.trigger("/vol", vec![text("Mic"), db(-126.)]).await;
        let get = read(&mut peer).await;
        expect(&get, "GetInputVolume", &json!({"inputName":"Mic"}));
        fs::write(f.folder.join("config.json"), "{}").unwrap();
        reload.send(Request::Reload).await.unwrap();
        until(|| status.snapshot().phase.contains("reload failed")).await;
        assert_eq!(status.configuration().0, 2);
        respond(&mut peer, &get, 100, json!({"inputVolumeDb":-3.0})).await;
        let set = read(&mut peer).await;
        expect(
            &set,
            "SetInputVolume",
            &json!({"inputName":"Mic","inputVolumeDb":-100.0}),
        );
        respond(&mut peer, &set, 100, json!({})).await;
        f.output("/vol_done").await;
        f.trigger("/vol", vec![text("Mic"), db(1.)]).await;
        let get = read(&mut peer).await;
        respond(&mut peer, &get, 100, json!({"inputVolumeDb":"0"})).await;
        until(|| status.snapshot().active == 0).await;
        assert!(
            status
                .snapshot()
                .obs_failure
                .unwrap()
                .contains("ReadFailed(Malformed)")
        );
        let mut peer = f.peer(&status).await;
        barrier().await;
        f.trigger("/root", vec![text("exit")]).await;
        let _ = read(&mut peer).await;
        exit.send_replace(true);
        assert!(matches!(peer.next().await, Some(Ok(Message::Close(_)))));
    };
    let (result, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(core, driver)
    })
    .await
    .unwrap();
    result.unwrap();
    let log = fs::read_to_string(f.folder.join("logs/chainhub.log")).unwrap();
    assert!(
        log.contains("caller=")
            && log.contains("Rejected(500)")
            && !log.contains("peer-private-marker")
    );
}
#[tokio::test]
async fn midi_and_osc_share_roots_calls_and_obs_completion() {
    let mut f = Fixture::new().await;
    let (midi, device, output, gates) = crate::midi::simulated_io();
    let send_midi = |word| gates.input(word);
    f.config["midi"]["outputs"] = json!([output]);
    f.config["midi"]["default_output_id"] = json!(output.id);
    f.config["midi"]["enabled"] = json!(true);
    f.config["midi"]["inputs"] = json!([device]);
    f.config["midi"]["inputs"][0]["route"] = json!({"mode":"filtered","output_id":output.id});
    let child = f.chain(
        "/child",
        "ignore",
        json!([
            {"kind":"obs","operation":"pause_record"},
            {"kind":"midi","message":"control_change","output":{"mode":"default"},"channel":arg(1),"controller":arg(2),"value":arg(3)},
            {"kind":"osc","address":"/args","arguments":[arg(1),arg(2),arg(3)]}
        ]),
    );
    let root = f.chain(
        "/root",
        "ignore",
        json!([{"kind":"call_chain","chain_id":child}]),
    );
    let restart=f.chain("/restart","restart",json!([marker("/started"),
        {"kind":"wait","duration_ms":arg(2)},{"kind":"osc","address":"/done","arguments":[arg(2)]}]));
    f.chain("/barrier", "ignore", json!([marker("/ok")]));
    let missing = f.chain(
        "/missing",
        "ignore",
        json!([{"kind":"osc","address":"/bad","arguments":[arg(3)]},marker("/bad")]),
    );
    let wrong=f.chain("/wrong","ignore",json!([{"kind":"obs","operation":"set_input_mute","input_name":fixed("string",json!("Mic")),"muted":arg(1)},marker("/bad")]));
    for (target, message, field) in [
        (root, "control_change", "controller"),
        (restart, "program_change", "program"),
        (missing, "channel_pressure", "pressure"),
        (wrong, "channel_pressure", "pressure"),
    ] {
        let mut filter = json!({"mode":"midi","input_id":device.id,"message":message,"channel":{"op":"any"},(field):{"op":"any"}});
        if target == root {
            filter["value"] = json!({"op":"any"})
        }
        f.config["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"MIDI","enabled":true,"chain_id":target,"match":filter}));
    }
    let linear = |start: i32, end: i32| {
        json!({"source":"input_argument","index":3,"convert":{
        "kind":"linear","from":"int32","to":"float32","in_min":0,"in_max":127,"out_start":start,"out_end":end}})
    };
    let mic = fixed("string", json!("Mic"));
    let scaled=f.chain("/values","ignore",json!([
        {"kind":"obs","operation":"set_input_volume","input_name":mic,"mode":"absolute","volume_db":linear(-60,0)},
        {"kind":"obs","operation":"set_input_mute","input_name":mic,"muted":{"source":"input_argument","index":3,
            "convert":{"kind":"bool","from":"int32","to":"bool","test":"at_least","threshold":64}}},
        {"kind":"osc","address":"/normalized","arguments":[linear(0,1)]},
        {"kind":"midi","message":"control_change","output":{"mode":"default"},"channel":arg(1),"controller":arg(2),"value":arg(3)}
    ]));
    let caller = f.chain(
        "/caller",
        "ignore",
        json!([{"kind":"call_chain","chain_id":scaled},
        {"kind":"osc","address":"/original","arguments":[arg(3)]}]),
    );
    f.config["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"scale","enabled":true,"chain_id":caller,
        "match":{"mode":"midi","input_id":device.id,"message":"control_change","channel":{"op":"any"},"controller":{"op":"exact","value":8},"value":{"op":"any"}}}));
    for t in f.config["triggers"].as_array_mut().unwrap() {
        if t["chain_id"] == json!(root) && t["match"]["mode"] == "midi" {
            t["match"]["controller"] = json!({"op":"exact","value":7});
        }
    }
    f.save();
    let mut status = Status::new(|| {});
    Arc::get_mut(&mut status).unwrap().midi = midi;
    let (exit, mut stop) = watch::channel(false);
    let (tray, mut halt) = mpsc::channel(1);
    let (reload, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        let mut peer = f.peer(&status).await;
        until(|| (0..2).all(|i| status.midi.snapshot()["devices"][i]["state"] == "接続済み")).await;
        let serial = status.midi.snapshot()["devices"][0]["connection"].clone();
        let blocked = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut bad = f.config.clone();
        bad["osc"]["receive"]["port"] = json!(blocked.local_addr().unwrap().port());
        bad["triggers"] = json!([]);
        bad["midi"]["inputs"][0]["route"] = json!({"mode":"off"});
        fs::write(f.folder.join("config.json"), bad.to_string()).unwrap();
        reload.send(Request::Reload).await.unwrap();
        until(|| status.snapshot().phase.contains("reload failed")).await;
        assert_eq!(status.configuration().0, 1);
        assert_eq!(status.midi.snapshot()["devices"][0]["connection"], serial);
        send_midi(0x7fd0);
        send_midi(0x4007bf);
        let req = read(&mut peer).await;
        expect(&req, "PauseRecord", &Json::Null);
        send_midi(0x4107bf); // Ignore during pending OBS
        send_midi(0xf8);
        until(|| status.midi.snapshot()["devices"][0]["thru"]["sent"] == 1).await;
        assert_eq!(*gates.sent.lock().unwrap(), [(0, 0xf8)]);
        f.trigger("/root", vec![]).await;
        f.trigger("/barrier", vec![]).await;
        f.output("/ok").await;
        respond(&mut peer, &req, 100, json!({})).await;
        let mut buf = [0; 128];
        let n = f.udp.recv(&mut buf).await.unwrap();
        let msg = osc::decode(&buf[..n]).unwrap();
        assert_eq!(msg.address, "/args");
        assert_eq!(msg.arguments, [16, 7, 64].map(Value::Int32));
        assert_eq!(*gates.sent.lock().unwrap(), [(0, 0xf8), (0, 0x4007bf)]);
        for (n, level, gain) in [(0, 0., -60.), (127, 1., 0.)] {
            for osc_input in [false, true] {
                if osc_input {
                    f.trigger(
                        "/caller",
                        vec![Value::Int32(1), Value::Int32(8), Value::Int32(n)],
                    )
                    .await;
                } else {
                    send_midi(0x08b0 | ((n as u32) << 16));
                }
                let vol = read(&mut peer).await;
                expect(
                    &vol,
                    "SetInputVolume",
                    &json!({"inputName":"Mic","inputVolumeDb":gain}),
                );
                respond(&mut peer, &vol, 100, json!({})).await;
                let mute = read(&mut peer).await;
                expect(
                    &mute,
                    "SetInputMute",
                    &json!({"inputName":"Mic","inputMuted":n==127}),
                );
                respond(&mut peer, &mute, 100, json!({})).await;
                for (address, value) in [("/normalized", db(level)), ("/original", Value::Int32(n))]
                {
                    let len = f.udp.recv(&mut buf).await.unwrap();
                    let msg = osc::decode(&buf[..len]).unwrap();
                    assert_eq!(msg.address, address);
                    assert_eq!(msg.arguments, [value]);
                }
                assert_eq!(
                    gates.sent.lock().unwrap().last(),
                    Some(&(0, 0x08b0 | ((n as u32) << 16)))
                );
            }
        }
        f.trigger("/restart", vec![Value::Int32(1), Value::Int32(60000)])
            .await;
        f.output("/started").await;
        send_midi(0x02c0);
        f.output("/started").await;
        f.output("/done").await;
        send_midi(0x7fc0);
        f.output("/started").await;
        tray.send(()).await.unwrap();
        until(|| status.snapshot().active == 0).await;
        send_midi(0xfa);
        until(|| status.midi.snapshot()["devices"][0]["thru"]["sent"] == 2).await;
        assert_eq!(
            status.midi.snapshot()["devices"][0]["thru"]["suppressed"],
            7
        );
        assert_eq!(gates.sent.lock().unwrap().len(), 7);
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(8), async { tokio::join!(core, driver) })
        .await
        .unwrap()
        .0
        .unwrap();
}
#[tokio::test]
async fn osc_to_midi_waits_for_api_and_revokes_previous_runs() {
    use std::sync::atomic::Ordering::SeqCst;
    let mut f = Fixture::new().await;
    f.config["obs"]["enabled"] = json!(false);
    let (midi, _, out, g) = crate::midi::simulated_io();
    f.config["midi"]["enabled"] = json!(true);
    f.config["midi"]["outputs"] = json!([out]);
    let send = json!({"kind":"midi","message":"note_on","output":{"mode":"device","output_id":out.id},"channel":arg(1),"note":arg(2),"velocity":arg(3)});
    f.chain(
        "/play",
        "restart",
        json!([send,{"kind":"osc","address":"/after","arguments":[arg(2)]}]),
    );
    let program = json!({"kind":"midi","message":"program_change","output":send["output"],"channel":arg(1),"program":{"source":"loop_index"}});
    let cast = |index: usize| json!({"source":"input_argument","index":index,"convert":{"kind":"cast","from":"float32","to":"int32"}});
    let cc=f.chain("/cc","ignore",json!([{"kind":"midi","message":"control_change","output":send["output"],
        "channel":cast(1),"controller":cast(2),"value":{"source":"input_argument","index":3,
            "convert":{"kind":"linear","from":"float32","to":"int32","in_min":0,"in_max":1,"out_start":0,"out_end":127}}},
        marker("/cc_ok")]));
    f.chain(
        "/mapped",
        "ignore",
        json!([{"kind":"call_chain","chain_id":cc},marker("/returned")]),
    );
    let body=f.chain("/emit","ignore",json!([{"kind":"osc","address":"/wire","arguments":[arg(1),cast(2),cast(3),
        {"source":"input_argument","index":4,"convert":{"kind":"cast","from":"int32","to":"float32"}},
        {"source":"input_argument","index":5,"convert":{"kind":"bool","from":"float32","to":"bool","test":"nonzero"}},
        {"source":"input_argument","index":6,"convert":{"kind":"cast","from":"bool","to":"int32"}}]}]));
    f.chain(
        "/repeat",
        "ignore",
        json!([{"kind":"loop","count":cast(1),"actions":[
        {"kind":"wait","duration_ms":cast(2)},{"kind":"call_chain","chain_id":body}
    ]},marker("/finished")]),
    );
    let two = fixed("int32", json!(2));
    f.chain("/loop","ignore",json!([{"kind":"loop","count":two,"actions":[{"kind":"loop","count":two,"actions":[program]}]},marker("/done")]));
    f.chain(
        "/stop",
        "ignore",
        json!([{"kind":"stop_all_chains"},marker("/stopped")]),
    );
    f.chain("/barrier", "ignore", json!([marker("/ok")]));
    f.save();
    let mut status = Status::new(|| {});
    Arc::get_mut(&mut status).unwrap().midi = midi;
    let (exit, mut stop) = watch::channel(false);
    let (tray, mut halt) = mpsc::channel(1);
    let (_tx, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        until(|| status.midi.snapshot()["devices"][0]["state"] == "接続済み").await;
        let args = |note| vec![Value::Int32(16), Value::Int32(note), Value::Int32(0)];
        for bad in [
            vec![],
            args(128),
            vec![db(1.), Value::Int32(2), Value::Int32(3)],
        ] {
            f.trigger("/play", bad).await;
            f.trigger("/barrier", vec![]).await;
            f.output("/ok").await;
        }
        assert!(g.sent.lock().unwrap().is_empty());
        g.holding.store(true, SeqCst);
        f.trigger("/play", args(60)).await;
        until(|| g.sent.lock().unwrap().len() == 1).await;
        for note in [61, 62] {
            f.trigger("/play", args(note)).await;
            f.trigger("/barrier", vec![]).await;
            f.output("/ok").await;
        }
        g.holding.store(false, SeqCst);
        let mut buf = [0; 128];
        let len = f.udp.recv(&mut buf).await.unwrap();
        let msg = osc::decode(&buf[..len]).unwrap();
        assert_eq!(msg.address, "/after");
        assert_eq!(msg.arguments, [Value::Int32(62)]);
        assert_eq!(*g.sent.lock().unwrap(), [(0, 0x3c9f), (0, 0x3e9f)]);
        g.code.store(1, SeqCst);
        f.trigger("/play", args(63)).await;
        until(|| {
            status.midi.snapshot()["devices"][0]["failed"] == 1 && status.snapshot().active == 0
        })
        .await;
        g.code.store(0, SeqCst);
        g.holding.store(true, SeqCst);
        f.trigger("/play", args(64)).await;
        until(|| g.sent.lock().unwrap().len() == 4).await;
        tray.send(()).await.unwrap();
        until(|| status.snapshot().active == 0).await;
        g.holding.store(false, SeqCst);
        f.trigger("/loop", vec![Value::Int32(1)]).await;
        f.output("/done").await;
        assert_eq!(
            g.sent.lock().unwrap()[4..],
            [(0, 0x1c0), (0, 0x2c0), (0, 0x1c0), (0, 0x2c0)]
        );
        g.holding.store(true, SeqCst);
        f.trigger("/play", args(65)).await;
        until(|| g.sent.lock().unwrap().len() == 9).await;
        f.trigger("/loop", vec![Value::Int32(1)]).await;
        until(|| status.snapshot().active == 2).await;
        f.trigger("/stop", vec![]).await;
        f.output("/stopped").await;
        g.holding.store(false, SeqCst);
        until(|| status.midi.snapshot()["devices"][0]["ok"] == 8).await;
        f.trigger("/barrier", vec![]).await;
        f.output("/ok").await;
        assert_eq!(g.sent.lock().unwrap().len(), 9);
        for args in [
            vec![db(17.), db(7.), db(0.5)],
            vec![db(1.), db(7.), db(2.)],
            vec![db(1.), db(7.)],
        ] {
            f.trigger("/mapped", args).await;
        }
        f.trigger("/mapped", vec![db(1.), db(7.), db(0.5)]).await;
        f.output("/cc_ok").await;
        f.output("/returned").await;
        assert_eq!(g.sent.lock().unwrap()[9..], [(0, 0x4007b0)]);
        let args = vec![
            db(1.5),
            db(1.5),
            db(-1.5),
            Value::Int32(16_777_217),
            db(-1.),
            Value::Bool(true),
        ];
        for (i, bad) in [
            (0, db(0.)),
            (1, db(0.)),
            (2, db(f32::MAX)),
            (5, Value::Int32(1)),
        ] {
            let mut invalid = args.clone();
            invalid[i] = bad;
            f.trigger("/repeat", invalid).await;
            f.trigger("/barrier", vec![]).await;
            f.output("/ok").await;
            until(|| status.snapshot().active == 0).await;
        }
        f.trigger("/repeat", args).await;
        for _ in 0..2 {
            let n = f.udp.recv(&mut buf).await.unwrap();
            // Check the actual OSC packet without using the product decoder.
            assert_eq!(
                &buf[..n],
                b"/wire\0\0\0,fiifTi\0\x3f\xc0\0\0\0\0\0\x02\xff\xff\xff\xfe\x4b\x80\0\0\0\0\0\x01"
            );
        }
        f.output("/finished").await;
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(6), async { tokio::join!(core, driver) })
        .await
        .unwrap()
        .0
        .unwrap();
}
#[tokio::test]
async fn j1_failure_exit_origin() {
    for installed in [false, true] {
        EXIT_TRACE.take();
        let mut f = Fixture::new().await;
        let (midi, _, out, g) = crate::midi::simulated_io();
        f.config["obs"]["enabled"] = json!(false);
        f.config["midi"]["enabled"] = json!(true);
        f.config["midi"]["outputs"] = json!([out]);
        let n = fixed("int32", json!(1));
        f.chain("/on","ignore",json!([{"kind":"midi","message":"note_on_off","hold_ms":86400000,"output":{"mode":"device","output_id":out.id},"channel":n,"note":n,"velocity":n}]));
        f.save();
        let mut status = Status::new(|| {});
        Arc::get_mut(&mut status).unwrap().midi = midi;
        let (exit, mut stop) = watch::channel(false);
        let (_tray, mut halt) = mpsc::channel(1);
        let (reload, rx) = mpsc::channel(1);
        let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
        let driver = async {
            until(|| {
                status.configuration().0 == 1
                    && status.midi.snapshot()["devices"][0]["state"] == "接続済み"
            })
            .await;
            f.trigger("/on", vec![]).await;
            until(|| g.completed_words() == 1).await;
            EXIT_FAULT.set(Some((installed, exit.clone())));
            if installed {
                reload.send(Request::Reload).await.unwrap();
            } else {
                f.trigger("/wake", vec![]).await;
            }
        };
        timeout(Duration::from_secs(6), async { tokio::join!(core, driver) })
            .await
            .unwrap()
            .0
            .unwrap();
        let times = EXIT_TRACE.take();
        assert_eq!(times.len(), 2);
        assert_eq!(times[0], times[1]);
        let (obs, other) = exit_deadlines(times[0]);
        for ms in [0, 100, 106, 500, 1000, 2000, 2001] {
            let now = times[0] + Duration::from_millis(ms);
            assert_eq!(
                obs.saturating_duration_since(now).as_millis(),
                1000u128.saturating_sub(ms.into())
            );
            assert_eq!(
                other.saturating_duration_since(now).as_millis(),
                2000u128.saturating_sub(ms.into())
            );
        }
        assert_eq!(*g.sent.lock().unwrap(), [(0, 0x010190), (0, 0x0180)]);
        println!(
            "R04 injected failure after install={installed} release and shutdown origins={times:?}, On/Off=1/1"
        );
    }
}
#[tokio::test]
async fn j1_save_and_tray() {
    let mut f = Fixture::new().await;
    let (midi, _, out, g) = crate::midi::simulated_io();
    f.config["obs"]["enabled"] = json!(false);
    f.config["midi"]["enabled"] = json!(true);
    f.config["midi"]["outputs"] = json!([out]);
    let n = fixed("int32", json!(1));
    let a = json!({"kind":"midi","message":"note_on_off","hold_ms":86400000,"output":{"mode":"device","output_id":out.id},"channel":n,"note":n,"velocity":n});
    for path in ["/a", "/b"] {
        f.chain(path, "ignore", json!([a, marker("/unexpected")]));
    }
    f.chain("/sync", "ignore", json!([marker("/ok")]));
    f.save();
    let mut status = Status::new(|| {});
    Arc::get_mut(&mut status).unwrap().midi = midi;
    let (exit, mut stop) = watch::channel(false);
    let (tray, mut halt) = mpsc::channel(1);
    let (reload, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        until(|| {
            status.configuration().0 == 1
                && status.midi.snapshot()["devices"][0]["state"] == "接続済み"
        })
        .await;
        for path in ["/a", "/b"] {
            f.trigger(path, vec![]).await;
        }
        until(|| g.completed_words() == 2).await;
        tray.send(()).await.unwrap();
        until(|| g.completed_words() == 4).await;
        f.trigger("/a", vec![]).await;
        until(|| g.completed_words() == 5).await;
        let capability = chainhub::config::key_output::Capability::Http {
            keyboard_confirmed: false,
            pair: true,
            layout: false,
        };
        let (code, v) = status
            .midi
            .inspect_for("config", &[], Instant::now(), capability);
        assert_eq!(code, 200);
        let revision = v["revision"].as_str().unwrap();
        for bad in [true, false] {
            let mut document = v["config"].clone();
            document["chains"][0]["actions"][0]["hold_ms"] = json!(250);
            if bad {
                document["midi"]["outputs"][0]["binding"]
                    .as_object_mut()
                    .unwrap()
                    .remove("keep");
            }
            let (reply, result) = tokio::sync::oneshot::channel();
            reload
                .send(Request::Apply {
                    capability,
                    base_generation: 1,
                    revision: revision.into(),
                    json: Some(startup::Edit {
                        config: json!({"document":document,"edits":{"enable":false,"profiles":[]}})
                            .to_string(),
                        secret: startup::SecretEdit::Keep {},
                    }),
                    reply,
                })
                .await
                .unwrap();
            let result = result.await.unwrap();
            if bad {
                assert!(result.is_err());
                assert_eq!(status.configuration().0, 1);
                assert_eq!(
                    startup::revision(&fs::read(f.folder.join("config.json")).unwrap()).unwrap(),
                    revision
                );
                f.trigger("/sync", vec![]).await;
                f.output("/ok").await;
                assert_eq!(g.completed_words(), 5);
                println!(
                    "R04 MIDI prepare rejected {result:?}, old generation 1 active; no early release"
                );
            } else {
                assert_eq!(result.unwrap().0, 2);
                assert_eq!(g.completed_words(), 6);
                println!("R04 saved and installed generation 2; old Off once");
            }
        }
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(6), async { tokio::join!(core, driver) })
        .await
        .unwrap()
        .0
        .unwrap();
    let words: Vec<_> = g.sent.lock().unwrap().iter().map(|x| x.1).collect();
    assert_eq!(
        words,
        [0x010190, 0x010190, 0x0180, 0x0180, 0x010190, 0x0180]
    );
}
#[tokio::test]
async fn pair_flow() {
    let mut f = Fixture::new().await;
    let (midi, _, out, g) = crate::midi::simulated_io();
    f.config["obs"]["enabled"] = json!(false);
    f.config["midi"]["enabled"] = json!(true);
    f.config["midi"]["outputs"] = json!([out]);
    let pair = |ms: u32| json!({"kind":"midi","message":"note_on_off","hold_ms":ms,"output":{"mode":"device","output_id":out.id},"channel":arg(1),"note":arg(2),"velocity":arg(3)});
    let sub = f.chain("/once", "ignore", json!([pair(0)]));
    let mut converted = pair(1);
    converted["velocity"]["convert"] = json!({"kind":"cast","from":"float32","to":"int32"});
    f.chain(
        "/converted",
        "ignore",
        json!([converted, marker("/unexpected")]),
    );
    f.chain("/twice","ignore",json!([{"kind":"loop","count":fixed("int32",json!(2)),"actions":[{"kind":"call_chain","chain_id":sub}]},marker("/done")]));
    f.chain(
        "/hold",
        "restart",
        json!([pair(86400000), marker("/unexpected")]),
    );
    f.chain(
        "/stop",
        "ignore",
        json!([{"kind":"stop_all_chains"},marker("/stopped")]),
    );
    f.chain("/sync", "ignore", json!([marker("/ok")]));
    f.save();
    let mut status = Status::new(|| {});
    Arc::get_mut(&mut status).unwrap().midi = midi;
    let (exit, mut stop) = watch::channel(false);
    let (_tray, mut halt) = mpsc::channel(1);
    let (reload, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        until(|| {
            status.configuration().0 == 1
                && status.midi.snapshot()["devices"][0]["state"] == "接続済み"
        })
        .await;
        let args = |n, v| vec![Value::Int32(16), Value::Int32(n), Value::Int32(v)];
        f.trigger("/once", args(60, 0)).await;
        f.trigger(
            "/converted",
            vec![Value::Int32(1), Value::Int32(60), db(128.)],
        )
        .await;
        f.trigger("/converted", args(60, 128)).await;
        f.trigger("/sync", vec![]).await;
        f.output("/ok").await;
        assert!(g.sent.lock().unwrap().is_empty());
        println!("C1 direct velocity=0, cast result=128 and wrong source type: no send");
        f.trigger("/hold", args(60, 1)).await;
        until(|| g.sent.lock().unwrap().len() == 1).await;
        f.trigger("/twice", args(61, 127)).await;
        f.output("/done").await;
        f.trigger("/hold", args(62, 2)).await;
        until(|| g.completed_words() == 7).await;
        f.trigger("/stop", vec![]).await;
        f.output("/stopped").await;
        until(|| g.sent.lock().unwrap().len() == 8).await;
        let words: Vec<_> = g.sent.lock().unwrap().iter().map(|x| x.1).collect();
        assert_eq!(
            words,
            [
                0x013c9f, 0x7f3d9f, 0x3d8f, 0x7f3d9f, 0x3d8f, 0x3c8f, 0x023e9f, 0x3e8f
            ]
        );
        println!("pair output {words:x?}");
        f.trigger("/hold", args(63, 3)).await;
        until(|| g.completed_words() == 9).await;
        let mut invalid = f.config.clone();
        invalid["chains"][0]["actions"][0]["hold_ms"] = json!(-1);
        fs::write(f.folder.join("config.json"), invalid.to_string()).unwrap();
        reload.send(Request::Reload).await.unwrap();
        until(|| status.snapshot().phase.contains("reload failed")).await;
        f.trigger("/sync", vec![]).await;
        f.output("/ok").await;
        assert_eq!(status.configuration().0, 1);
        assert_eq!(g.sent.lock().unwrap().len(), 9);
        println!("R04 validation failure generation 1 old input active Off=0");
        let blocked = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut bad = f.config.clone();
        bad["osc"]["receive"]["port"] = json!(blocked.local_addr().unwrap().port());
        fs::write(f.folder.join("config.json"), bad.to_string()).unwrap();
        reload.send(Request::Reload).await.unwrap();
        until(|| status.snapshot().phase.contains("old receiver")).await;
        f.trigger("/sync", vec![]).await;
        f.output("/ok").await;
        assert_eq!(status.configuration().0, 1);
        assert_eq!(g.sent.lock().unwrap().len(), 9);
        println!("R04 rebind failure generation 1 old input active Off=0");
        f.save();
        reload.send(Request::Reload).await.unwrap();
        until(|| status.configuration().0 == 2).await;
        assert_eq!(g.sent.lock().unwrap()[9], (0, 0x3f8f));
        f.trigger("/hold", args(64, 4)).await;
        until(|| g.completed_words() == 11).await;
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(6), async { tokio::join!(core, driver) })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "phase={} words={:x?}",
                status.snapshot().phase,
                g.sent.lock().unwrap()
            )
        })
        .0
        .unwrap();
    assert_eq!(
        g.sent.lock().unwrap()[8..],
        [(0, 0x033f9f), (0, 0x3f8f), (0, 0x04409f), (0, 0x408f)]
    );
}
async fn until(mut condition: impl FnMut() -> bool) {
    while !condition() {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}
async fn read(peer: &mut Peer) -> Json {
    let message = peer.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}
async fn send(peer: &mut Peer, value: Json) {
    peer.send(Message::text(value.to_string())).await.unwrap();
}
async fn respond(peer: &mut Peer, request: &Json, code: u32, data: Json) {
    send(peer,json!({"op":7,"d":{"requestId":request["d"]["requestId"],"requestType":request["d"]["requestType"],"requestStatus":{"code":code,"result":code==100,"comment":"peer-private-marker"},"responseData":data}})).await;
}
fn expect(request: &Json, kind: &str, data: &Json) {
    assert_eq!(request["op"], 6);
    assert_eq!(request["d"]["requestType"], kind);
    assert!(Uuid::parse_str(request["d"]["requestId"].as_str().unwrap()).is_ok());
    if data.is_null() {
        assert!(request["d"].get("requestData").is_none());
    } else {
        assert_eq!(&request["d"]["requestData"], data);
    }
}

#[tokio::test]
pub(crate) async fn all_choices_over_osc_with_independent_success_markers() {
    let mut f = Fixture::new().await;
    let mut cases = Vec::new();
    let mut add = |mut action: Json, kind: &'static str, data: Json| {
        let address = format!("/case{}", cases.len());
        action["kind"] = json!("obs");
        f.chain(&address, "ignore", json!([action, marker(&address)]));
        cases.push((address, kind, data));
    };
    add(
        json!({"operation":"set_current_program_scene","scene_name":fixed("string",json!("対象"))}),
        "SetCurrentProgramScene",
        json!({"sceneName":"対象"}),
    );
    for container in ["scene", "group"] {
        for mode in ["show", "hide", "toggle"] {
            let mut action = json!({"operation":"set_scene_item_visibility","container_type":container,"scene_name":container,"scene_item_id":17,"mode":"set"});
            match mode {
                "toggle" => action["mode"] = json!("toggle"),
                "show" => action["enabled"] = arg(2),
                _ => action["enabled"] = fixed("bool", json!(false)),
            }
            add(
                action,
                "SetSceneItemEnabled",
                json!({"sceneName":container,"sceneItemId":17,"sceneItemEnabled":mode!="hide"}),
            );
        }
    }
    for muted in [true, false] {
        add(
            json!({"operation":"set_input_mute","input_name":fixed("string",json!("対象")),"muted":if muted{arg(2)}else{fixed("bool",json!(false))}}),
            "SetInputMute",
            json!({"inputName":"対象","inputMuted":muted}),
        );
    }
    add(
        json!({"operation":"toggle_input_mute","input_name":fixed("string",json!("Mic"))}),
        "ToggleInputMute",
        json!({"inputName":"Mic"}),
    );
    for mode in ["absolute", "relative"] {
        add(
            json!({"operation":"set_input_volume","input_name":fixed("string",json!("対象")),"mode":mode,"volume_db":arg(3)}),
            "SetInputVolume",
            json!({"inputName":"対象","inputVolumeDb":if mode=="absolute"{7.5}else{26.0}}),
        );
    }
    for (action, suffix) in [
        ("restart", "RESTART"),
        ("stop", "STOP"),
        ("pause", "PAUSE"),
        ("play", "PLAY"),
        ("next", "NEXT"),
        ("previous", "PREVIOUS"),
    ] {
        add(
            json!({"operation":"trigger_media_input_action","input_name":fixed("string",json!("対象")),"media_action":action}),
            "TriggerMediaInputAction",
            json!({"inputName":"対象","mediaAction":format!("OBS_WEBSOCKET_MEDIA_INPUT_ACTION_{suffix}")}),
        );
    }
    for (operation, kind) in [
        ("start_stream", "StartStream"),
        ("stop_stream", "StopStream"),
        ("start_record", "StartRecord"),
        ("stop_record", "StopRecord"),
        ("pause_record", "PauseRecord"),
        ("resume_record", "ResumeRecord"),
        ("start_virtual_cam", "StartVirtualCam"),
        ("stop_virtual_cam", "StopVirtualCam"),
        ("toggle_virtual_cam", "ToggleVirtualCam"),
        ("start_replay_buffer", "StartReplayBuffer"),
        ("stop_replay_buffer", "StopReplayBuffer"),
        ("toggle_replay_buffer", "ToggleReplayBuffer"),
        ("save_replay_buffer", "SaveReplayBuffer"),
    ] {
        add(json!({"operation":operation}), kind, Json::Null);
    }
    assert_eq!(cases.len(), 31);
    f.chain("/barrier", "ignore", json!([marker("/barrier")]));
    f.save();
    let status = Status::new(|| {});
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (_reload, rx) = mpsc::channel(1);
    let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
    let driver = async {
        let mut peer = f.peer(&status).await;
        for (address, kind, data) in cases {
            f.trigger(&address, vec![text("対象"), Value::Bool(true), db(7.5)])
                .await;
            let mut req = read(&mut peer).await;
            if matches!(address.as_str(), "/case3" | "/case6" | "/case11") {
                let volume = address == "/case11";
                let target = if volume {
                    json!({"inputName":"対象"})
                } else {
                    json!({"sceneName":data["sceneName"],"sceneItemId":17})
                };
                expect(
                    &req,
                    if volume {
                        "GetInputVolume"
                    } else {
                        "GetSceneItemEnabled"
                    },
                    &target,
                );
                respond(
                    &mut peer,
                    &req,
                    100,
                    if volume {
                        json!({"inputVolumeDb":24.0})
                    } else {
                        json!({"sceneItemEnabled":false})
                    },
                )
                .await;
                req = read(&mut peer).await;
            }
            expect(&req, kind, &data);
            f.trigger("/barrier", vec![]).await;
            f.output("/barrier").await;
            respond(&mut peer, &req, 100, json!({})).await;
            f.output(&address).await;
        }
        f.trigger("/barrier", vec![]).await;
        f.output("/barrier").await;
        exit.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(core, driver)
    })
    .await
    .unwrap();
    result.unwrap();
}
