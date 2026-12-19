use super::*;
use chainhub::obs::{Client, Failure, List, Outcome};
use std::time::Duration;
use tokio::time::timeout;

fn describe(e: Failure) -> String {
    match e {
        Failure::Close(code) => format!("Close {code}：{}", e.description()),
        Failure::Status(code) => format!("RequestStatus {code}：{}", e.description()),
        _ => e.description().into(),
    }
}
fn error(e: Failure) -> Response {
    let message = describe(e);
    let (status, error) = if e == Failure::Full {
        (StatusCode::CONFLICT, "busy")
    } else {
        (StatusCode::BAD_GATEWAY, "obs")
    };
    respond(
        status,
        json!({"saved":false,"applied_generation":null,"error":error,"message":message,"detail":e.detail()}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    base: Base,
    obs: Endpoint,
    secret: startup::SecretEdit,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    enabled: bool,
    ip: std::net::Ipv4Addr,
    port: std::num::NonZeroU16,
}

pub(super) async fn probe(State(api): State<Api>, body: Bytes) -> Response {
    static SLOT: Semaphore = Semaphore::const_new(1);
    let Ok(slot) = SLOT.try_acquire() else {
        return error(Failure::Full);
    };
    timeout(Duration::from_secs(8), run_probe(api, body, slot))
        .await
        .unwrap_or_else(|_| error(Failure::Timeout))
}

async fn run_probe(api: Api, body: Bytes, slot: tokio::sync::SemaphorePermit<'static>) -> Response {
    let Ok(input) = serde_json::from_slice::<Probe>(&body) else {
        return error(Failure::InvalidEndpoint);
    };
    drop(body);
    let keep = matches!(input.secret, startup::SecretEdit::Keep {});
    // Native protection and disk inspection retain the slot on HTTP cancellation.
    let work = tokio::task::spawn_blocking(move || {
        let endpoint = chainhub::config::ObsConfig {
            enabled: input.obs.enabled,
            ip: input.obs.ip,
            port: input.obs.port,
            password_dpapi: None,
        };
        let result = startup::probe_with(endpoint, input.secret, || {
            crate::midi::Midi::disk(&api.folder, &input.base.revision)
        });
        (slot, result)
    })
    .await;
    let Ok((_slot, result)) = work else {
        return error(Failure::Lost);
    };
    if keep
        && (api.status.editor_snapshot().0 != input.base.generation
            || matches!(result, Err(ApplyError::Conflict)))
    {
        return failure(
            StatusCode::CONFLICT,
            "conflict",
            "設定が変更されました。再取得してください。",
        );
    }
    let connection = match result {
        Ok(c) => c,
        Err(ApplyError::Invalid(_)) => {
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "target",
                "接続設定を確認してください。接続先変更時はパスワードを再入力するか削除してください。",
            );
        }
        Err(_) => {
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "credential",
                "設定の読込またはパスワードの保護に失敗しました。",
            );
        }
    };
    match Client::probe(connection).await {
        Err(e) => error(e),
        Ok(v) => {
            // Never forward free-form peer strings to the diagnostic view.
            let version = |s: Option<String>| {
                s.filter(|s| {
                    s.starts_with(|c: char| c.is_ascii_digit())
                        && s.len() <= 64
                        && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                })
            };
            let missing = v
                .available_requests
                .filter(|names| !names.is_empty())
                .map(|names| {
                    REQUESTS
                        .iter()
                        .filter(|kind| !names.iter().any(|n| n == **kind))
                        .collect::<Vec<_>>()
                });
            let mut data = json!({
                "obs":version(v.obs_version),"websocket":version(v.obs_web_socket_version),
                "rpc":v.rpc_version,"missing":missing,"info_error":v.info_error.map(describe)
            });
            if let Some(error) = v.info_error {
                data["info_detail"] = error.detail();
            }
            respond(StatusCode::OK, data)
        }
    }
}

const REQUESTS: [&str; 27] = [
    "GetVersion",
    "GetSceneList",
    "GetGroupList",
    "GetInputList",
    "GetSceneItemList",
    "GetGroupSceneItemList",
    "SetCurrentProgramScene",
    "GetSceneItemEnabled",
    "SetSceneItemEnabled",
    "SetInputMute",
    "ToggleInputMute",
    "GetInputVolume",
    "SetInputVolume",
    "TriggerMediaInputAction",
    "StartStream",
    "StopStream",
    "StartRecord",
    "StopRecord",
    "PauseRecord",
    "ResumeRecord",
    "StartVirtualCam",
    "StopVirtualCam",
    "ToggleVirtualCam",
    "StartReplayBuffer",
    "StopReplayBuffer",
    "ToggleReplayBuffer",
    "SaveReplayBuffer",
];

pub(super) async fn candidates(State(api): State<Api>, body: Bytes) -> Response {
    let Ok(list) = serde_json::from_slice::<List>(&body) else {
        return failure(
            StatusCode::BAD_REQUEST,
            "request",
            "分類・所属を確認してください。",
        );
    };
    if list
        .container()
        .is_some_and(|n| n.is_empty() || n.contains('\0'))
    {
        return failure(
            StatusCode::BAD_REQUEST,
            "request",
            "所属名を入力してください。",
        );
    }
    let (key, generation, ticket) = match api.status.candidates(list.clone()) {
        Ok(job) => job,
        Err(e) => return error(e),
    };
    let done = ticket.wait().await;
    if key != done.key || generation != done.generation {
        return error(Failure::Cancelled);
    }
    match done.outcome {
        Outcome::Success => {}
        Outcome::Rejected(code) => return error(Failure::Status(code)),
        Outcome::Unsent(e) | Outcome::Unknown(e) | Outcome::ReadFailed(e) => return error(e),
    }
    if !api.status.still_ready(key.settings, generation) {
        return error(Failure::Cancelled);
    }
    let Some(batch) = done.candidates else {
        return error(Failure::Malformed);
    };
    respond(
        StatusCode::OK,
        json!({"query":list,"settings":key.settings,"generation":generation,
        "items":batch.items,"incomplete":batch.truncated,"unavailable":batch.unavailable,
        "ttl":batch.stale_at.saturating_duration_since(tokio::time::Instant::now()).as_millis()}),
    )
}
