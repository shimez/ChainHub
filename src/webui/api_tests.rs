use super::*;
use axum::body::{Body, to_bytes};
use hyper::service::Service;
use serde_json::{Value, json};
use std::{fs, net::UdpSocket, os::windows::fs::OpenOptionsExt};
use tokio::sync::watch;

const HOST: &str = "127.0.0.1:51020";
const ORIGIN: &str = "http://127.0.0.1:51020";
const AUTH: &str = "Bearer api-test";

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
    req.headers_mut()
        .insert(header::HOST, HOST.parse().unwrap());
    req.headers_mut()
        .insert(header::AUTHORIZATION, AUTH.parse().unwrap());
    let response = TowerToHyperService::new(app.clone())
        .call(req)
        .await
        .unwrap();
    let status = response.status();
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
async fn api_rejects_unauthenticated_reads_and_writes() {
    let (tx, mut rx) = mpsc::channel(1);
    let app = routes(api::Api::new(Status::new(|| {}), tx, std::env::temp_dir()));
    for path in [
        "/api/config",
        "/api/status",
        "/api/config/apply",
        "/api/config/validate",
        "/api/config/reapply",
    ] {
        let req = if matches!(path, "/api/config" | "/api/status") {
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
async fn editor_round_trip_conflicts_and_recovery() {
    let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let file = folder.join("config.json");
    let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
    let old = probe.local_addr().unwrap();
    let mut initial = chainhub::config::RawConfig::default();
    initial.osc.receive.port = old.port().try_into().unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(&file, serde_json::to_vec(&initial).unwrap()).unwrap();
    drop(probe);
    let (exit, mut stop) = watch::channel(false);
    let (_halt, mut halt) = mpsc::channel(1);
    let (tx, rx) = mpsc::channel(1);
    let status = Status::new(|| {});
    let app = routes(api::Api::new(status.clone(), tx, folder.clone()));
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
        assert_eq!(
            call(&app, "/api/config/validate", Some(config.to_string()), 200).await["valid"],
            true
        );
        let duplicate = config
            .to_string()
            .replacen('{', "{\"schema_version\":1,", 1);
        let error = call(&app, "/api/config/validate", Some(duplicate.clone()), 422).await;
        let invalid = format!(r#"{{"base":{base},"config":{duplicate}}}"#);
        assert_eq!(
            call(&app, "/api/config/apply", Some(invalid), 422).await,
            error
        );
        assert!(error["message"].as_str().unwrap().contains("duplicate"));
        config["log_mode"] = json!("debug");
        let payload = json!({"base":base,"config":config}).to_string();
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
        assert_eq!(updated["applied"], config);
        assert_eq!(updated["config"], config);
        assert_ne!(updated["revision"], base["revision"]);
        let base = json!({"generation":2,"revision":updated["revision"]});
        // A whitespace-only external edit conflicts without advancing generation.
        let external = format!("{config}\n");
        fs::write(&file, &external).unwrap();
        let stale = json!({"base":base,"config":initial});
        assert_eq!(
            call(&app, "/api/config/apply", Some(stale.to_string()), 409).await["error"],
            "conflict"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), external);
        assert_eq!(
            call(&app, "/api/config/reapply", Some(base.to_string()), 409).await["error"],
            "conflict"
        );

        let blocked = UdpSocket::bind("127.0.0.1:0").unwrap();
        let new = blocked.local_addr().unwrap();
        config["osc"]["receive"]["port"] = json!(new.port());
        let view = call(&app, "/api/config", None, 200).await;
        let change = json!({"base":{"generation":2,"revision":view["revision"]},"config":config});
        let failed = call(&app, "/api/config/apply", Some(change.to_string()), 409).await;
        assert_eq!(failed["saved"], true);
        assert_eq!(failed["error"], "apply");
        assert!(failed["applied_generation"].is_null());
        let view = call(&app, "/api/config", None, 200).await;
        assert_eq!(view["generation"], 2);
        assert_eq!(view["config"], config);
        assert_eq!(view["applied"], updated["applied"]);
        assert_eq!(
            call(&app, "/api/status", None, 200).await["receiving"],
            true
        );
        assert!(UdpSocket::bind(old).is_err());
        drop(blocked);
        let base = json!({"generation":2,"revision":view["revision"]});
        let retry = call(&app, "/api/config/reapply", Some(base.to_string()), 200).await;
        assert_eq!(retry["saved"], false);
        assert_eq!(retry["applied_generation"], 3);
        assert!(UdpSocket::bind(new).is_err());
        assert!(UdpSocket::bind(old).is_ok());
        // Second editor: unchanged file but stale applied generation.
        let stale = json!({"base":base,"config":initial});
        assert_eq!(
            call(&app, "/api/config/apply", Some(stale.to_string()), 409).await["error"],
            "conflict"
        );
        assert_eq!(call(&app, "/api/status", None, 200).await["generation"], 3);
        assert_eq!(
            call(&app, "/api/config", None, 200).await["applied"],
            config
        );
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
