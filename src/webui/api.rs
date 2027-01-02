use super::Status;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chainhub::{
    config::{ConfigError, RawConfig, key_output::Capability},
    startup::{self, ApplyError, Request},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Semaphore, mpsc, oneshot};

const VALIDATE: &str = "/api/config/validate";
const INPUTS: &str = "/api/inputs/session";
const APPLY: &str = "/api/config/apply";
const REAPPLY: &str = "/api/config/reapply";
const CAPTURE: &str = "/api/keyboard/capture";
const SIGN_IN: &str = "/api/sign-in";
mod obs;
mod sign_in;
const PROBE: &str = "/api/obs/probe";
const HTTP_PROBE: &str = "/api/http/probe";
const LIST: &str = "/api/obs/candidates";
const DEVICES: &str = "/api/midi/devices";
const CONNECT: &str = "/api/midi/connect";
const CAPABILITY: &str = "x-chainhub-keyboard";
const KEYBOARD: &str = "keyboard_v1";
const OUTPUT: &str = "keyboard_v2";
const RELEASE: &str = "/api/keyboard/release";

async fn capability(mut req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let supported = req.headers().contains_key(CAPABILITY);
    let output = super::matches_one(
        req.headers(),
        header::HeaderName::from_static(CAPABILITY),
        OUTPUT,
    );
    if supported
        && !output
        && !super::matches_one(
            req.headers(),
            header::HeaderName::from_static(CAPABILITY),
            KEYBOARD,
        )
    {
        return failure(
            StatusCode::BAD_REQUEST,
            "request",
            "設定画面を再読み込みしてください",
        );
    }
    let http = header::HeaderName::from_static("x-chainhub-http");
    let modern = super::matches_one(req.headers(), http.clone(), "http_v1");
    if req.headers().contains_key(&http) && (!modern || !output) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let pair_header = header::HeaderName::from_static("x-chainhub-pair");
    let pair = super::matches_one(req.headers(), pair_header.clone(), "pair_v1");
    if req.headers().contains_key(&pair_header) && (!pair || !modern) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let layout_header = header::HeaderName::from_static("x-chainhub-layout");
    let layout = super::matches_one(req.headers(), layout_header.clone(), "layout_v1");
    if req.headers().contains_key(&layout_header) && (!layout || !modern) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let cap = if modern {
        Capability::Http {
            pair,
            layout,
            keyboard_confirmed: false,
        }
    } else if output {
        Capability::Output
    } else if supported {
        Capability::Input
    } else {
        Capability::Legacy
    };
    req.extensions_mut().insert(KeyboardV1(cap));
    let mut response = next.run(req).await;
    if layout {
        response
            .headers_mut()
            .insert(layout_header, header::HeaderValue::from_static("layout_v1"));
    }
    if pair {
        response
            .headers_mut()
            .insert(pair_header, header::HeaderValue::from_static("pair_v1"));
    }
    if modern {
        response
            .headers_mut()
            .insert(http, header::HeaderValue::from_static("http_v1"));
    }
    if supported {
        response.headers_mut().insert(
            CAPABILITY,
            header::HeaderValue::from_static(if output { OUTPUT } else { KEYBOARD }),
        );
    }
    response
}
#[derive(Clone, Copy)]
struct KeyboardV1(Capability);
const PREVIEW: &str = "/api/preview";
const CREATE: &str = "/api/loopback/create";
const REMOVE: &str = "/api/loopback/remove";
mod chain_file;
mod folders;
mod language;
mod update;
pub(super) const CHECK_UPDATE: &str = "/api/update/check";
pub(super) const FOLDERS: &str = "/api/ui/folders";
pub(super) const CHAIN_FILE: &str = "/api/chain-file/inspect";
pub(super) const LANGUAGE: &str = "/api/ui/language";

pub(super) fn takes_body(path: &str) -> bool {
    matches!(
        path,
        VALIDATE
            | INPUTS
            | APPLY
            | REAPPLY
            | CAPTURE
            | RELEASE
            | SIGN_IN
            | PROBE
            | HTTP_PROBE
            | LIST
            | DEVICES
            | CONNECT
            | PREVIEW
            | CREATE
            | REMOVE
    )
}

#[derive(Clone)]
pub(super) struct Api {
    status: Arc<Status>,
    commands: mpsc::Sender<Request>,
    folder: PathBuf,
    readers: Arc<Semaphore>,
    file_checks: Arc<Semaphore>,
    updates: Arc<Semaphore>,
    release: Arc<update::Checker>,
    preferences: Arc<Semaphore>,
    sign_in: Arc<sign_in::Registration>,
}

impl Api {
    pub(super) fn stop_updates(&self) {
        self.release.stop()
    }
    pub(super) fn new(
        status: Arc<Status>,
        commands: mpsc::Sender<Request>,
        folder: PathBuf,
    ) -> Self {
        Self {
            status,
            commands,
            folder,
            readers: Arc::new(Semaphore::new(2)),
            file_checks: Arc::new(Semaphore::new(2)),
            updates: Arc::new(Semaphore::new(1)),
            release: Arc::default(),
            preferences: Arc::new(Semaphore::new(1)),
            sign_in: Arc::default(),
        }
    }

    pub(super) fn routes(self) -> Router {
        Router::new()
            .route("/api/status", get(status))
            .route("/api/update/status", get(update::status))
            .route(
                CHECK_UPDATE,
                post(update::check).layer(DefaultBodyLimit::max(512)),
            )
            .route(
                "/api/inputs/status",
                get(async |State(api): State<Api>| {
                    respond(StatusCode::OK, api.status.inputs.snapshot())
                }),
            )
            .route(INPUTS, post(inputs).layer(DefaultBodyLimit::max(4096)))
            .route(
                HTTP_PROBE,
                post(http_probe).layer(DefaultBodyLimit::max(512)),
            )
            .route("/api/config", get(configuration))
            .route(VALIDATE, post(validate))
            .route(
                PREVIEW,
                post(preview).layer(DefaultBodyLimit::max(16 * 1024)),
            )
            .route(APPLY, post(apply))
            .route(REAPPLY, post(reapply))
            .route(CAPTURE, post(capture).layer(DefaultBodyLimit::max(512)))
            .route(RELEASE, post(release).layer(DefaultBodyLimit::max(64)))
            .route_layer(axum::middleware::from_fn(capability))
            .route(
                SIGN_IN,
                get(sign_in::read)
                    .post(sign_in::change)
                    .layer(DefaultBodyLimit::max(512)),
            )
            .route(PROBE, post(obs::probe))
            .route(LIST, post(obs::candidates))
            .route(DEVICES, post(devices))
            .route(CONNECT, post(connect))
            .route("/api/loopback", get(management))
            .route(CREATE, post(management).layer(DefaultBodyLimit::max(4096)))
            .route(REMOVE, post(management).layer(DefaultBodyLimit::max(4096)))
            .route(FOLDERS, get(folders::read).post(folders::write))
            .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
            .route(
                CHAIN_FILE,
                post(chain_file::inspect).layer(axum::middleware::from_fn(capability)),
            )
            .route(
                LANGUAGE,
                get(language::read)
                    .post(language::write)
                    .layer(DefaultBodyLimit::max(256)),
            )
            .with_state(self)
    }

    // Keep file reads, indexing and serialization outside the core. Hold the
    // permit in the worker even if the HTTP client disconnects.
    async fn inspect(self, work: impl FnOnce(Self) -> Response + Send + 'static) -> Response {
        let Ok(permit) = self.readers.clone().try_acquire_owned() else {
            return failure(StatusCode::SERVICE_UNAVAILABLE, "busy", "Retry later");
        };
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work(self)
        })
        .await
        .unwrap_or_else(|_| {
            failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "worker",
                "Inspection failed",
            )
        })
    }

    async fn update(
        self,
        base: Base,
        json: Option<startup::Edit>,
        capability: Capability,
    ) -> Response {
        // Keep the revision-bound public response paired with its request
        // until consumed, including a published but unapplied save.
        let Ok(_permit) = self.updates.try_acquire() else {
            return failure(StatusCode::CONFLICT, "busy", "Configuration busy");
        };
        let Ok(_exclusive) = self.status.inputs.exclusive.try_acquire() else {
            return input_busy();
        };
        let saving = json.is_some();
        let (reply, result) = oneshot::channel();
        let request = Request::Apply {
            capability,
            base_generation: base.generation,
            revision: base.revision,
            json,
            reply,
        };
        if let Err(e) = self.commands.try_send(request) {
            return failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                e.to_string(),
            );
        }
        match result.await {
            Ok(Ok((generation, revision))) => respond(
                StatusCode::OK,
                json!({
                    "config":self.status.midi.saved(&revision),"saved":saving,"applied_generation":generation,"error":null,"revision":revision
                }),
            ),
            Ok(Err(ApplyError::Request)) => {
                failure(StatusCode::BAD_REQUEST, "request", "Invalid request")
            }
            Ok(Err(ApplyError::Selection)) => failure(
                StatusCode::CONFLICT,
                "selection",
                "選択が失効しました。再検索してください。",
            ),
            Ok(Err(ApplyError::Busy)) => {
                failure(StatusCode::CONFLICT, "busy", "Configuration busy")
            }
            Ok(Err(ApplyError::Conflict)) => failure(
                StatusCode::CONFLICT,
                "conflict",
                "Generation or disk content changed",
            ),
            Ok(Err(ApplyError::Invalid(e))) => invalid(e),
            Ok(Err(ApplyError::Prepare(e))) => failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                if saving { "save" } else { "read" },
                e.to_string(),
            ),
            Ok(Err(ApplyError::Switch(e, revision))) => respond(
                StatusCode::CONFLICT,
                json!({
                    "config":self.status.midi.saved(&revision),"saved":saving,"applied_generation":null,"error":"apply","message":e,"revision":revision
                }),
            ),
            // The worker may already have published the file. Never claim it didn't.
            Err(_) => respond(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "saved":null,"applied_generation":null,"error":"outcome_unknown"
                }),
            ),
        }
    }
}

fn respond(code: StatusCode, data: impl Serialize) -> Response {
    match serde_json::to_vec(&data) {
        Ok(bytes) => (code, [(header::CONTENT_TYPE, "application/json")], bytes).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn failure(code: StatusCode, error: &str, message: impl ToString) -> Response {
    respond(
        code,
        json!({"saved":false,"applied_generation":null,"error":error,"message":message.to_string()}),
    )
}

fn invalid(e: ConfigError) -> Response {
    respond(StatusCode::UNPROCESSABLE_ENTITY, e.public_error())
}

async fn http_probe(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Probe {
        origin: String,
    }
    let Ok(p) = serde_json::from_slice::<Probe>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !cap.0.http() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let result = api.status.http.probe(p.origin).await;
    respond(
        StatusCode::OK,
        json!({"connected":result.is_ok(),"reason":result.err().map(|e|format!("{e:?}"))}),
    )
}
fn input_busy() -> Response {
    failure(StatusCode::CONFLICT, "busy", "Input session busy")
}
async fn inputs(State(api): State<Api>, body: Bytes) -> Response {
    let Ok(request) = serde_json::from_slice(&body) else {
        return failure(
            StatusCode::BAD_REQUEST,
            "request",
            "Invalid session request",
        );
    };
    let (code, data) = api.status.inputs.dispatch(request, Some(&api.status)).await;
    respond(StatusCode::from_u16(code).unwrap(), data)
}
async fn status(State(api): State<Api>) -> Response {
    let mut result = json!(api.status.snapshot());
    result["inputs"] = api.status.inputs.snapshot();
    result["version"] = json!(env!("CARGO_PKG_VERSION"));
    result["revision"] = json!(crate::REVISION);
    result["head"] = json!(env!("CHAINHUB_HEAD"));
    result["edition"] = json!(crate::EDITION);
    #[cfg(feature = "trial")]
    let (remaining, fault) = {
        let state = crate::trial::sample();
        (Some(state.remaining_ms), state.clock_fault)
    };
    #[cfg(not(feature = "trial"))]
    let (remaining, fault) = (None::<u32>, false);
    result["remaining_ms"] = json!(remaining);
    result["expired"] = json!(remaining == Some(0));
    result["clock_fault"] = json!(fault);
    result["midi"] = api.status.midi.snapshot();
    result["http"] = api.status.http.diagnostic();
    result["keyboard"] = api.status.keyboard.snapshot();
    respond(StatusCode::OK, result)
}

async fn release(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    if !cap.0.output()
        || !serde_json::from_slice::<serde_json::Value>(&body).is_ok_and(|v| v == json!({}))
    {
        return failure(StatusCode::BAD_REQUEST, "request", "Expected empty object");
    }
    api.status.keyboard.release();
    respond(
        StatusCode::ACCEPTED,
        json!({"accepted":true,"keyboard":api.status.keyboard.snapshot()}),
    )
}
async fn capture(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    #[derive(Deserialize)]
    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
    enum Capture {
        Begin { generation: u64 },
        End { token: uuid::Uuid },
    }
    if cap.0 == Capability::Legacy
        || (!cap.0.output()
            && api
                .status
                .midi
                .inspect_for("config", &[], std::time::Instant::now(), cap.0)
                .0
                != 200)
    {
        return failure(StatusCode::BAD_REQUEST, "request", "keyboard_v1 required");
    }
    let keyboard = &api.status.keyboard;
    match serde_json::from_slice(&body) {
        Ok(Capture::Begin { generation }) => {
            let Ok(_exclusive) = api.status.inputs.exclusive.try_acquire() else {
                return input_busy();
            };
            if !api.status.config_busy()
                && let Some(token) = keyboard.begin(generation)
            {
                return respond(StatusCode::OK, json!({"token":token}));
            }
        }
        Ok(Capture::End { token }) => {
            if keyboard.end(token) {
                return respond(StatusCode::OK, json!({"ended":true}));
            }
        }
        Err(_) => {
            return failure(
                StatusCode::BAD_REQUEST,
                "request",
                "Invalid capture request",
            );
        }
    }
    failure(
        StatusCode::CONFLICT,
        "capture",
        "別の操作中、期限切れ、または設定が変更されました。",
    )
}

async fn inspect_v6(api: Api, path: &'static str, body: Bytes, cap: Capability) -> Response {
    let start = std::time::Instant::now();
    let permit = if path == "midi/connect" {
        let Ok(p) = api.status.inputs.exclusive.clone().try_acquire_owned() else {
            return input_busy();
        };
        Some(p)
    } else {
        None
    };
    api.inspect(move |api| {
        let _permit = permit;
        if path != "config"
            && serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .is_none_or(|v| v["format"] != cap.format())
        {
            return failure(StatusCode::BAD_REQUEST, "request", "Editor format mismatch");
        }
        let (code, mut value) = api.status.midi.inspect_for(path, &body, start, cap);
        if path == "config" && code == 200 && api.status.editor_snapshot().2.credential_unavailable
        {
            value["applied_credential"] = json!("unavailable");
            if value["config"]["obs"] == value["applied"]["obs"] && value["pending"] == false {
                value["credential"] = json!("unavailable");
            }
        }
        respond(StatusCode::from_u16(code).unwrap(), value)
    })
    .await
}
async fn management(State(api): State<Api>, uri: axum::http::Uri, body: Bytes) -> Response {
    let _permit = if matches!(uri.path(), CREATE | REMOVE) {
        let Ok(p) = api.status.inputs.exclusive.try_acquire() else {
            return input_busy();
        };
        Some(p)
    } else {
        None
    };
    let (code, data) = api.status.midi.loopback(uri.path(), uri.query(), &body);
    respond(StatusCode::from_u16(code).unwrap(), data)
}
async fn devices(State(api): State<Api>, body: Bytes) -> Response {
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        inspect_v6(api, "midi/devices", body, Capability::Legacy),
    )
    .await
    .unwrap_or_else(|_| {
        failure(
            StatusCode::GATEWAY_TIMEOUT,
            "timeout",
            "ポート検索が時間切れになりました。",
        )
    })
}
async fn connect(State(api): State<Api>, body: Bytes) -> Response {
    inspect_v6(api, "midi/connect", body, Capability::Legacy).await
}
async fn configuration(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
) -> Response {
    inspect_v6(api, "config", Bytes::new(), cap.0).await
}
async fn validate(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    inspect_v6(api, "config/validate", body, cap.0).await
}
// Explicit allowlist: disk objects (including protected credentials) are
// never serialized into either public configuration.
#[derive(Serialize)]
struct PublicConfig<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    keyboard: Option<chainhub::config::keyboard::Settings>,
    #[serde(skip_serializing_if = "chainhub::config::key_output::Permission::off")]
    keyboard_output: chainhub::config::key_output::Permission,
    midi: &'a chainhub::config::midi::Settings,
    schema_version: u32,
    osc: &'a chainhub::config::OscConfig,
    obs: PublicObs,
    log_mode: chainhub::config::LogMode,
    triggers: &'a [chainhub::config::Trigger],
    #[serde(skip_serializing_if = "Option::is_none")]
    list_layout: Option<&'a chainhub::config::layout::Layout>,
    chains: &'a [chainhub::config::Chain],
}
#[derive(Serialize)]
struct PublicObs {
    enabled: bool,
    ip: std::net::Ipv4Addr,
    port: std::num::NonZeroU16,
}
fn public_config(raw: &RawConfig) -> PublicConfig<'_> {
    PublicConfig {
        keyboard: raw.keyboard,
        keyboard_output: raw.keyboard_output,
        midi: &raw.midi,
        schema_version: raw.schema_version,
        osc: &raw.osc,
        obs: PublicObs {
            enabled: raw.obs.enabled,
            ip: raw.obs.ip,
            port: raw.obs.port,
        },
        log_mode: raw.log_mode,
        triggers: &raw.triggers,
        list_layout: raw.list_layout.as_ref(),
        chains: &raw.chains,
    }
}
pub(crate) fn editor_fields(raw: &RawConfig) -> serde_json::Value {
    let mut doc = json!(public_config(raw));
    if !raw.http.empty() {
        doc["http"] = raw.http.public();
    }
    doc
}

async fn preview(body: String) -> Response {
    match chainhub::config::preview(&body) {
        Ok(result) => respond(StatusCode::OK, result),
        Err(e) => invalid(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    generation: u64,
    revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change<'a, S> {
    #[serde(default)]
    confirm_keyboard: bool,
    format: String,
    secret: S,
    base: Base,
    // Never round-trip a candidate through Value: the shared parser must
    // see duplicate keys and the original numeric tokens.
    #[serde(borrow)]
    config: &'a RawValue,
}

async fn apply(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    match serde_json::from_slice::<Change<startup::SecretEdit>>(&body) {
        Ok(change) if change.format == cap.0.format() => {
            let edit = startup::Edit {
                config: change.config.get().to_owned(),
                secret: change.secret,
            };
            let base = change.base;
            let confirmed = change.confirm_keyboard;
            drop(body);
            api.update(
                base,
                Some(edit),
                if cap.0.http() {
                    Capability::Http {
                        keyboard_confirmed: confirmed,
                        pair: cap.0.pair(),
                        layout: cap.0.layout(),
                    }
                } else if cap.0.output() && confirmed {
                    Capability::Confirmed
                } else {
                    cap.0
                },
            )
            .await
        }
        _ => failure(
            StatusCode::BAD_REQUEST,
            "request",
            "Expected midi_v6 update with explicit secret action; reload WebUI",
        ),
    }
}

async fn reapply(
    State(api): State<Api>,
    axum::Extension(cap): axum::Extension<KeyboardV1>,
    body: Bytes,
) -> Response {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reapply {
        #[serde(default)]
        confirm_keyboard: bool,
        format: String,
        base: Base,
    }
    match serde_json::from_slice::<Reapply>(&body) {
        Ok(r) if r.format == cap.0.format() => {
            api.update(
                r.base,
                None,
                if cap.0.http() {
                    Capability::Http {
                        keyboard_confirmed: r.confirm_keyboard,
                        pair: cap.0.pair(),
                        layout: cap.0.layout(),
                    }
                } else if cap.0.output() && r.confirm_keyboard {
                    Capability::Confirmed
                } else {
                    cap.0
                },
            )
            .await
        }
        _ => failure(
            StatusCode::BAD_REQUEST,
            "request",
            "Expected midi_v6; reload WebUI",
        ),
    }
}
