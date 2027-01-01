use super::*;
use api::CHAIN_FILE;
use chainhub::config::chain_file::MAX_BYTES;
use futures_util::FutureExt;
use std::{path::PathBuf, time::Instant};

fn fixture() -> String {
    let id = uuid::Uuid::from_u128(1);
    json!({"format":"chainhub.action-chains","format_version":1,"product_version":"1.1.0",
        "root_chain_id":id,"midi_outputs":[],
        "chains":[{"id":id,"name":"Test","retrigger":"ignore","actions":[]}]})
    .to_string()
}

fn request(body: Body) -> Request {
    Request::post(CHAIN_FILE)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, ORIGIN)
        .header(header::AUTHORIZATION, AUTH)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

async fn send(app: &Router, req: Request, status: u16) -> Response {
    let response = TowerToHyperService::new(app.clone())
        .call(req)
        .await
        .unwrap();
    assert_eq!(response.status(), status);
    response
}

#[tokio::test]
async fn pair_file_capability() {
    let (tx, _rx) = mpsc::channel(1);
    let app = routes(api::Api::new(Status::new(|| {}), tx, PathBuf::new()));
    let mut doc: serde_json::Value = serde_json::from_str(&fixture()).unwrap();
    doc["format_version"] = json!(4);
    doc["http_profiles"] = json!([]);
    let n = json!({"source":"fixed","value":{"type":"int32","value":1}});
    doc["chains"][0]["actions"] = json!([{"kind":"midi","message":"note_on_off","channel":n,"note":n,"velocity":n,"output":{"mode":"default"},"hold_ms":0}]);
    for (pair, status) in [(false, 400), (true, 200)] {
        let mut req = request(Body::from(doc.to_string()));
        req.headers_mut()
            .insert("x-chainhub-keyboard", "keyboard_v2".parse().unwrap());
        req.headers_mut()
            .insert("x-chainhub-http", "http_v1".parse().unwrap());
        if pair {
            req.headers_mut()
                .insert("x-chainhub-pair", "pair_v1".parse().unwrap());
        }
        let r = send(&app, req, status).await;
        assert_eq!(r.headers().contains_key("x-chainhub-pair"), pair);
    }
}
#[tokio::test]
async fn contract_and_isolation() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let (tx, mut rx) = mpsc::channel(1);
    let app = routes(api::Api::new(Status::new(|| {}), tx, dir.clone()));
    #[cfg(feature = "trial")]
    crate::trial::boundary(0);
    let before = call(&app, "/api/status", None, 200).await;
    assert_eq!(before["expired"], cfg!(feature = "trial"));
    for (key, value, status) in [
        (header::HOST, "localhost", 403),
        (header::ORIGIN, "http://localhost", 403),
        (header::AUTHORIZATION, "", 401),
        (header::CONTENT_TYPE, "text/plain", 415),
        (header::CONTENT_ENCODING, "gzip", 415),
    ] {
        let mut req = request(Body::empty());
        req.headers_mut().insert(key, value.parse().unwrap());
        send(&app, req, status).await;
    }
    for (key, status) in [(header::ORIGIN, 403), (header::AUTHORIZATION, 401)] {
        let mut req = request(Body::empty());
        req.headers_mut().remove(key);
        send(&app, req, status).await;
    }
    for method in [axum::http::Method::GET, axum::http::Method::PUT] {
        let mut req = request(Body::empty());
        *req.method_mut() = method;
        send(&app, req, 405).await;
    }
    let mut req = request(Body::empty());
    req.headers_mut()
        .insert(header::CONTENT_LENGTH, (MAX_BYTES + 1).into());
    send(&app, req, 413).await;
    for (path, limit) in [
        ("/api/config/validate", 2 * 1024 * 1024),
        ("/api/config/apply", 2 * 1024 * 1024),
        ("/api/preview", 16384),
    ] {
        let mut req = request(Body::from(vec![0; limit + 1]));
        *req.uri_mut() = path.parse().unwrap();
        send(&app, req, 413).await;
    }
    let ok = send(&app, request(Body::from(fixture())), 200).await;
    assert_eq!(ok.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(ok.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(ok.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(ok.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    let body = to_bytes(ok.into_body(), MAX_BYTES).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        serde_json::from_str::<Value>(&fixture()).unwrap()
    );
    let invalid = fixture().replace(
        "\"actions\":[]",
        r#""actions":[{"kind":"call_chain","chain_id":"00000000-0000-0000-0000-000000000002"}]"#,
    );
    assert_eq!(
        call(&app, CHAIN_FILE, Some(invalid), 422).await,
        json!({"error":"chain_file","code":"missing_call","path":"chains[0].actions[0].chain_id"})
    );
    let private = fixture().replace(
        "\"actions\":[]",
        r#""actions":[],"SECRET.name":"SECRET.value""#,
    );
    assert!(
        !call(&app, CHAIN_FILE, Some(private), 422)
            .await
            .to_string()
            .contains("SECRET")
    );
    assert_eq!(
        call(&app, CHAIN_FILE, Some("{".into()), 400).await["code"],
        "json"
    );
    assert_eq!(
        call(&app, "/api/status", None, 200).await["expired"],
        before["expired"]
    );
    assert!(!dir.exists() && rx.try_recv().is_err());
}

fn stalled() -> Body {
    Body::from_stream(futures_util::stream::pending::<
        Result<axum::body::Bytes, io::Error>,
    >())
}

#[tokio::test(start_paused = true)]
async fn bounded_reception_and_recovery() {
    use axum::body::Bytes;
    let app = routes(api::Api::new(
        Status::new(|| {}),
        mpsc::channel(1).0,
        PathBuf::new(),
    ));
    for _ in 0..3 {
        let mut a = Box::pin(send(&app, request(stalled()), 408));
        let mut b = Box::pin(send(&app, request(stalled()), 408));
        assert!(a.as_mut().now_or_never().is_none());
        assert!(b.as_mut().now_or_never().is_none());
        assert_eq!(
            call(&app, CHAIN_FILE, Some(fixture()), 503).await["code"],
            "busy"
        );
        drop(a);
        let errors = vec![
            Ok(Bytes::from_static(b"{")),
            Err(io::Error::other("SECRET")),
        ];
        let fail = Body::from_stream(futures_util::stream::iter(errors));
        let resp = send(&app, request(fail), 400).await;
        let bytes = to_bytes(resp.into_body(), 1024).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
            "receive"
        );
        let chunks = vec![
            Ok::<_, io::Error>(Bytes::from(vec![32; MAX_BYTES])),
            Ok(Bytes::from_static(b" ")),
        ];
        let req = request(Body::from_stream(futures_util::stream::iter(chunks)));
        send(&app, req, 413).await;
        let start = tokio::time::Instant::now();
        b.await;
        assert_eq!(start.elapsed(), Duration::from_secs(3));
        let (x, y) = tokio::join!(
            call(&app, CHAIN_FILE, Some(fixture()), 200),
            call(&app, CHAIN_FILE, Some(fixture()), 200)
        );
        assert_eq!(x, y);
    }
}

fn large() -> String {
    let mut v: Value = serde_json::from_str(&fixture()).unwrap();
    v["chains"][0]["actions"] = Value::Array(vec![
        json!({"kind":"osc","address":"/test","arguments":[
        {"source":"fixed","value":{"type":"string","value":"a".repeat(137)}}]});
        2048
    ]);
    let mut text = v.to_string();
    assert!(text.len() < MAX_BYTES);
    text.push_str(&" ".repeat(MAX_BYTES - text.len()));
    text
}

#[tokio::test]
async fn overload_during_live_chain() {
    use tokio::net::UdpSocket as Socket;
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let sink = Socket::bind("127.0.0.1:0").await.unwrap();
    let addr = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut cfg = json!(chainhub::config::RawConfig::default());
    cfg["osc"]["receive"]["port"] = json!(addr.port());
    cfg["osc"]["default_destination"]["port"] = json!(sink.local_addr().unwrap().port());
    let id = uuid::Uuid::new_v4();
    cfg["chains"] = json!([{"id":id,"name":"live","retrigger":"ignore","actions":[
        {"kind":"osc","address":"/start","arguments":[]},
        {"kind":"wait","duration_ms":{"source":"fixed","value":{"type":"int32","value":300}}},
        {"kind":"osc","address":"/end","arguments":[]}
    ]}]);
    cfg["triggers"] = json!([{"id":uuid::Uuid::new_v4(),"name":"input","enabled":true,"match":{"mode":"address_only","address":"/go"},"chain_id":id}]);
    let original = cfg.to_string();
    fs::write(dir.join("config.json"), &original).unwrap();
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx, dir.clone()));
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let core = crate::core::run_in(dir.clone(), &status, &mut stop, &mut halt, rx);
    let exercise = async {
        while status.configuration().0 == 0 {
            tokio::task::yield_now().await;
        }
        let view = call(&app, "/api/config", None, 200).await;
        let payload = large();
        let mut buf = [0; 64];
        sink.send_to(b"/go\0,\0\0\0", addr).await.unwrap();
        let n = sink.recv(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"/start\0"));
        let start = Instant::now();
        let mut slow = Box::pin(send(&app, request(stalled()), 408));
        assert!(slow.as_mut().now_or_never().is_none());
        let mut done = false;
        let mut count = 0;
        let mut max_get = Duration::ZERO;
        while !done {
            let mut job = Box::pin(send(&app, request(Body::from(payload.clone())), 200));
            assert!(job.as_mut().now_or_never().is_none());
            send(&app, request(Body::empty()), 503).await;
            let t = Instant::now();
            assert_eq!(call(&app, "/api/config", None, 200).await, view);
            max_get = max_get.max(t.elapsed());
            job.await;
            count += 1;
            if let Ok(n) = sink.try_recv(&mut buf) {
                assert!(buf[..n].starts_with(b"/end\0"));
                done = true;
            }
        }
        println!(
            "live elapsed_us={} checks={count} busy={count} config_get={count} max_get_us={}",
            start.elapsed().as_micros(),
            max_get.as_micros()
        );
        drop(slow);
        assert_eq!(status.configuration().0, 1);
        assert_eq!(
            fs::read_to_string(dir.join("config.json")).unwrap(),
            original
        );
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(10), async {
        let (result, ()) = tokio::join!(core, exercise);
        result.unwrap();
    })
    .await
    .unwrap();
    fs::remove_dir_all(dir).unwrap();
}
