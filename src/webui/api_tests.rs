use super::*;
use axum::body::{Body, to_bytes};
use hyper::service::Service;
use serde_json::{Value, json};
use std::{fs, net::UdpSocket, os::windows::fs::OpenOptionsExt};
use tokio::sync::watch;

mod chain_file;

const HOST: &str = "127.0.0.1:51020";
const ORIGIN: &str = "http://127.0.0.1:51020";
const AUTH: &str = "Bearer api-test";

#[tokio::test]
async fn language_storage_and_boundary() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let route = || {
        routes(api::Api::new(
            Status::new(|| {}),
            mpsc::channel(1).0,
            dir.clone(),
        ))
    };
    let app = route();
    let path = "/api/ui/language";
    let file = dir.join("ui-preferences.json");
    let change = Some(json!({"language":"ja","etag":null}).to_string());
    for (method, content, status) in [
        ("GET", "application/json", 413),
        ("POST", "text/plain", 415),
    ] {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, ORIGIN)
            .header(header::AUTHORIZATION, AUTH)
            .header(header::CONTENT_TYPE, content)
            .header(header::CONTENT_LENGTH, 2)
            .body(Body::from("{}"))
            .unwrap();
        assert_eq!(
            TowerToHyperService::new(app.clone())
                .call(req)
                .await
                .unwrap()
                .status(),
            status
        );
    }
    for (auth, origin, size, want) in [
        ("", ORIGIN, 2, 401),
        (AUTH, "", 2, 403),
        (AUTH, "http://localhost", 2, 403),
        (AUTH, ORIGIN, 257, 413),
    ] {
        let req = Request::post(path)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, origin)
            .header(header::AUTHORIZATION, auth)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, size)
            .body(Body::from(" ".repeat(size)))
            .unwrap();
        assert_eq!(
            TowerToHyperService::new(app.clone())
                .call(req)
                .await
                .unwrap()
                .status(),
            want
        );
    }
    assert_eq!(
        call(&app, path, None, 200).await,
        json!({"language":null,"etag":null})
    );
    for bad in [
        r#"{"language":"ja"}"#,
        r#"{"language":"fr","etag":null}"#,
        r#"{"language":"ja","etag":null,"x":1}"#,
        r#"{"language":"ja","language":"en","etag":null}"#,
        r#"{"layout":"US","etag":null}"#,
        r#"{"layout":"JIS","language":"ja","etag":null}"#,
        r#"{"layout":"ASCII"}"#,
    ] {
        call(&app, path, Some(bad.into()), 400).await;
    }
    assert!(!file.exists());
    let peer = route();
    let create = |app: Router| async move {
        let req = Request::post(path)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, ORIGIN)
            .header(header::AUTHORIZATION, AUTH)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"language":"ja","etag":null}"#))
            .unwrap();
        TowerToHyperService::new(app)
            .call(req)
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    let (a, b) = tokio::join!(create(app.clone()), create(peer));
    assert!(matches!((a, b), (200, 409 | 503) | (409 | 503, 200)));
    let first = call(&app, path, None, 200).await;
    assert_eq!(first["language"], "ja");
    assert_eq!(call(&route(), path, None, 200).await, first);
    assert_eq!(
        call(&app, path, change.clone(), 409).await["error"],
        "conflict"
    );
    let update = Some(json!({"language":"en","etag":first["etag"]}).to_string());
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    call(&app, path, update.clone(), 503).await;
    drop(lock);
    assert_eq!(call(&app, path, None, 200).await, first);
    let second = call(&route(), path, update.clone(), 200).await;
    assert_ne!(first["etag"], second["etag"]);
    call(&app, path, update, 409).await;
    assert_eq!(call(&app, path, None, 200).await, second);
    let set_layout = Some(json!({"layout":"JIS","etag":second["etag"]}).to_string());
    let third = call(&app, path, set_layout.clone(), 200).await;
    assert_eq!(third["language"], "en");
    assert_eq!(third["layout"], "JIS");
    call(&route(), path, set_layout, 409).await;
    let fourth = call(
        &app,
        path,
        Some(json!({"language":"ja","etag":third["etag"]}).to_string()),
        200,
    )
    .await;
    assert_eq!(fourth["layout"], "JIS");
    assert_eq!(call(&route(), path, None, 200).await, fourth);
    fs::remove_file(&file).unwrap();
    let only = call(
        &app,
        path,
        Some(json!({"layout":"ASCII","etag":null}).to_string()),
        200,
    )
    .await;
    assert_eq!(only["language"], Value::Null);
    assert_eq!(only["layout"], "ASCII");
    assert_eq!(call(&route(), path, None, 200).await, only);
    for data in [
        "{".into(),
        " ".repeat(1025),
        json!({"version":2,"language":"en","etag":second["etag"]}).to_string(),
    ] {
        fs::write(&file, &data).unwrap();
        call(&app, path, None, 422).await;
        call(&app, path, change.clone(), 422).await;
        assert_eq!(fs::read_to_string(&file).unwrap(), data);
    }
    assert!(!dir.join("config.json").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn language_change_during_wait_keeps_osc_execution() {
    use std::time::Duration;
    use tokio::{net::UdpSocket as Socket, time::timeout};
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let sink = Socket::bind("127.0.0.1:0").await.unwrap();
    let addr = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut cfg = json!(chainhub::config::RawConfig::default());
    cfg["osc"]["receive"]["port"] = json!(addr.port());
    cfg["osc"]["default_destination"] =
        json!({"ip":"127.0.0.1","port":sink.local_addr().unwrap().port()});
    let id = uuid::Uuid::new_v4();
    cfg["chains"] = json!([{"id":id,"name":"language","retrigger":"ignore","actions":[
        {"kind":"osc","address":"/start","arguments":[]},
        {"kind":"wait","duration_ms":{"source":"fixed","value":{"type":"int32","value":500}}},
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
        let mut buf = [0; 64];
        sink.send_to(b"/go\0,\0\0\0", addr).await.unwrap();
        let n = sink.recv(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"/start\0"));
        call(
            &app,
            "/api/ui/language",
            Some(r#"{"language":"en","etag":null}"#.into()),
            200,
        )
        .await;
        let n = sink.recv(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"/end\0"));
        assert_eq!(status.configuration().0, 1);
        assert_eq!(
            fs::read_to_string(dir.join("config.json")).unwrap(),
            original
        );
        exit.send_replace(true);
    };
    timeout(Duration::from_secs(10), async {
        let (result, ()) = tokio::join!(core, exercise);
        result.unwrap()
    })
    .await
    .unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "requires a local browser driver; actual enumeration, MIDI disabled"]
async fn product_browser() {
    browser(false).await
}
#[tokio::test]
#[ignore = "Isolated HTTP editor; local browser driver and temporary configuration"]
async fn http_browser() {
    drive_fixture(true, false, false, true).await
}

#[tokio::test]
#[ignore = "Isolated browser; simulated Loopback backend, MIDI disabled"]
async fn loopback_browser() {
    browser(true).await
}

#[tokio::test]
#[ignore = "Isolated browser; simulated Loopback after Trial deadline"]
async fn c06_edition_browser() {
    #[cfg(feature = "trial")]
    crate::trial::boundary(0);
    browser(true).await
}

#[tokio::test]
#[ignore = "Isolated browser; real status API with a controlled Trial clock"]
async fn c05_visible_browser() {
    #[cfg(feature = "trial")]
    crate::trial::boundary(-7_540_000_000);
    browser(true).await
}

#[tokio::test]
#[ignore = "Isolated Keyboard UI; simulated workers, no global hooks"]
async fn keyboard_browser() {
    drive_browser(true, true, false).await
}
#[tokio::test]
#[ignore = "Isolated keyboard output editor; no trigger or real key input"]
async fn output_browser() {
    drive_browser(true, true, true).await
}
#[tokio::test]
#[ignore = "Isolated language switching; no product configuration writes"]
async fn language_browser() {
    #[cfg(feature = "trial")]
    crate::trial::boundary(-7_540_000_000);
    drive_browser(true, false, true).await
}
#[tokio::test]
#[ignore = "Run with the same fresh fixture UUID across isolated Full / Trial processes"]
async fn language_shared_process() {
    let fixture =
        uuid::Uuid::parse_str(&std::env::var("CHAINHUB_LANGUAGE_FIXTURE").unwrap()).unwrap();
    let dir = std::env::temp_dir()
        .join("opencode")
        .join(format!("chainhub-language-{fixture}"));
    let step = std::env::var("CHAINHUB_LANGUAGE_STEP").unwrap();
    if step == "create" {
        fs::create_dir(&dir).unwrap();
    }
    assert!(dir.is_dir());
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = socket.local_addr().unwrap().to_string();
    println!("{step} trial={} {host}", cfg!(feature = "trial"));
    let origin = format!("http://{host}");
    let app = router(
        Arc::new(Session {
            host: host.clone(),
            origin: origin.clone(),
            bearer: AUTH.into(),
        }),
        api::Api::new(Status::new(|| {}), mpsc::channel(1).0, dir.clone()),
    );
    let exchange = |body: Option<String>| {
        let mut req = if body.is_some() {
            Request::post(api::LANGUAGE)
        } else {
            Request::get(api::LANGUAGE)
        };
        req = req
            .header(header::HOST, &host)
            .header(header::ORIGIN, &origin)
            .header(header::AUTHORIZATION, AUTH)
            .header(header::CONTENT_TYPE, "application/json");
        let service = TowerToHyperService::new(app.clone());
        async move {
            let res = service
                .call(req.body(Body::from(body.unwrap_or_default())).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), 200);
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 1024).await.unwrap())
                .unwrap()
        }
    };
    let state = exchange(None).await;
    let (expected, next) = match step.as_str() {
        "create" => (Value::Null, "ja"),
        "change" => (json!("ja"), "en"),
        "verify" => {
            assert_eq!(state["language"], "en");
            assert!(!dir.join("config.json").exists());
            return;
        }
        _ => panic!("unexpected fixture step"),
    };
    assert_eq!(state["language"], expected);
    let written = exchange(Some(
        json!({"language":next,"etag":state["etag"]}).to_string(),
    ))
    .await;
    assert_eq!(written["language"], next);
    assert_ne!(written["etag"], state["etag"]);
}
async fn browser(simulate: bool) {
    drive_browser(simulate, false, false).await
}
async fn drive_browser(simulate: bool, keyboard: bool, language: bool) {
    drive_fixture(simulate, keyboard, language, false).await
}
async fn drive_fixture(simulate: bool, keyboard: bool, language: bool, http: bool) {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let mut doc = json!(chainhub::config::RawConfig::default());
    doc["osc"]["receive"]["port"] = json!(
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    );
    if !(keyboard && language) {
        doc["midi"]["inputs"] = json!([{"id":uuid::Uuid::new_v4(),"name":"Pad","binding":{"kind":"manual"},"route":{"mode":"off"}}]);
        doc["midi"]["outputs"] = json!([{"id":uuid::Uuid::new_v4(),"name":"Synth","binding":{"kind":"interface","path":"old"}}]);
    }
    let original = doc.to_string();
    fs::write(dir.join("config.json"), &original).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let _lease =
        chainhub::config::http::management_port(listener.local_addr().unwrap().port()).unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let origin = format!("http://{host}");
    let token = uuid::Uuid::new_v4();
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    if simulate {
        status.midi.simulate_loopback()
    }
    let app = router(
        Arc::new(Session {
            host,
            origin: origin.clone(),
            bearer: format!("Bearer {token}"),
        }),
        api::Api::new(status.clone(), tx, dir.clone()),
    );
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let core = crate::core::run_in(dir.clone(), &status, &mut stop, &mut halt, rx);
    let client = async {
        while status.configuration().0 == 0 {
            tokio::task::yield_now().await
        }
        let driver = tokio::task::spawn_blocking(move || {
            let mut child = Command::new("node")
                .arg(std::env::var_os("CHAINHUB_V4_BROWSER").unwrap())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.take().unwrap(), "{origin}/#{token}").unwrap();
            child.wait().unwrap()
        });
        let serve = async {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let service = TowerToHyperService::new(app.clone());
                tokio::spawn(async move {
                    let _ = http1::Builder::new()
                        .keep_alive(false)
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        };
        tokio::select! {_=serve=>unreachable!(),r=driver=>{exit.send_replace(true);r.unwrap()}}
    };
    let (res, code) = tokio::join!(core, client);
    res.unwrap();
    assert!(code.success());
    if http {
        let content = fs::read(dir.join("config.json")).unwrap();
        assert!(!String::from_utf8_lossy(&content).contains("C3-test-value"));
        if let Ok(entries) = fs::read_dir(dir.join("logs")) {
            for f in entries.flatten() {
                let text = fs::read_to_string(f.path()).unwrap_or_default();
                assert!(!text.contains("C3-test-value") && !text.contains("secret_dpapi"));
            }
        }
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    if keyboard && language {
        let disk: Value =
            serde_json::from_slice(&fs::read(dir.join("config.json")).unwrap()).unwrap();
        assert_eq!(disk["keyboard_output"]["enabled"], true);
        assert_eq!(disk["chains"][0]["actions"][0]["kind"], "keyboard");
        if let Some(path) = std::env::var_os("CHAINHUB_OUTPUT_FIXTURE") {
            assert_eq!(disk["osc"]["receive"]["interface"], "local_only");
            std::fs::File::create_new(path)
                .unwrap()
                .write_all(&fs::read(dir.join("config.json")).unwrap())
                .unwrap();
        } else {
            assert_eq!(disk["triggers"], json!([]));
        }
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    if language {
        assert_eq!(status.configuration().0, 1);
        assert_eq!(
            fs::read_to_string(dir.join("config.json")).unwrap(),
            original
        );
        assert!(dir.join("ui-preferences.json").exists());
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    if keyboard {
        let disk: Value =
            serde_json::from_slice(&fs::read(dir.join("config.json")).unwrap()).unwrap();
        assert_eq!(status.configuration().0, 3);
        assert_eq!(disk["keyboard"]["enabled"], false);
        assert_eq!(disk["triggers"][0]["enabled"], true);
        assert_eq!(
            disk["triggers"][0]["match"],
            json!({"mode":"keyboard","key":"Q","modifiers":["alt"]})
        );
        assert!(!dir.join("loopback-management.json").exists());
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    if simulate {
        assert_eq!(status.configuration().0, 1);
        assert_eq!(
            fs::read_to_string(dir.join("config.json")).unwrap(),
            original
        );
        let journal: Value =
            serde_json::from_slice(&fs::read(dir.join("loopback-management.json")).unwrap())
                .unwrap();
        assert_eq!(journal["record"]["phase"], "Unmanaged");
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    assert_eq!(status.configuration().0, 2);
    let backup = dir.join(format!(
        "config.pre-4.1.{}.bak",
        startup::revision(original.as_bytes()).unwrap()
    ));
    assert_eq!(fs::read_to_string(backup).unwrap(), original);
    let disk: Value = serde_json::from_slice(&fs::read(dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(disk["midi"]["enabled"], false);
    assert_eq!(disk["midi"]["inputs"][0]["binding"]["kind"], "winrt");
    assert_eq!(disk["midi"]["outputs"][0]["binding"]["kind"], "reselect");
    fs::remove_dir_all(dir).unwrap();
}

fn routes(api: api::Api) -> Router {
    router(
        Arc::new(Session {
            host: HOST.into(),
            origin: ORIGIN.into(),
            bearer: AUTH.into(),
        }),
        api,
    )
}

async fn call(app: &Router, path: &str, body: Option<String>, expected: u16) -> Value {
    call_with(app, path, body, expected, false).await
}
async fn call_with(
    app: &Router,
    path: &str,
    body: Option<String>,
    expected: u16,
    keyboard: bool,
) -> Value {
    call_cap(app, path, body, expected, keyboard.then_some("keyboard_v1")).await
}
async fn call_cap(
    app: &Router,
    path: &str,
    body: Option<String>,
    expected: u16,
    cap: Option<&'static str>,
) -> Value {
    let req = if let Some(data) = body {
        Request::post(path)
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_LENGTH, data.len())
            .body(Body::from(data))
    } else {
        Request::get(path).body(Body::empty())
    };
    let mut req = req.unwrap();
    if let Some(cap) = cap {
        req.headers_mut()
            .insert("x-chainhub-keyboard", cap.parse().unwrap());
    }
    req.headers_mut()
        .insert(header::HOST, HOST.parse().unwrap());
    req.headers_mut()
        .insert(header::AUTHORIZATION, AUTH.parse().unwrap());
    let response = TowerToHyperService::new(app.clone())
        .call(req)
        .await
        .unwrap();
    let status = response.status();
    if let Some(cap) = cap {
        assert_eq!(response.headers()["x-chainhub-keyboard"], cap);
    }
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status,
        expected,
        "{path}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn input_peak_status_and_busy_recovery() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let (midi, input, output, _gates) = crate::midi::simulated_io();
    let mut status = Status::new(|| {});
    Arc::get_mut(&mut status).unwrap().midi = midi.clone();
    let mut raw = json!(chainhub::config::RawConfig::default());
    raw["osc"]["receive"]["port"] = json!(
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    );
    raw["midi"]["enabled"] = json!(true);
    raw["midi"]["inputs"] = json!([input]);
    raw["midi"]["outputs"] = json!([output]);
    fs::write(dir.join("config.json"), raw.to_string()).unwrap();
    let (tx, rx) = mpsc::channel(1);
    let app = routes(api::Api::new(status.clone(), tx, dir.clone()));
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let core = crate::core::run_in(dir.clone(), &status, &mut stop, &mut halt, rx);
    let check = async {
        let get = || call(&app, "/api/status", None, 200);
        let initial = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let v = get().await;
                if v["generation"] == 1
                    && v["midi"]["devices"][0]["connection"]
                        .as_u64()
                        .is_some_and(|n| n > 0)
                {
                    break v;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(initial["midi"]["devices"][0]["peak"], 0);
        let drain = midi.fill_test_input();
        let normal = get().await;
        let devices = &normal["midi"]["devices"];
        assert_eq!(devices[0]["peak"], 256);
        assert_eq!(devices[0]["input_used"], 256);
        assert_eq!(devices[0]["input_limit"], 256);
        assert!(devices[1]["input_used"].is_null());
        assert_eq!(devices[0]["thru"]["peak"], 256);
        assert_eq!(devices[0]["lost"], 1);
        assert_eq!(devices[1]["peak"], 0);
        let guard = midi.hold_test_editor();
        let busy = get().await;
        drop(guard);
        assert_eq!(busy["midi"]["busy"], true);
        assert!(busy["midi"].get("trigger_peak").is_none());
        let recovered = get().await;
        assert_eq!(normal["midi"], recovered["midi"]);
        drain();
        let drained = get().await;
        assert_eq!(drained["midi"]["devices"][0]["input_used"], 0);
        assert_eq!(drained["midi"]["devices"][0]["peak"], 256);
        println!(
            "MIDI_STATUS {}",
            json!({"initial":initial,"normal":normal,"busy":busy,"recovered":recovered})
        );
        println!("MIDI_VIEW {}", call(&app, "/api/config", None, 200).await);
        exit.send_replace(true);
    };
    let (res, ()) = tokio::join!(core, check);
    res.unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn sign_in_fixed_actions_and_one_use_ticket() {
    let (tx, _rx) = mpsc::channel(1);
    let app = routes(api::Api::new(Status::new(|| {}), tx, std::env::temp_dir()));
    let path = "/api/sign-in";
    let off = call(&app, path, None, 200).await;
    assert_eq!(off["state"], "off");
    let mut request = json!({"token":off["token"],"action":"register","path":"other.exe"});
    call(&app, path, Some(request.to_string()), 400).await;
    request.as_object_mut().unwrap().remove("path");
    let registered = call(&app, path, Some(request.to_string()), 200).await;
    assert_eq!(registered["state"], "registered");
    call(&app, path, Some(request.to_string()), 409).await;
    assert_eq!(call(&app, path, None, 200).await["state"], "registered");
}

#[tokio::test]
async fn api_rejects_unauthenticated_reads_and_writes() {
    let (tx, mut rx) = mpsc::channel(1);
    let app = routes(api::Api::new(Status::new(|| {}), tx, std::env::temp_dir()));
    for path in [
        "/api/config",
        "/api/ui/folders",
        "/api/status",
        "/api/sign-in",
        "/api/config/apply",
        "/api/config/validate",
        "/api/preview",
        "/api/config/reapply",
        "/api/obs/probe",
        "/api/obs/candidates",
        "/api/midi/devices",
        "/api/midi/connect",
        "/api/loopback",
        "/api/loopback/create",
        "/api/loopback/remove",
    ] {
        let req = if matches!(path, "/api/config" | "/api/status" | "/api/loopback") {
            Request::get(path)
        } else {
            Request::post(path).header(header::ORIGIN, ORIGIN)
        }
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
        let response = TowerToHyperService::new(app.clone())
            .call(req)
            .await
            .unwrap();
        assert_eq!(response.status(), 401, "{path}");
    }
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn loopback_operation_authentication_and_invalid_tickets() {
    let (tx, mut rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    status.midi.simulate_loopback();
    let app = routes(api::Api::new(status, tx, std::env::temp_dir()));
    let req = Request::post("/api/loopback/remove")
        .header(header::HOST, HOST)
        .header(header::AUTHORIZATION, AUTH)
        .header(header::ORIGIN, "https://example.org")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        TowerToHyperService::new(app.clone())
            .call(req)
            .await
            .unwrap()
            .status(),
        403
    );
    let stale = json!({"managementGeneration":uuid::Uuid::new_v4(),"revision":"r","generation":1,
        "requestId":uuid::Uuid::new_v4(),"dirty":false,"mode":"releaseAbsent","step":"confirm","confirmationToken":uuid::Uuid::new_v4()});
    call(&app, "/api/loopback/remove", Some(stale.to_string()), 409).await;
    call(
        &app,
        "/api/loopback/create",
        Some(r#"{"path":"x"}"#.into()),
        400,
    )
    .await;
    call(&app, "/api/loopback?refresh=2", None, 400).await;
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn editor_rejects_v5_without_dispatch() {
    let (tx, mut rx) = mpsc::channel(1);
    let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&folder).unwrap();
    let file = folder.join("config.json");
    let data = json!(chainhub::config::RawConfig::default()).to_string();
    fs::write(&file, &data).unwrap();
    let app = routes(api::Api::new(Status::new(|| {}), tx, folder));
    let base = json!({"generation":0,"revision":startup::revision(data.as_bytes()).unwrap()});
    for path in [
        "/api/config/validate",
        "/api/config/apply",
        "/api/config/reapply",
        "/api/midi/connect",
    ] {
        let body = match path {
            "/api/config/reapply" => json!({"format":"midi_v5","base":base}),
            "/api/midi/connect" => {
                json!({"format":"midi_v5","generation":0,"id":uuid::Uuid::new_v4()})
            }
            _ => json!({"format":"midi_v5","base":base,"secret":{"action":"keep"},"config":{}}),
        };
        call(&app, path, Some(body.to_string()), 400).await;
    }
    assert!(rx.try_recv().is_err());
    assert!(fs::read_to_string(file).unwrap() == data);
}

#[tokio::test]
async fn editor_round_trip_conflicts_and_recovery() {
    editor_round_trip(false).await
}

#[cfg(feature = "trial")]
#[tokio::test]
async fn c06_expired_editor_round_trip() {
    crate::trial::boundary(0);
    editor_round_trip(true).await
}

async fn editor_round_trip(expired: bool) {
    let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let file = folder.join("config.json");
    let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
    let old = probe.local_addr().unwrap();
    let mut initial = chainhub::config::RawConfig::default();
    initial.osc.receive.port = old.port().try_into().unwrap();
    let output = uuid::Uuid::new_v4();
    let mut initial = json!(initial);
    initial["midi"] = json!({"enabled":false,"default_output_id":null,
        "inputs":[{"id":uuid::Uuid::new_v4(),"binding":{"kind":"manual"},"name":"input","route":{"mode":"filtered","output_id":output}}],
        "outputs":[{"id":output,"binding":{"kind":"manual"},"name":"offline"}]});
    fs::create_dir(&folder).unwrap();
    fs::write(&file, serde_json::to_vec(&initial).unwrap()).unwrap();
    drop(probe);
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx.clone(), folder.clone()));
    let core = crate::core::run_in(folder.clone(), &status, &mut stop, &mut halt, rx);
    let client = async {
        while status.configuration().0 == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let view = call(&app, "/api/config", None, 200).await;
        assert_eq!(view["applied"], view["config"]);
        assert_eq!(view["generation"], 1);
        let base = json!({"generation":1,"revision":view["revision"]});
        let mut config = view["config"].clone();
        assert_eq!(view["format"], "midi_v6");
        let original = fs::read(&file).unwrap();
        let mut trial = json!({"target":"wait","convert":{"kind":"cast","from":"float32","to":"int32"},"sample":{"type":"float32","value":1.5}});
        assert_eq!(
            call(&app, "/api/preview", Some(trial.to_string()), 200).await["result"],
            json!({"type":"int32","value":2})
        );
        trial["sample"]["value"] = json!("bad");
        assert!(
            call(&app, "/api/preview", Some(trial.to_string()), 200).await["failure"].is_string()
        );
        trial["convert"]["to"] = json!("bool");
        assert!(
            call(&app, "/api/preview", Some(trial.to_string()), 422).await["path"]
                .as_str()
                .unwrap()
                .ends_with(".to")
        );
        assert_eq!(call(&app, "/api/config", None, 200).await, view);
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(config["midi"]["inputs"][0]["binding"]["kind"], "reselect");
        config["chains"] = json!([{"id":uuid::Uuid::new_v4(),"name":"send","retrigger":"ignore","actions":[{
            "kind":"midi","output":{"mode":"device","output_id":output},"message":"program_change",
            "channel":{"source":"fixed","value":{"type":"int32","value":1}},"program":{"source":"input_argument","index":3,"convert":{"kind":"cast","from":"float32","to":"int32"}}
        }]}]);
        for path in ["/api/config/validate", "/api/config/apply"] {
            let mut old = config.clone();
            old["midi"]["inputs"][0]
                .as_object_mut()
                .unwrap()
                .remove("route");
            for (format, status) in [("midi_v4", 400), ("midi_v6", 422)] {
                call(&app,path,Some(json!({"format":format,"secret":{"action":"keep"},"base":base,"config":old}).to_string()),status).await;
            }
            call(&app,path,Some(json!({"format":"obs_v1","secret":{"action":"keep"},"base":base,"config":config}).to_string()),400).await;
            call(&app,path,Some(json!({"format":"midi_v1","secret":{"action":"keep"},"base":base,"config":config}).to_string()),400).await;
            call(&app,path,Some(json!({"format":"midi_v2","secret":{"action":"keep"},"base":base,"config":config}).to_string()),400).await;
            call(&app,path,Some(json!({"format":"midi_v3","secret":{"action":"keep"},"base":base,"config":config}).to_string()),400).await;
        }
        call(&app, "/api/config/reapply", Some(base.to_string()), 400).await;
        call(
            &app,
            "/api/config/reapply",
            Some(json!({"format":"midi_v4","base":base}).to_string()),
            400,
        )
        .await;
        let mut missing = config.clone();
        missing.as_object_mut().unwrap().remove("midi");
        call(
            &app,
            "/api/config/apply",
            Some(
                json!({"format":"midi_v6","secret":{"action":"keep"},"base":base,"config":missing})
                    .to_string(),
            ),
            400,
        )
        .await;
        assert_eq!(
            call(&app, "/api/config/validate", Some(json!({"format":"midi_v6","secret":{"action":"keep"},"base":base,"config":config}).to_string()), 200).await["valid"],
            true
        );
        let duplicate = config
            .to_string()
            .replacen('{', "{\"schema_version\":1,", 1);
        let invalid = format!(
            r#"{{"format":"midi_v6","secret":{{"action":"keep"}},"base":{base},"config":{duplicate}}}"#
        );
        let error = call(&app, "/api/config/validate", Some(invalid.clone()), 422).await;
        assert_eq!(
            call(&app, "/api/config/apply", Some(invalid), 422).await,
            error
        );
        assert!(error["message"].as_str().unwrap().contains("duplicate"));
        config["log_mode"] = json!("debug");
        let payload =
            json!({"format":"midi_v6","secret":{"action":"keep"},"base":base,"config":config})
                .to_string();
        let original = fs::read(&file).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let failed = call(&app, "/api/config/apply", Some(payload.clone()), 500).await;
        assert_eq!(failed["saved"], false);
        assert_eq!(failed["error"], "save");
        assert_eq!(fs::read(&file).unwrap(), original);
        drop(lock);
        let result = call(&app, "/api/config/apply", Some(payload.clone()), 200).await;
        assert_eq!(result["saved"], true);
        assert_eq!(result["applied_generation"], 2);
        let updated = call(&app, "/api/config", None, 200).await;
        assert_eq!(result["config"], updated["config"]);
        config["midi"] = result["config"]["midi"].clone();
        assert_eq!(updated["applied"], config);
        assert_eq!(updated["config"], config);
        assert_ne!(updated["revision"], base["revision"]);
        let base = json!({"generation":2,"revision":updated["revision"]});
        // A whitespace-only external edit conflicts without advancing generation.
        let external = format!("{}\n", fs::read_to_string(&file).unwrap());
        fs::write(&file, &external).unwrap();
        let stale =
            json!({"format":"midi_v6","secret":{"action":"keep"},"base":base,"config":initial});
        assert_eq!(
            call(&app, "/api/config/apply", Some(stale.to_string()), 409).await["error"],
            "conflict"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), external);
        assert_eq!(
            call(
                &app,
                "/api/config/reapply",
                Some(json!({"format":"midi_v6","base":base}).to_string()),
                409
            )
            .await["error"],
            "conflict"
        );

        let blocked = UdpSocket::bind("127.0.0.1:0").unwrap();
        let new = blocked.local_addr().unwrap();
        config["midi"] = call(&app, "/api/config", None, 200).await["config"]["midi"].clone();
        config["osc"]["receive"]["port"] = json!(new.port());
        let view = call(&app, "/api/config", None, 200).await;
        let change = json!({"format":"midi_v6","secret":{"action":"keep"},"base":{"generation":2,"revision":view["revision"]},"config":config});
        let failed = call(&app, "/api/config/apply", Some(change.to_string()), 409).await;
        assert_eq!(
            failed["revision"],
            chainhub::startup::revision(&fs::read(&file).unwrap()).unwrap()
        );
        assert_eq!(failed["saved"], true);
        assert_eq!(failed["error"], "apply");
        assert!(failed["applied_generation"].is_null());
        let view = call(&app, "/api/config", None, 200).await;
        assert_eq!(view["generation"], 2);
        config["midi"] = failed["config"]["midi"].clone();
        assert_eq!(view["config"], config);
        assert_eq!(view["applied"]["osc"], updated["applied"]["osc"]);
        assert_eq!(
            call(&app, "/api/status", None, 200).await["receiving"],
            true
        );
        assert!(UdpSocket::bind(old).is_err());
        drop(blocked);
        let base = json!({"generation":2,"revision":view["revision"]});
        let retry = call(
            &app,
            "/api/config/reapply",
            Some(json!({"format":"midi_v6","base":base}).to_string()),
            200,
        )
        .await;
        assert_eq!(retry["saved"], false);
        assert_eq!(retry["applied_generation"], 3);
        assert!(UdpSocket::bind(new).is_err());
        assert!(UdpSocket::bind(old).is_ok());
        // Second editor: unchanged file but stale applied generation.
        let stale =
            json!({"format":"midi_v6","secret":{"action":"keep"},"base":base,"config":initial});
        assert_eq!(
            call(&app, "/api/config/apply", Some(stale.to_string()), 409).await["error"],
            "conflict"
        );
        let state = call(&app, "/api/status", None, 200).await;
        assert_eq!(state["generation"], 3);
        assert_eq!(state["edition"], crate::EDITION);
        assert_eq!(state["expired"], expired);
        #[cfg(feature = "trial")]
        {
            if expired {
                assert_eq!(state["remaining_ms"], 0)
            } else {
                assert!(state["remaining_ms"].as_u64().unwrap() > 0)
            }
        }
        #[cfg(not(feature = "trial"))]
        {
            assert_eq!(state["expired"], false);
            assert!(state["remaining_ms"].is_null());
        }
        println!(
            "C06 {} generation=3 remaining={} expired={}",
            crate::EDITION,
            state["remaining_ms"],
            state["expired"]
        );
        assert_eq!(
            call(&app, "/api/config", None, 200).await["applied"],
            config
        );
        let mut retired: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        retired["midi"] = initial["midi"].clone();
        retired["chains"][0]["actions"].as_array_mut().unwrap().push(json!({
            "kind":"obs","operation":"toggle_input_mute","input_name":{"source":"input_argument","index":1}
        }));
        let bytes = serde_json::to_vec_pretty(&retired).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(
            startup::load(&folder)
                .unwrap_err()
                .to_string()
                .contains("廃止")
        );
        tx.send(startup::Request::Reload).await.unwrap();
        while !json!(status.snapshot())["phase"]
            .as_str()
            .unwrap()
            .contains("reload failed")
        {
            tokio::task::yield_now().await;
        }
        let legacy = call(&app, "/api/config", None, 200).await;
        assert!(legacy["config"].is_null() && legacy["applied"].is_null());
        let blocked = call_with(&app, "/api/config", None, 200, true).await;
        assert!(blocked["config"].is_null());
        assert!(
            blocked["disk_error"]
                .as_str()
                .unwrap()
                .contains("input_name")
        );
        let base = json!({"generation":3,"revision":blocked["revision"]});
        for path in ["validate", "apply", "reapply"] {
            let mut body = json!({"format":"midi_v6","base":base});
            if path != "reapply" {
                body["config"] = config.clone();
                body["secret"] = json!({"action":"keep"});
            }
            let error = call(
                &app,
                &format!("/api/config/{path}"),
                Some(body.to_string()),
                422,
            )
            .await;
            assert!(error["message"].as_str().unwrap().contains("廃止"));
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert_eq!(
                call_with(&app, "/api/config", None, 200, true).await,
                blocked
            );
            assert!(UdpSocket::bind(new).is_err());
        }
        assert_eq!(blocked["generation"], 3);
        config["midi"] = blocked["applied"]["midi"].clone();
        config["keyboard"] = json!({"enabled":false});
        assert_eq!(blocked["applied"], config);
        exit.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(10), async {
        tokio::join!(core, client)
    })
    .await
    .unwrap();
    result.unwrap();
    fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn keyboard_output_contract() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.json");
    let mut raw = json!(chainhub::config::RawConfig::default());
    raw["osc"]["receive"]["port"] = json!(
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    );
    fs::write(&file, raw.to_string()).unwrap();
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx, dir.clone()));
    let core = crate::core::run_in(dir.clone(), &status, &mut stop, &mut halt, rx);
    let client = async {
        while status.configuration().0 == 0 {
            tokio::task::yield_now().await
        }
        let v2 = |path, body, code| call_cap(&app, path, body, code, Some("keyboard_v2"));
        let get = "/api/config";
        let apply = "/api/config/apply";
        let release = "/api/keyboard/release";
        let view = v2(get, None, 200).await;
        let base = |v: &Value| json!({"revision":v["revision"],"generation":v["generation"]});
        assert_eq!(view["config"]["keyboard_output"]["enabled"], false);
        let mut body = json!({"format":"midi_v6","base":base(&view),"config":view["config"],"secret":{"action":"keep"}});
        v2(apply, Some(body.to_string()), 200).await;
        let original = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&original).contains("keyboard_output"));
        let old = v2(get, None, 200).await;
        body["base"] = base(&old);
        let backup = dir.join(format!(
            "config.pre-keyboard.{}.bak",
            old["revision"].as_str().unwrap()
        ));
        assert!(!backup.exists());
        body["config"]["chains"] = json!([{"id":uuid::Uuid::new_v4(),"name":"output","retrigger":"ignore","actions":[{"kind":"keyboard","message":"key_down","usage":4,"modifiers":1}]}]);
        let mut missing = body.clone();
        missing["config"]
            .as_object_mut()
            .unwrap()
            .remove("keyboard_output");
        v2(apply, Some(missing.to_string()), 400).await;
        call_with(&app, apply, Some(missing.to_string()), 400, true).await;
        fs::write(&backup, b"collision").unwrap();
        v2(apply, Some(body.to_string()), 500).await;
        assert_eq!(fs::read(&file).unwrap(), original);
        fs::remove_file(&backup).unwrap();
        v2(apply, Some(body.to_string()), 200).await;
        assert_eq!(fs::read(&backup).unwrap(), original);
        call_with(&app, get, None, 400, true).await;
        call_with(
            &app,
            "/api/keyboard/capture",
            Some(r#"{"action":"begin","generation":3}"#.into()),
            400,
            true,
        )
        .await;
        let current = v2(get, None, 200).await;
        body["base"] = base(&current);
        body["config"]["keyboard_output"]["enabled"] = json!(true);
        v2(apply, Some(body.to_string()), 400).await;
        body["confirm_keyboard"] = json!(true);
        body["config"]["triggers"] = json!([{"id":uuid::Uuid::new_v4(),"name":"key","enabled":true,
          "chain_id":body["config"]["chains"][0]["id"],"match":{"mode":"keyboard","key":"F13","modifiers":[]}}]);
        status
            .keyboard
            .deny_prepare
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let failed = v2(apply, Some(body.to_string()), 409).await;
        assert_eq!(failed["saved"], true);
        let pending = v2(get, None, 200).await;
        assert_eq!(pending["generation"], current["generation"]);
        assert_eq!(pending["applied"]["keyboard_output"]["enabled"], false);
        assert_eq!(pending["config"]["keyboard_output"]["enabled"], true);
        assert_eq!(status.keyboard.snapshot()["output"]["enabled"], false);
        let retry = "/api/config/reapply";
        let mut again = json!({"format":"midi_v6","base":base(&pending)});
        v2(retry, Some(again.to_string()), 400).await;
        again["confirm_keyboard"] = json!(true);
        v2(retry, Some(again.to_string()), 200).await;
        assert_eq!(status.keyboard.snapshot()["output"]["enabled"], true);
        let enabled = v2(get, None, 200).await;
        body["base"] = base(&enabled);
        body.as_object_mut().unwrap().remove("confirm_keyboard");
        body["config"]["chains"][0]["name"] = json!("edited");
        v2(apply, Some(body.to_string()), 200).await;
        let updated = v2(get, None, 200).await;
        assert_eq!(updated["applied"]["keyboard_output"]["enabled"], true);
        assert_eq!(updated["config"]["chains"][0]["name"], "edited");
        v2(release, Some(r#"{"usage":4}"#.into()), 400).await;
        v2(release, Some("{}".into()), 202).await;
        let current = v2(get, None, 200).await;
        body["base"] = base(&current);
        body["config"] = view["config"].clone();
        v2(apply, Some(body.to_string()), 200).await;
        assert_eq!(status.keyboard.snapshot()["output"]["enabled"], false);
        assert_eq!(fs::read(&file).unwrap(), original);
        call_with(&app, get, None, 200, true).await;
        exit.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(core, client)
    })
    .await
    .unwrap();
    result.unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn keyboard_negotiation_and_failed_publication() {
    let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&folder).unwrap();
    let file = folder.join("config.json");
    let mut initial = json!(chainhub::config::RawConfig::default());
    initial["osc"]["receive"]["port"] = json!(
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    );
    fs::write(&file, initial.to_string()).unwrap();
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx.clone(), folder.clone()));
    let core = crate::core::run_in(folder.clone(), &status, &mut stop, &mut halt, rx);
    let client = async {
        while status.configuration().0 == 0 {
            tokio::task::yield_now().await;
        }
        let get = || call_with(&app, "/api/config", None, 200, true);
        let view = get().await;
        assert_eq!(view["config"]["keyboard"]["enabled"], false);
        let base = |v: &Value| json!({"revision":v["revision"],"generation":v["generation"]});
        let mut body = json!({"format":"midi_v6","base":base(&view),"config":view["config"],"secret":{"action":"keep"}});
        let root = uuid::Uuid::new_v4();
        let id = uuid::Uuid::new_v4();
        let apply = "/api/config/apply";
        let validate = "/api/config/validate";
        let retry = "/api/config/reapply";
        let capture = "/api/keyboard/capture";
        let begin = json!({"action":"begin","generation":1}).to_string();
        let lease = call_with(&app, capture, Some(begin.clone()), 200, true).await;
        call_with(&app, capture, Some(begin), 409, true).await;
        for path in [validate, apply] {
            call(&app, path, Some(body.to_string()), 400).await;
            let mut missing = body.clone();
            missing["config"]
                .as_object_mut()
                .unwrap()
                .remove("keyboard");
            call_with(&app, path, Some(missing.to_string()), 400, true).await;
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), initial.to_string());
        body["config"]["keyboard"]["enabled"] = json!(false);
        body["config"]["chains"] =
            json!([{"id":root,"name":"root","retrigger":"ignore","actions":[]}]);
        body["config"]["triggers"] = json!([{"id":id,"name":"key","enabled":true,"chain_id":root,
            "match":{"mode":"keyboard","key":"K","modifiers":["shift","ctrl"]}}]);
        call_with(&app, validate, Some(body.to_string()), 200, true).await;
        status
            .keyboard
            .deny_prepare
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let failed = call_with(&app, apply, Some(body.to_string()), 409, true).await;
        assert_eq!(failed["saved"], true);
        let pending = get().await;
        assert_eq!(pending["generation"], 1);
        assert_eq!(pending["applied"], view["applied"]);
        assert_eq!(pending["config"], failed["config"]);
        assert_eq!(
            pending["config"]["triggers"][0]["match"]["modifiers"],
            json!(["ctrl", "shift"])
        );
        let saved = fs::read(&file).unwrap();
        call(&app, "/api/config", None, 400).await;
        call_with(&app, apply, Some(body.to_string()), 409, true).await;
        let again = json!({"format":"midi_v6","base":base(&pending)}).to_string();
        call(&app, retry, Some(again.clone()), 400).await;
        call_with(&app, retry, Some(again), 200, true).await;
        let current = get().await;
        assert_eq!(current["generation"], 2);
        assert_eq!(current["applied"], current["config"]);
        assert_eq!(current["config"]["triggers"][0]["id"], json!(id));
        assert_eq!(status.keyboard.snapshot()["count"], 1);
        call_with(
            &app,
            capture,
            Some(json!({"action":"end","token":lease["token"]}).to_string()),
            409,
            true,
        )
        .await;
        let (reply, result) = tokio::sync::oneshot::channel();
        tx.send(startup::Request::Save {
            base_generation: 2,
            json: initial.to_string(),
            reply,
        })
        .await
        .unwrap();
        assert!(result.await.unwrap().is_err());
        assert_eq!(fs::read(&file).unwrap(), saved);
        fs::write(&file, initial.to_string()).unwrap();
        call(&app, "/api/config", None, 400).await;
        let current = get().await;
        body["base"] = base(&current);
        body["config"] = view["config"].clone();
        body["config"].as_object_mut().unwrap().remove("keyboard");
        for path in [validate, apply] {
            call(&app, path, Some(body.to_string()), 400).await;
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), initial.to_string());
        exit.send_replace(true);
    };
    let (result, ()) = timeout(Duration::from_secs(10), async {
        tokio::join!(core, client)
    })
    .await
    .unwrap();
    result.unwrap();
    fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn credential_edits_are_private_transactional_and_bound_to_disk() {
    const PASSWORD: &str = "test-only-obs-secret-313";
    const CONFIG: &str = "/api/config";
    const APPLY: &str = "/api/config/apply";
    let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&folder).unwrap();
    let file = folder.join("config.json");
    let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut legacy = json!(chainhub::config::RawConfig::default());
    legacy.as_object_mut().unwrap().remove("obs");
    legacy["osc"]["receive"]["port"] = json!(probe.local_addr().unwrap().port());
    fs::write(&file, legacy.to_string()).unwrap();
    drop(probe);
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx, folder.clone()));
    let core = crate::core::run_in(folder.clone(), &status, &mut stop, &mut halt, rx);
    let update = |view: &Value, secret: Value| {
        json!({
            "format":"midi_v6","base":{"generation":view["generation"],"revision":view["revision"]},
            "config":view["config"],"secret":secret
        })
    };
    let keep = json!({"action":"keep"});
    let replace = json!({"action":"replace","password":PASSWORD});
    let disk = || serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap();
    let client = async {
        while status.configuration().0 == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let view = call(&app, CONFIG, None, 200).await;
        assert_eq!(
            view["config"]["obs"],
            json!({"enabled":false,"ip":"127.0.0.1","port":4455})
        );
        assert_eq!(view["credential"], "unset");
        let payload = update(&view, replace.clone());
        call(&app, "/api/config/validate", Some(payload.to_string()), 400).await;
        call(
            &app,
            "/api/config/validate",
            Some(update(&view, json!({"action":"replace","provided":true})).to_string()),
            200,
        )
        .await;
        let saved = call(&app, APPLY, Some(payload.to_string()), 200).await;
        assert_eq!(
            saved["revision"],
            chainhub::startup::revision(&fs::read(&file).unwrap()).unwrap()
        );
        let stored = disk();
        let blob = stored["obs"]["password_dpapi"].as_str().unwrap();
        assert!(!stored.to_string().contains(PASSWORD));
        let view = call(&app, CONFIG, None, 200).await;
        assert_eq!(view["credential"], "set");
        assert_eq!(view["applied_credential"], "set");
        assert_eq!(view["pending"], false);
        for reply in [&saved, &view] {
            let text = reply.to_string();
            assert!(
                !text.contains(PASSWORD)
                    && !text.contains(blob)
                    && !text.contains("password_dpapi")
            );
        }
        let mut old = update(&view, keep.clone());
        old.as_object_mut().unwrap().remove("format");
        old.as_object_mut().unwrap().remove("secret");
        call(&app, APPLY, Some(old.to_string()), 400).await;
        call(&app, APPLY, Some(payload.to_string()), 409).await;
        let mut injected = update(&view, keep.clone());
        injected["config"]["obs"]["password_dpapi"] = json!(blob);
        let err = call(&app, APPLY, Some(injected.to_string()), 422).await;
        assert!(!err.to_string().contains(blob));
        for (key, value) in [("ip", json!("127.0.0.2")), ("port", json!(4456))] {
            let mut changed = update(&view, keep.clone());
            changed["config"]["obs"][key] = value;
            call(&app, APPLY, Some(changed.to_string()), 422).await;
            changed["config"]["obs"]["enabled"] = json!(true);
            let mut probe =
                json!({"base":changed["base"],"secret":keep,"obs":changed["config"]["obs"]});
            call(&app, "/api/obs/probe", Some(probe.to_string()), 422).await;
            probe["base"]["revision"] = json!("stale");
            call(&app, "/api/obs/probe", Some(probe.to_string()), 409).await;
        }
        call(
            &app,
            "/api/obs/candidates",
            Some(json!({"category":"scenes"}).to_string()),
            502,
        )
        .await;
        for invalid in [
            json!({"category":"scenes","container":"X"}),
            json!({"category":"group_items"}),
            json!({"category":"scene_items","container":""}),
            json!({"category":"StartRecord"}),
        ] {
            call(&app, "/api/obs/candidates", Some(invalid.to_string()), 400).await;
        }
        let empty = update(&view, json!({"action":"replace","password":""}));
        call(&app, APPLY, Some(empty.to_string()), 422).await;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        call(
            &app,
            APPLY,
            Some(update(&view, replace.clone()).to_string()),
            500,
        )
        .await;
        drop(lock);
        assert!(disk() == stored);
        assert!(
            !fs::read_dir(&folder)
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "tmp"))
        );
        call(
            &app,
            APPLY,
            Some(update(&view, keep.clone()).to_string()),
            200,
        )
        .await;
        assert!(disk() == stored);

        // A disk-only credential change is invisible in both public DTOs.
        let mut changed = stored.clone();
        changed["obs"]["password_dpapi"] = json!("invalid-blob");
        fs::write(&file, changed.to_string()).unwrap();
        let view = call(&app, CONFIG, None, 200).await;
        assert_eq!(view["config"], view["applied"]);
        assert_eq!(view["pending"], true);
        assert_eq!(view["credential"], "unavailable");
        assert!(!view.to_string().contains("invalid-blob"));
        let mut enable = update(&view, keep.clone());
        enable["config"]["obs"]["enabled"] = json!(true);
        call(&app, APPLY, Some(enable.to_string()), 200).await;
        let status_view = loop {
            let s = call(&app, "/api/status", None, 200).await;
            if s["obs"]["state"] == "suspended" {
                break s;
            }
            tokio::task::yield_now().await;
        };
        assert_eq!(status_view["receiving"], true);
        assert_eq!(status_view["obs"]["credential_unavailable"], true);
        assert_eq!(disk()["obs"]["password_dpapi"], "invalid-blob");
        let view = call(&app, CONFIG, None, 200).await;
        let mut recover = update(&view, replace.clone());
        recover["config"]["obs"]["enabled"] = json!(false);
        call(&app, APPLY, Some(recover.to_string()), 200).await;
        let view = call(&app, CONFIG, None, 200).await;
        assert_eq!(view["credential"], "set");
        let mut delete = update(&view, json!({"action":"delete"}));
        delete["config"]["obs"]["port"] = json!(4567);
        call(&app, APPLY, Some(delete.to_string()), 200).await;
        assert!(disk()["obs"].get("password_dpapi").is_none());
        let mut unknown = disk();
        unknown["future"] = json!(true);
        fs::write(&file, unknown.to_string()).unwrap();
        let invalid = call(&app, CONFIG, None, 200).await;
        assert!(invalid["config"].is_null());
        let mut overwrite = update(&invalid, keep.clone());
        overwrite["config"] = view["config"].clone();
        call(&app, APPLY, Some(overwrite.to_string()), 422).await;
        assert_eq!(disk(), unknown);
        exit.send_replace(true);
        blob.to_string()
    };
    let (result, blob) = timeout(Duration::from_secs(10), async {
        tokio::join!(core, client)
    })
    .await
    .unwrap();
    result.unwrap();
    let log = fs::read_to_string(folder.join("logs/chainhub.log")).unwrap();
    assert!(!log.contains(PASSWORD) && !log.contains(&blob) && !log.contains("invalid-blob"));
    fs::remove_dir_all(folder).unwrap();
}
