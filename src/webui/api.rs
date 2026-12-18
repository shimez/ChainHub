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
    config::{ConfigError, RawConfig, ValidatedConfig},
    startup::{self, ApplyError, Request},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use std::{fs, path::PathBuf, sync::Arc};
use tokio::sync::{Semaphore, mpsc, oneshot};

const VALIDATE: &str = "/api/config/validate";
const APPLY: &str = "/api/config/apply";
const REAPPLY: &str = "/api/config/reapply";
mod obs;
const PROBE: &str = "/api/obs/probe";
const LIST: &str = "/api/obs/candidates";
const DEVICES: &str = "/api/midi/devices";
const CONNECT: &str = "/api/midi/connect";
const FORMAT: &str = "midi_v5";
const PREVIEW: &str = "/api/preview";

pub(super) fn takes_body(path: &str) -> bool {
    matches!(
        path,
        VALIDATE | APPLY | REAPPLY | PROBE | LIST | DEVICES | CONNECT | PREVIEW
    )
}

#[derive(Clone)]
pub(super) struct Api {
    status: Arc<Status>,
    commands: mpsc::Sender<Request>,
    folder: PathBuf,
    readers: Arc<Semaphore>,
}

impl Api {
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
        }
    }

    pub(super) fn routes(self) -> Router {
        Router::new()
            .route("/api/status", get(status))
            .route("/api/config", get(configuration))
            .route(VALIDATE, post(validate))
            .route(
                PREVIEW,
                post(preview).layer(DefaultBodyLimit::max(16 * 1024)),
            )
            .route(APPLY, post(apply))
            .route(REAPPLY, post(reapply))
            .route(PROBE, post(obs::probe))
            .route(LIST, post(obs::candidates))
            .route(DEVICES, post(devices))
            .route(CONNECT, post(connect))
            .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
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

    async fn update(self, base: Base, json: Option<startup::Edit>) -> Response {
        let saving = json.is_some();
        let (reply, result) = oneshot::channel();
        let request = Request::Apply {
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
                    "saved":saving,"applied_generation":generation,"error":null,"revision":revision
                }),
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
                    "saved":saving,"applied_generation":null,"error":"apply","message":e,"revision":revision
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
    respond(
        StatusCode::UNPROCESSABLE_ENTITY,
        json!({
            "saved":false,"applied_generation":null,"error":"validation",
            "path":e.path,"message":e.reason,"related_triggers":e.related_triggers
        }),
    )
}

async fn status(State(api): State<Api>) -> Response {
    let mut result = json!(api.status.snapshot());
    result["midi"] = api.status.midi.snapshot();
    respond(StatusCode::OK, result)
}

async fn devices(State(api): State<Api>) -> Response {
    match api.status.midi.devices().await {
        Ok(list) => respond(StatusCode::OK, list),
        Err(e) => failure(StatusCode::SERVICE_UNAVAILABLE, "devices", e),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    generation: u64,
    id: uuid::Uuid,
    token: Option<uuid::Uuid>,
}
async fn connect(State(api): State<Api>, body: Bytes) -> Response {
    let Ok(c) = serde_json::from_slice::<Connect>(&body) else {
        return failure(StatusCode::BAD_REQUEST, "request", "Invalid MIDI selection");
    };
    match api.status.midi.connect(c.generation, c.id, c.token) {
        Ok(()) => respond(StatusCode::OK, json!({"accepted":true})),
        Err(e) => failure(StatusCode::CONFLICT, "selection", e),
    }
}

// Explicit allowlist: disk objects (including protected credentials) are
// never serialized into either public configuration.
#[derive(Serialize)]
struct PublicConfig<'a> {
    midi: &'a chainhub::config::midi::Settings,
    schema_version: u32,
    osc: &'a chainhub::config::OscConfig,
    obs: PublicObs,
    log_mode: chainhub::config::LogMode,
    triggers: &'a [chainhub::config::Trigger],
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
        chains: &raw.chains,
    }
}
#[cfg(test)]
pub(crate) fn editor_fields(raw: &RawConfig) -> serde_json::Value {
    json!(public_config(raw))
}

fn credential(raw: &RawConfig, unavailable: bool) -> &'static str {
    match &raw.obs.password_dpapi {
        None => "unset",
        Some(p) if unavailable || p.malformed() => "unavailable",
        Some(_) => "set",
    }
}

async fn configuration(State(api): State<Api>) -> Response {
    api.inspect(|api| {
        let (generation, applied, obs) = api.status.editor_snapshot();
        let mut revision = None;
        let disk = fs::read(api.folder.join("config.json")).and_then(|bytes| {
            revision = Some(startup::revision(&bytes)?);
            let text = std::str::from_utf8(&bytes).map_err(std::io::Error::other)?;
            ValidatedConfig::from_json(text).map_err(std::io::Error::other)
        });
        // A failed reload can leave an invalid file or a valid but unapplied
        // configuration. Neither should be replaced by the running one.
        let saved = disk.as_ref().ok().map(ValidatedConfig::config);
        let active = applied.as_deref().map(ValidatedConfig::config);
        let unavailable = obs.credential_unavailable;
        #[derive(Serialize)]
        struct View<'a> {
            format: &'static str,
            generation: u64,
            revision: Option<String>,
            config: Option<PublicConfig<'a>>,
            applied: Option<PublicConfig<'a>>,
            disk_error: Option<String>,
            pending: bool,
            credential: Option<&'static str>,
            applied_credential: Option<&'static str>,
        }
        respond(
            StatusCode::OK,
            View {
                format: FORMAT,
                generation,
                revision,
                config: saved.map(public_config),
                applied: active.map(public_config),
                disk_error: disk.as_ref().err().map(ToString::to_string),
                pending: saved != active,
                credential: saved
                    .map(|c| credential(c, unavailable && active.is_some_and(|a| a.obs == c.obs))),
                applied_credential: active.map(|c| credential(c, unavailable)),
            },
        )
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Intent {
    Keep {},
    Delete {},
    Replace { provided: bool },
}

async fn preview(body: String) -> Response {
    match chainhub::config::preview(&body) {
        Ok(result) => respond(StatusCode::OK, result),
        Err(e) => invalid(e),
    }
}

async fn validate(State(api): State<Api>, body: Bytes) -> Response {
    api.inspect(move |api| {
        let Ok(change) = serde_json::from_slice::<Change<Intent>>(&body) else {
            return failure(
                StatusCode::BAD_REQUEST,
                "request",
                "Expected update intent without password",
            );
        };
        if change.format != FORMAT {
            return failure(
                StatusCode::BAD_REQUEST,
                "request",
                "Expected midi_v5; reload WebUI",
            );
        }
        if matches!(change.secret, Intent::Replace { provided: false }) {
            return failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation",
                "Password required",
            );
        }
        let raw = match RawConfig::from_editor(change.config.get()).and_then(RawConfig::validate) {
            Ok(valid) => valid,
            Err(e) => return invalid(e),
        };
        let Ok(bytes) = fs::read(api.folder.join("config.json")) else {
            return failure(StatusCode::CONFLICT, "conflict", "Disk unavailable");
        };
        if api.status.editor_snapshot().0 != change.base.generation
            || startup::revision(&bytes).ok().as_ref() != Some(&change.base.revision)
        {
            return failure(
                StatusCode::CONFLICT,
                "conflict",
                "Generation or disk content changed",
            );
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return failure(StatusCode::BAD_REQUEST, "encoding", "Expected UTF-8");
        };
        if let Err(e) = api.status.midi.check_routes(&raw.config().midi) {
            return invalid(e);
        }
        match ValidatedConfig::from_json(text).and_then(|old| {
            startup::check_target(
                old.config(),
                raw.config(),
                matches!(change.secret, Intent::Keep {}),
            )
        }) {
            Ok(()) => respond(StatusCode::OK, json!({"valid":true})),
            Err(e) => invalid(e),
        }
    })
    .await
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
    format: String,
    secret: S,
    base: Base,
    // Never round-trip a candidate through Value: the shared parser must
    // see duplicate keys and the original numeric tokens.
    #[serde(borrow)]
    config: &'a RawValue,
}

async fn apply(State(api): State<Api>, body: Bytes) -> Response {
    match serde_json::from_slice::<Change<startup::SecretEdit>>(&body) {
        Ok(change) if change.format == FORMAT => {
            let edit = startup::Edit {
                config: change.config.get().to_owned(),
                secret: change.secret,
            };
            let base = change.base;
            drop(body);
            api.update(base, Some(edit)).await
        }
        _ => failure(
            StatusCode::BAD_REQUEST,
            "request",
            "Expected midi_v5 update with explicit secret action; reload WebUI",
        ),
    }
}

async fn reapply(State(api): State<Api>, body: Bytes) -> Response {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reapply {
        format: String,
        base: Base,
    }
    match serde_json::from_slice::<Reapply>(&body) {
        Ok(r) if r.format == FORMAT => api.update(r.base, None).await,
        _ => failure(
            StatusCode::BAD_REQUEST,
            "request",
            "Expected midi_v5; reload WebUI",
        ),
    }
}
