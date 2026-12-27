use super::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::net::Ipv4Addr;
use tokio::{
    net::TcpListener,
    time::{advance, pause, resume, sleep, timeout},
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
        protocol::CloseFrame,
    },
};

const LIMIT: Duration = Duration::from_secs(4);
const EXPECTED: &str = "D6G2+fxbmK7sh9n9uT3oOFxuLNifaE7gCWoQE1Dvo7U=";

fn key(wait: u64) -> Key {
    Key {
        settings: 1,
        chain: Uuid::nil(),
        run: 2,
        wait,
    }
}

async fn setup() -> (Client, TcpListener, Connection) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let endpoint = SocketAddrV4::new(Ipv4Addr::LOCALHOST, listener.local_addr().unwrap().port());
    (
        Client::new(|_| {}),
        listener,
        Connection {
            endpoint,
            password: None,
        },
    )
}

async fn state(client: &Client, condition: impl Fn(State) -> bool) -> Snapshot {
    timeout(LIMIT, async {
        loop {
            let snapshot = client.snapshot();
            if condition(snapshot.state) {
                return snapshot;
            }
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("state: {:?}", client.snapshot()))
}

async fn socket(listener: &TcpListener) -> wire::Socket {
    timeout(LIMIT, async {
        let (tcp, _) = listener.accept().await.unwrap();
        accept_hdr_async(tcp, |req: &Request, mut response: Response| {
            assert_eq!(req.headers()["Sec-WebSocket-Protocol"], "obswebsocket.json");
            response.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                "obswebsocket.json".parse().unwrap(),
            );
            Ok(response)
        })
        .await
        .unwrap()
    })
    .await
    .unwrap()
}

async fn send(ws: &mut wire::Socket, value: Value) {
    ws.send(Message::text(value.to_string())).await.unwrap();
}

async fn read(ws: &mut wire::Socket) -> Value {
    let msg = timeout(LIMIT, ws.next()).await.unwrap().unwrap().unwrap();
    serde_json::from_str(msg.to_text().unwrap()).unwrap()
}

async fn hello(ws: &mut wire::Socket, auth: bool) {
    let mut hello = json!({"op":0,"d":{"obsWebSocketVersion":"5.7.6","rpcVersion":2}});
    if auth {
        hello["d"]["authentication"] = json!({"salt":"Salt","challenge":"Challenge"});
    }
    send(ws, hello).await;
    let identify = read(ws).await;
    assert_eq!(identify["op"], 1);
    assert_eq!(identify["d"]["rpcVersion"], 1);
    assert_eq!(identify["d"]["eventSubscriptions"], 0);
    if auth {
        // Fixed independent vector (Windows .NET SHA256 + Convert.ToBase64String).
        assert!(identify["d"]["authentication"] == EXPECTED);
    } else {
        assert!(identify["d"].get("authentication").is_none());
    }
}

async fn ready(client: &Client, listener: &TcpListener) -> (wire::Socket, u64) {
    let mut ws = socket(listener).await;
    hello(&mut ws, false).await;
    assert_eq!(client.snapshot().state, State::Identifying);
    send(&mut ws, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
    let snap = state(client, |s| s == State::Ready).await;
    (ws, snap.generation)
}

async fn online() -> (Client, TcpListener, wire::Socket, u64) {
    let (client, listener, config) = setup().await;
    assert_eq!(client.snapshot().state, State::Disabled);
    assert!(matches!(
        client.submit(key(0), 0, Operation::List(List::Scenes {})),
        Err(Failure::NotReady)
    ));
    client.apply(1, Some(config));
    let (ws, generation) = ready(&client, &listener).await;
    (client, listener, ws, generation)
}

fn program(client: &Client, generation: u64, n: u64) -> Ticket {
    client
        .submit(key(n), generation, Operation::Program(n.to_string()))
        .unwrap()
}

#[tokio::test]
async fn unavailable_requires_current_registration_and_failed_get_never_sets() {
    let (client, listener, config) = setup().await;
    client.apply(1, Some(config));
    let generation = client.snapshot().generation;
    let op = || Operation::Program("one".into());
    assert!(matches!(
        client.submit(key(1), generation, op()),
        Err(Failure::Unavailable)
    ));
    assert!(matches!(
        client.submit(key(1), generation + 1, op()),
        Err(Failure::NotReady)
    ));
    assert!(matches!(
        client.submit(
            Key {
                settings: 2,
                ..key(1)
            },
            generation,
            op()
        ),
        Err(Failure::NotReady)
    ));
    let (mut ws, g) = ready(&client, &listener).await;
    let t = client
        .submit(key(2), g, Operation::AdjustVolume("one".into(), 1.0))
        .unwrap();
    let get = read(&mut ws).await;
    assert_eq!(get["d"]["requestType"], "GetInputVolume");
    let other = program(&client, g, 3);
    send(&mut ws, reply(&get, 600)).await;
    assert_eq!(t.wait().await.outcome, Outcome::Rejected(600));
    let next = read(&mut ws).await;
    assert_eq!(next["d"]["requestType"], "SetCurrentProgramScene");
    send(&mut ws, reply(&next, 100)).await;
    assert_eq!(other.wait().await.outcome, Outcome::Success);
    client.shutdown().await;
}

fn reply(request: &Value, code: u32) -> Value {
    assert_eq!(request["op"], 6);
    json!({"op":7,"d":{
        "requestId":request["d"]["requestId"], "requestType":request["d"]["requestType"],
        "requestStatus":{"code":code,"result":code==100,"comment":"private diagnostic"}
    }})
}

#[tokio::test]
async fn dpapi_and_authenticated_connection() {
    let (client, listener, mut config) = setup().await;
    let addr = config.endpoint;
    let blob = protect(addr, "秘密abc".into()).await.unwrap();
    assert!(!blob.0.contains("秘密abc"));
    assert_eq!(
        protect(addr, String::new()).await.err(),
        Some(Failure::Protect)
    );
    for (target, secret, expected) in [
        (
            SocketAddrV4::new(*addr.ip(), addr.port() ^ 1),
            blob.clone(),
            Failure::Unprotect,
        ),
        (
            SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 2), addr.port()),
            blob.clone(),
            Failure::Unprotect,
        ),
        (addr, Protected("not-base64!".into()), Failure::InvalidBlob),
        (addr, Protected("YWJj".into()), Failure::Unprotect),
    ] {
        let error = secret::response(target, secret, String::new(), String::new())
            .await
            .err();
        assert_eq!(error, Some(expected));
    }
    config.password = Some(blob);
    client.apply(1, Some(config.clone()));
    let mut ws = socket(&listener).await;
    hello(&mut ws, true).await;
    send(&mut ws, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
    state(&client, |s| s == State::Ready).await;
    ws.close(Some(CloseFrame {
        code: 4009.into(),
        reason: "private diagnostic".into(),
    }))
    .await
    .unwrap();
    let suspended = state(&client, |s| s == State::Suspended(Failure::Close(4009))).await;
    assert!(!format!("{suspended:?}").contains("private"));
    pause();
    advance(Duration::from_secs(120)).await;
    resume();
    assert_eq!(client.snapshot(), suspended);
    client.apply(2, Some(config));
    let (_ws, next) = ready(&client, &listener).await;
    assert!(next > suspended.generation);
    client.shutdown().await;
}

#[tokio::test]
async fn unsupported_rpc_and_close_codes_suspend() {
    let (client, listener, config) = setup().await;
    for code in [0, 4010, 4012] {
        client.apply(1, Some(config.clone()));
        let mut ws = socket(&listener).await;
        hello(&mut ws, false).await;
        let failure = if code == 0 {
            send(&mut ws, json!({"op":2,"d":{"negotiatedRpcVersion":2}})).await;
            Failure::Unsupported
        } else {
            ws.close(Some(CloseFrame {
                code: code.into(),
                reason: "".into(),
            }))
            .await
            .unwrap();
            Failure::Close(code)
        };
        state(&client, |s| s == State::Suspended(failure)).await;
    }
    client.shutdown().await;
}

#[tokio::test]
async fn probe_separate_from_runtime_and_capabilities() {
    let (client, listener, config) = setup().await;
    let server = async {
        let mut ws = socket(&listener).await;
        hello(&mut ws, false).await;
        send(&mut ws, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
        let req = read(&mut ws).await;
        assert_eq!(req["d"]["requestType"], "GetVersion");
        assert!(matches!(
            Client::probe(config.clone()).await,
            Err(Failure::Full)
        ));
        let mut data = reply(&req, 100);
        data["d"]["responseData"] =
            json!({"obsWebSocketVersion":"5.7.6","availableRequests":["GetVersion"]});
        send(&mut ws, data).await;
    };
    let (version, ()) = tokio::join!(Client::probe(config.clone()), server);
    let version = version.unwrap();
    assert_eq!(version.obs_web_socket_version.as_deref(), Some("5.7.6"));
    assert_eq!(version.available_requests.unwrap(), ["GetVersion"]);
    assert_eq!(client.snapshot().state, State::Disabled);
    client.shutdown().await;
}

#[tokio::test]
async fn sent_list_holds_its_slot_and_missing_array_does_not_break_control() {
    let (client, _listener, mut ws, g) = online().await;
    let monitor = client.monitor();
    let list = monitor
        .candidates(
            key(1),
            g,
            List::GroupItems {
                container: "字幕".into(),
            },
        )
        .unwrap();
    let request = read(&mut ws).await;
    assert_eq!(request["d"]["requestType"], "GetGroupSceneItemList");
    assert_eq!(request["d"]["requestData"], json!({"sceneName":"字幕"}));
    let control = program(&client, g, 2);
    assert!(matches!(
        monitor.candidates(key(3), g, List::Audio {}),
        Err(Failure::Full)
    ));
    send(&mut ws, reply(&request, 100)).await;
    assert_eq!(
        list.wait().await.outcome,
        Outcome::ReadFailed(Failure::Malformed)
    );
    let next = read(&mut ws).await;
    assert_eq!(next["d"]["requestType"], "SetCurrentProgramScene");
    send(&mut ws, reply(&next, 100)).await;
    assert_eq!(control.wait().await.outcome, Outcome::Success);
    client.shutdown().await;
}

#[test]
fn candidate_projection_limits_after_filtering_and_distinguishes_unknown_from_empty() {
    let parse = |category: List, inputs: Value| {
        category
            .parse(&serde_json::value::to_raw_value(&json!({"inputs":inputs})).unwrap())
            .unwrap()
    };
    let mut inputs = vec![json!({"inputKindCaps":0,"inputName":"picture"}); 501];
    inputs.push(json!({"inputKindCaps":6,"inputName":"mic","private":"unused"}));
    let audio = parse(List::Audio {}, json!(inputs));
    assert!(!audio.truncated && !audio.unavailable);
    assert_eq!(json!(audio.items), json!([{"name":"mic","id":null}]));
    let missing = parse(List::Audio {}, json!([{"inputName":"old"}]));
    assert!(missing.unavailable);
    let empty = parse(List::Audio {}, json!([]));
    assert!(!empty.unavailable && !empty.truncated && empty.items.is_empty());
    let mixed = parse(
        List::Audio {},
        json!([{"inputKindCaps":2,"inputName":"A"},{"inputName":"B"}]),
    );
    assert!(!mixed.unavailable && mixed.truncated && mixed.items.len() == 1);
    let media = parse(
        List::Media {},
        json!([
            {"unversionedInputKind":"ffmpeg_source","inputName":"file"},{"inputKind":"vlc_source","inputName":"playlist"},
            {"unversionedInputKind":"other","inputKind":"vlc_source","inputName":"other"},{}
        ]),
    );
    assert!(media.truncated);
    assert_eq!(
        media
            .items
            .iter()
            .map(|i| i.name.as_str())
            .collect::<Vec<_>>(),
        ["file", "playlist"]
    );
}

#[tokio::test]
async fn queue_limits_priority_cancellation_and_late_responses() {
    let (client, _listener, mut ws, g) = online().await;
    let first = program(&client, g, 0);
    let request = read(&mut ws).await;
    assert_eq!(first.cancel(), Stage::Awaiting);
    assert_eq!(
        first.wait().await.outcome,
        Outcome::Unknown(Failure::Cancelled)
    );
    let list = client
        .submit(key(11), g, Operation::List(List::Scenes {}))
        .unwrap();
    assert!(matches!(
        client.submit(key(12), g, Operation::List(List::Scenes {})),
        Err(Failure::Full)
    ));
    let mut queued = (1..=8).map(|i| program(&client, g, i)).collect::<Vec<_>>();
    assert!(matches!(
        client.submit(key(9), g, Operation::Program("9".into())),
        Err(Failure::Full)
    ));
    let cancelled = queued.remove(0);
    assert_eq!(cancelled.cancel(), Stage::Unsent);
    assert_eq!(
        cancelled.wait().await.outcome,
        Outcome::Unsent(Failure::Cancelled)
    );
    let late = reply(&request, 100);
    send(&mut ws, late.clone()).await;
    let mut ids = std::collections::HashSet::new();
    for i in 2..=8 {
        let req = read(&mut ws).await;
        assert!(ids.insert(req["d"]["requestId"].clone()));
        assert_eq!(req["d"]["requestData"]["sceneName"], i.to_string());
        if i == 2 {
            send(&mut ws, late.clone()).await;
        }
        let code = if i == 2 { 204 } else { 100 };
        send(&mut ws, reply(&req, code)).await;
    }
    let req = read(&mut ws).await;
    assert_eq!(req["d"]["requestType"], "GetSceneList");
    let mut data = reply(&req, 100);
    let scenes: Vec<_> = (0..501)
        .map(|i| json!({"sceneName":i.to_string()}))
        .collect();
    data["d"]["responseData"] = json!({"scenes":scenes});
    let before = Instant::now();
    send(&mut ws, data).await;
    let done = list.wait().await;
    assert_eq!(done.outcome, Outcome::Success);
    let batch = done.candidates.unwrap();
    assert!(batch.truncated);
    assert_eq!(batch.items.len(), 500);
    assert_eq!(batch.items.last().unwrap().name, "499");
    assert!((before..=Instant::now()).contains(&(batch.stale_at - Duration::from_secs(60))));
    for ticket in queued {
        let done = ticket.wait().await;
        assert_eq!(
            done.outcome,
            if done.key.wait == 2 {
                Outcome::Rejected(204)
            } else {
                Outcome::Success
            }
        );
    }
    client.shutdown().await;
}

#[tokio::test]
async fn logical_operation_cannot_interleave_or_send_cancelled_set() {
    let (client, _listener, mut ws, g) = online().await;
    for cancel in [true, false] {
        let toggle = client
            .submit(
                key(1),
                g,
                Operation::ToggleItem {
                    container: "Group".into(),
                    id: 13,
                },
            )
            .unwrap();
        let get = read(&mut ws).await;
        assert_eq!(get["d"]["requestType"], "GetSceneItemEnabled");
        let other = program(&client, g, 2);
        if cancel {
            toggle.cancel();
        }
        let mut response = reply(&get, 100);
        response["d"]["responseData"] = json!({"sceneItemEnabled":false});
        send(&mut ws, response).await;
        if !cancel {
            let set = read(&mut ws).await;
            assert_eq!(set["d"]["requestType"], "SetSceneItemEnabled");
            assert_eq!(set["d"]["requestData"]["sceneItemEnabled"], true);
            assert_ne!(get["d"]["requestId"], set["d"]["requestId"]);
            send(&mut ws, reply(&set, 100)).await;
        }
        let req = read(&mut ws).await;
        assert_eq!(req["d"]["requestType"], "SetCurrentProgramScene");
        send(&mut ws, reply(&req, 100)).await;
        assert_eq!(other.wait().await.outcome, Outcome::Success);
        assert_eq!(
            toggle.wait().await.outcome,
            if cancel {
                Outcome::ReadFailed(Failure::Cancelled)
            } else {
                Outcome::Success
            }
        );
    }
    client.shutdown().await;
}

#[tokio::test]
async fn disconnect_does_not_replay_and_stale_generation_cannot_submit() {
    let (client, listener, mut ws, g) = online().await;
    let started = program(&client, g, 1);
    let old = read(&mut ws).await;
    let queued = program(&client, g, 2);
    drop(ws);
    assert!(matches!(started.wait().await.outcome, Outcome::Unknown(_)));
    assert!(matches!(queued.wait().await.outcome, Outcome::Unsent(_)));
    let (mut next, new_g) = ready(&client, &listener).await;
    assert!(new_g > g);
    assert!(matches!(
        client.submit(key(3), g, Operation::List(List::Scenes {})),
        Err(Failure::NotReady)
    ));
    let current = program(&client, new_g, 4);
    let new = read(&mut next).await;
    assert_eq!(new["d"]["requestData"]["sceneName"], "4");
    send(&mut next, reply(&old, 100)).await;
    send(&mut next, reply(&new, 500)).await;
    assert_eq!(current.wait().await.outcome, Outcome::Rejected(500));
    client.apply(2, None);
    assert_eq!(client.snapshot().state, State::Disabled);
    assert!(matches!(
        timeout(LIMIT, next.next()).await.unwrap(),
        Some(Ok(Message::Close(_)))
    ));
    client.shutdown().await;
}

#[tokio::test]
async fn only_unexplained_foreign_id_protects_on_disconnect() {
    for foreign in [false, true] {
        let (client, _listener, mut ws, g) = online().await;
        let first = program(&client, g, 1);
        let old = read(&mut ws).await;
        send(&mut ws, reply(&old, 100)).await;
        assert_eq!(first.wait().await.outcome, Outcome::Success);
        let next = program(&client, g, 2);
        read(&mut ws).await;
        let mut late = reply(&old, 100);
        if foreign {
            late["d"]["requestId"] = json!(Uuid::new_v4());
        }
        send(&mut ws, late).await;
        // An abrupt TCP drop is itself a WebSocket protocol error; use an
        // ordinary Close to isolate the effect of the preceding response ID.
        ws.close(Some(CloseFrame {
            code: 1000.into(),
            reason: "".into(),
        }))
        .await
        .unwrap();
        let result = next.wait().await.outcome;
        assert_eq!(
            result,
            Outcome::Unknown(if foreign {
                Failure::Malformed
            } else {
                Failure::Close(1000)
            })
        );
        client.shutdown().await;
    }
}

#[tokio::test]
async fn response_timeout_and_queued_deadline() {
    let (client, _listener, mut ws, g) = online().await;
    let first = program(&client, g, 1);
    let request = read(&mut ws).await;
    let second = program(&client, g, 2);
    let last = program(&client, g, 3);
    let list = client
        .submit(key(4), g, Operation::List(List::Scenes {}))
        .unwrap();
    pause();
    advance(Duration::from_millis(2100)).await;
    resume();
    // Real sockets run on the same runtime; leave virtual time paused for
    // the second interval only after the second request is observed.
    send(&mut ws, reply(&request, 100)).await;
    assert_eq!(first.wait().await.outcome, Outcome::Success);
    read(&mut ws).await;
    pause();
    advance(Duration::from_millis(2100)).await;
    resume();
    assert_eq!(last.wait().await.outcome, Outcome::Unsent(Failure::Timeout));
    assert_eq!(list.wait().await.outcome, Outcome::Unsent(Failure::Timeout));
    assert_eq!(
        second.wait().await.outcome,
        Outcome::Unknown(Failure::Timeout)
    );
    client.shutdown().await;
}

#[tokio::test]
async fn malformed_responses_and_message_limits() {
    for bad in 0..6 {
        let (client, _listener, mut ws, g) = online().await;
        assert!(matches!(
            client.submit(key(3), g, Operation::Program("a".repeat(MIB))),
            Err(Failure::TooLarge)
        ));
        let ticket = program(&client, g, 1);
        let req = read(&mut ws).await;
        let mut data = reply(&req, 100);
        match bad {
            0 => data["d"]["requestType"] = json!("GetVersion"),
            1 => data["op"] = json!(6),
            2 => data["d"]["requestStatus"]["result"] = json!(false),
            _ => (),
        }
        let text = match bad {
            3 => "{".to_string(),
            4 => " ".repeat(MIB + 1),
            5 => data.to_string().replace("\"op\":7", "\"op\":7,\"op\":7"),
            _ => data.to_string(),
        };
        let _ = ws.send(Message::text(text)).await;
        let expected = if bad == 4 {
            Failure::TooLarge
        } else {
            Failure::Malformed
        };
        assert_eq!(ticket.wait().await.outcome, Outcome::Unknown(expected));
        client.shutdown().await;
    }
}

#[tokio::test]
async fn idle_ping_pong_then_missing_pong_and_retry() {
    let (client, listener, mut ws, g) = online().await;
    pause();
    advance(Duration::from_secs(31)).await;
    resume();
    let Message::Ping(nonce) = timeout(LIMIT, ws.next()).await.unwrap().unwrap().unwrap() else {
        panic!()
    };
    ws.send(Message::Pong(nonce)).await.unwrap();
    let ticket = program(&client, g, 1);
    let req = read(&mut ws).await;
    send(&mut ws, reply(&req, 100)).await;
    assert_eq!(ticket.wait().await.outcome, Outcome::Success);
    pause();
    advance(Duration::from_secs(31)).await;
    resume();
    assert!(matches!(
        timeout(LIMIT, ws.next()).await.unwrap(),
        Some(Ok(Message::Ping(_)))
    ));
    pause();
    advance(Duration::from_secs(6)).await;
    resume();
    state(&client, |s| {
        matches!(s, State::Retrying(Failure::Timeout, _))
    })
    .await;
    let (_ws, new_generation) = ready(&client, &listener).await;
    assert!(new_generation > g);
    client.shutdown().await;
}

#[tokio::test]
async fn no_hello_times_out_and_disabled_stops_retry() {
    let (client, listener, config) = setup().await;
    client.apply(1, Some(config));
    let _ws = socket(&listener).await;
    state(&client, |s| s == State::Identifying).await;
    pause();
    advance(Duration::from_secs(3)).await;
    resume();
    state(&client, |s| {
        matches!(s, State::Retrying(Failure::Timeout, _))
    })
    .await;
    client.apply(2, None);
    pause();
    advance(Duration::from_secs(60)).await;
    resume();
    assert_eq!(client.snapshot().state, State::Disabled);
    assert!(
        timeout(Duration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
    client.shutdown().await;
}

#[tokio::test]
async fn initially_offline_then_ready_without_actions() {
    let (client, listener, config) = setup().await;
    let addr = config.endpoint;
    drop(listener);
    client.apply(1, Some(config));
    state(&client, |s| {
        matches!(s, State::Retrying(Failure::Transport | Failure::Timeout, _))
    })
    .await;
    let listener = TcpListener::bind(addr).await.unwrap();
    let (_ws, g) = ready(&client, &listener).await;
    assert!(g >= 2);
    client.shutdown().await;
}

#[tokio::test]
async fn worker_loss_releases_active_and_queued_waiters() {
    let (client, _listener, mut ws, g) = online().await;
    let active = program(&client, g, 1);
    read(&mut ws).await;
    let queued = program(&client, g, 2);
    client.task.as_ref().unwrap().abort();
    assert_eq!(active.wait().await.outcome, Outcome::Unknown(Failure::Lost));
    assert_eq!(queued.wait().await.outcome, Outcome::Unsent(Failure::Lost));
    assert_eq!(client.snapshot().state, State::Stopped);
}

#[tokio::test]
async fn cancellation_on_both_sides_of_start_send_before_flush() {
    use futures_util::Sink;
    use std::{future::poll_fn, pin::Pin};
    let (_client, listener, config) = setup().await;
    let server = async {
        let mut peer = socket(&listener).await;
        hello(&mut peer, false).await;
        send(&mut peer, json!({"op":2,"d":{"negotiatedRpcVersion":1}})).await;
        peer
    };
    let (socket, mut peer) = tokio::join!(wire::connect(&config, || {}), server);
    let mut ws = socket.unwrap();
    for cancel_first in [true, false] {
        let (tx, rx) = oneshot::channel();
        let cancel = Cancellation(Arc::new(Mutex::new(Progress {
            terminal: None,
            unmatched: false,
            key: key(1),
            generation: 1,
            request: None,
            stage: Stage::Unsent,
            modifying: false,
            reply: Some(tx),
        })));
        let mut frame = wire::Frame::first(&Operation::Program(cancel_first.to_string())).unwrap();
        poll_fn(|cx| Pin::new(&mut ws).poll_ready(cx))
            .await
            .unwrap();
        if cancel_first {
            assert_eq!(cancel.cancel(), Stage::Unsent);
        }
        let until = Instant::now() + LIMIT;
        let started = wire::begin(&mut ws, &mut frame, &cancel.0, until, until).unwrap();
        assert_eq!(started.is_some(), !cancel_first);
        if !cancel_first {
            assert_eq!(cancel.cancel(), Stage::Started);
        }
        let outcome = rx.await.unwrap().outcome;
        assert_eq!(cancel.terminal(), Some(outcome));
        assert_eq!(cancel.stop(), None);
        assert_eq!(
            outcome,
            if cancel_first {
                Outcome::Unsent(Failure::Cancelled)
            } else {
                Outcome::Unknown(Failure::Cancelled)
            }
        );
    }
    ws.flush().await.unwrap();
    // The second request is observable despite cancellation before flush;
    // the first must never have entered the socket buffer.
    assert_eq!(
        read(&mut peer).await["d"]["requestData"]["sceneName"],
        "false"
    );
}

#[tokio::test]
async fn terminal_slots_retained_until_collection_and_settings_change_invalidates() {
    let (client, _listener, mut ws, g) = online().await;
    let mut held = Vec::new();
    for n in 0..9 {
        let ticket = program(&client, g, n);
        let req = read(&mut ws).await;
        send(&mut ws, reply(&req, 100)).await;
        held.push(ticket);
    }
    assert!(matches!(
        client.submit(key(10), g, Operation::Program("10".into())),
        Err(Failure::Full)
    ));
    assert_eq!(held.pop().unwrap().wait().await.outcome, Outcome::Success);
    let started = program(&client, g, 10);
    read(&mut ws).await;
    let list = client
        .submit(key(11), g, Operation::List(List::Scenes {}))
        .unwrap();
    let current = client.owner.shared.lock().unwrap().connection.clone();
    client.apply(2, current);
    assert_eq!(
        client.snapshot(),
        Snapshot {
            state: State::Ready,
            generation: g
        }
    );
    assert_eq!(
        started.wait().await.outcome,
        Outcome::Unknown(Failure::Cancelled)
    );
    assert_eq!(
        list.wait().await.outcome,
        Outcome::Unsent(Failure::Cancelled)
    );
    assert!(matches!(
        client.submit(key(12), g, Operation::List(List::Scenes {})),
        Err(Failure::NotReady)
    ));
    client.shutdown().await;
}
