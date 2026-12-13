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
    config::{ConfigError, ValidatedConfig},
    startup::{self, ApplyError, Request},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use std::{fs, path::PathBuf, sync::Arc};
use tokio::sync::{Semaphore, mpsc, oneshot};

const VALIDATE: &str = "/api/config/validate";
const APPLY: &str = "/api/config/apply";
const REAPPLY: &str = "/api/config/reapply";

pub(super) fn takes_body(path: &str) -> bool {
    matches!(path, VALIDATE | APPLY | REAPPLY)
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
            .route(APPLY, post(apply))
            .route(REAPPLY, post(reapply))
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

    async fn update(self, base: Base, json: Option<String>) -> Response {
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
            Ok(Ok(generation)) => respond(
                StatusCode::OK,
                json!({
                    "saved":saving,"applied_generation":generation,"error":null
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
            Ok(Err(ApplyError::Switch(e))) => respond(
                StatusCode::CONFLICT,
                json!({
                    "saved":saving,"applied_generation":null,"error":"apply","message":e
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
    respond(StatusCode::OK, api.status.snapshot())
}

async fn configuration(State(api): State<Api>) -> Response {
    api.inspect(|api| {
        let (generation, applied) = api.status.configuration();
        let mut revision = None;
        let disk = fs::read(api.folder.join("config.json")).and_then(|bytes| {
            revision = Some(startup::revision(&bytes)?);
            let text = std::str::from_utf8(&bytes).map_err(std::io::Error::other)?;
            ValidatedConfig::from_json(text).map_err(std::io::Error::other)
        });
        // A failed reload can leave an invalid file or a valid but unapplied
        // configuration. Neither should be replaced by the running one.
        #[derive(Serialize)]
        struct View<'a> {
            generation: u64,
            revision: Option<String>,
            config: Option<&'a chainhub::config::RawConfig>,
            disk_error: Option<String>,
            applied: Option<&'a chainhub::config::RawConfig>,
        }
        respond(
            StatusCode::OK,
            View {
                generation,
                revision,
                config: disk.as_ref().ok().map(ValidatedConfig::config),
                disk_error: disk.as_ref().err().map(ToString::to_string),
                applied: applied.as_deref().map(ValidatedConfig::config),
            },
        )
    })
    .await
}

async fn validate(State(api): State<Api>, body: Bytes) -> Response {
    api.inspect(move |_| {
        let Ok(text) = std::str::from_utf8(&body) else {
            return failure(StatusCode::BAD_REQUEST, "encoding", "Expected UTF-8");
        };
        match ValidatedConfig::from_json(text) {
            Ok(_) => respond(StatusCode::OK, json!({"valid":true})),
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
struct Change<'a> {
    base: Base,
    // Never round-trip a candidate through Value: the shared parser must
    // see duplicate keys and the original numeric tokens.
    #[serde(borrow)]
    config: &'a RawValue,
}

async fn apply(State(api): State<Api>, body: Bytes) -> Response {
    match serde_json::from_slice::<Change>(&body) {
        Ok(change) => {
            api.update(change.base, Some(change.config.get().to_owned()))
                .await
        }
        Err(e) => failure(StatusCode::BAD_REQUEST, "request", e),
    }
}

async fn reapply(State(api): State<Api>, body: Bytes) -> Response {
    match serde_json::from_slice::<Base>(&body) {
        Ok(base) => api.update(base, None).await,
        Err(e) => failure(StatusCode::BAD_REQUEST, "request", e),
    }
}
