use super::*;
use chainhub::config::RawConfig;

async fn accept(listener: &TcpListener, path: &str) -> TcpStream {
    let (s, _) = listener.accept().await.unwrap();
    let mut data = vec![];
    while !data.ends_with(b"\r\n\r\n") {
        s.readable().await.unwrap();
        let mut b = [0; 512];
        match s.try_read(&mut b) {
            Ok(n) if n > 0 => data.extend_from_slice(&b[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            _ => panic!("no request"),
        }
    }
    assert!(data.starts_with(format!("GET /{path} HTTP/1.1\r\n").as_bytes()));
    s
}
async fn reply(s: TcpStream, code: u16) {
    s.writable().await.unwrap();
    let b = format!("HTTP/1.1 {code} result\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    assert_eq!(s.try_write(b.as_bytes()).unwrap(), b.len());
}
#[tokio::test]
async fn http_loop_calls_obs_barriers_and_reload() {
    let mut f = Fixture::new().await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let id = Uuid::new_v4();
    f.config["http"] = json!({"enabled":true,"approvals":[],"profiles":[{"id":id,"name":"test","origin":format!("http://{}",l.local_addr().unwrap()),"auth":{"kind":"none"}}]});
    let req = |path: &str, stop: bool| json!({"kind":"http_request","profile_id":id,"method":"GET","path":format!("/{path}"),"headers":[],"query":[],"timeout_ms":4000,"body":null,"stop_on_failure":stop});
    let call = |id: Uuid| json!({"kind":"call_chain","chain_id":id});
    for stop in [true, false] {
        let mut action = req("private-path", stop);
        action["query"] = json!([{"name":"i","value":{"source":"loop_index"}}]);
        let leaf=f.chain(&format!("/leaf{stop}"),"ignore",json!([{"kind":"loop","count":fixed("int32",json!(2)),"actions":[action,{"kind":"obs","operation":"pause_record","stop_on_failure":false},marker("/iteration")]}]));
        let mid = f.chain(
            &format!("/mid{stop}"),
            "ignore",
            json!([call(leaf), marker("/mid")]),
        );
        f.chain(
            &format!("/run{stop}"),
            "ignore",
            json!([call(mid), marker("/root")]),
        );
    }
    f.chain("/independent", "ignore", json!([marker("/ok")]));
    f.chain(
        "/restart",
        "restart",
        json!([req("pending", false), marker("/once")]),
    );
    f.chain(
        "/stop",
        "ignore",
        json!([{"kind":"stop_all_chains"},marker("/stopped")]),
    );
    f.chain(
        "/wrong",
        "ignore",
        json!([{"kind":"obs","operation":"pause_record","stop_on_failure":false},marker("/bad")]),
    );
    let mut raw = RawConfig::from_json(&f.config.to_string()).unwrap();
    raw.confirm_http(id).unwrap();
    f.config = json!(raw);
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
            f.output("/ok").await;
        };
        f.trigger("/runtrue", vec![]).await;
        let a = accept(&l, "private-path?i=1").await;
        barrier().await;
        reply(a, 503).await;
        until(|| status.snapshot().active == 0).await;
        barrier().await;
        f.trigger("/runfalse", vec![]).await;
        for i in 1..=2 {
            let a = accept(&l, &format!("private-path?i={i}")).await;
            f.trigger("/runfalse", vec![]).await;
            barrier().await;
            reply(a, 403).await;
            let op = read(&mut peer).await;
            respond(&mut peer, &op, 600, json!({})).await;
            f.output("/iteration").await;
        }
        f.output("/mid").await;
        f.output("/root").await;
        f.trigger("/wrong", vec![]).await;
        let op = read(&mut peer).await;
        respond(&mut peer, &op, 999, json!({})).await;
        until(|| status.snapshot().active == 0).await;
        barrier().await;
        let pending = || async {
            f.trigger("/restart", vec![]).await;
            accept(&l, "pending").await
        };
        for mode in ["restart", "action", "tray", "apply", "exit"] {
            let old = pending().await;
            barrier().await;
            match mode {
                "restart" => {
                    reply(pending().await, 200).await;
                    f.output("/once").await;
                }
                "action" => {
                    f.trigger("/stop", vec![]).await;
                    f.output("/stopped").await;
                }
                "tray" => tray.send(()).await.unwrap(),
                "apply" => {
                    reload.send(Request::Reload).await.unwrap();
                    until(|| status.configuration().0 == 2).await;
                }
                _ => {
                    exit.send_replace(true);
                    break;
                }
            }
            until(|| status.snapshot().active == 0).await;
            let _ = old.try_write(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
            barrier().await;
        }
    };
    let (result, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(core, driver)
    })
    .await
    .unwrap();
    result.unwrap();
    let log = fs::read_to_string(f.folder.join("logs/chainhub.log")).unwrap();
    assert_eq!(log.matches("reason=Status(403)").count(), 2);
    assert!(log.contains("reason=Status(503)") && log.contains("decision=stopped"));
    assert_eq!(log.matches("decision=continued").count(), 4);
    assert!(!log.contains("private-path") && !log.contains("peer-private-marker"));
    assert!(log.contains("decision=invalidated") && log.contains("Rejected(999)"));
}
