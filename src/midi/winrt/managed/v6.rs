//! The serialized editor owns disk transactions;
//! watcher callbacks and port deadlines use Shared, never the editor lock.
use super::{Direction, Direction::*, Phase, Registration, Shared, State, identity::*};
#[cfg(test)]
use axum::{
    Router,
    body::Bytes,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chainhub::{
    config::{ConfigError, RawConfig, key_output::Capability},
    startup::{self, SecretEdit},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;
mod discovery;
mod http;
mod loopback;
mod model;
mod ports;
mod runtime;
mod store;
#[cfg(test)]
mod tests;
use model::*;
use ports::*;
pub(crate) use runtime::*;
use store::*;
const FORMAT: &str = "midi_v6";
type Check<T> = Result<T, Error>;
#[derive(Debug)]
enum Error {
    Discovery(discovery::Issue),
    Request,
    Conflict,
    Selection,
    Invalid,
    Config(ConfigError),
    Save,
    Busy,
}
impl From<io::Error> for Error {
    fn from(_: io::Error) -> Self {
        Self::Save
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Request
    }
}
impl Error {
    fn reply(self) -> (u16, Value) {
        let (code, error, message) = match self {
            Self::Discovery(issue) => issue.description(),
            Self::Request => (
                400,
                "request",
                "設定形式が異なります。画面を再読み込みしてください。",
            ),
            Self::Conflict => (409, "conflict", "設定が変わりました。再取得してください。"),
            Self::Selection => (
                409,
                "selection",
                "選択が失効しました。ポートを再検索して指定し直してください。",
            ),
            Self::Invalid => (
                422,
                "validation",
                "MIDI の登録・方向・重複を確認してください。",
            ),
            Self::Config(e) => {
                return (422, e.public_error());
            }
            Self::Save => (
                500,
                "save",
                "設定の読込・退避・保存に失敗しました。アクセス権と退避ファイルを確認してください。",
            ),
            Self::Busy => (409, "busy", "別の処理が進行中です。"),
        };
        (code, json!({"saved":false,"error":error,"message":message}))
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
    format: String,
    base: Base,
    secret: S,
    #[serde(borrow)]
    config: &'a RawValue,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Intent {
    Keep {},
    Delete {},
    Replace { provided: bool },
}
#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reapply {
    format: String,
    base: Base,
}
struct Editor {
    folder: PathBuf,
    manager: Arc<Shared>,
    active: Model,
    generation: u64,
    salt: Uuid,
    search: Search,
    #[cfg(test)]
    names: HashMap<(Direction, String), String>,
    inject: Inject,
    pending: Option<String>,
}
fn credential(model: &Model) -> &'static str {
    match &model.raw.obs.password_dpapi {
        None => "unset",
        Some(p) if p.malformed() => "unavailable",
        _ => "set",
    }
}
fn version(format: &str) -> Check<()> {
    if format != FORMAT {
        return Err(Error::Request);
    }
    Ok(())
}
impl Editor {
    #[cfg(test)]
    fn start(
        folder: PathBuf,
        manager: Arc<Shared>,
        names: HashMap<(Direction, String), String>,
    ) -> Check<Self> {
        let active = Disk::load(&folder)?.model;
        let regs = active.registrations(&HashMap::new())?;
        if !manager.edit(|s, _| {
            s.apply(if active.raw.midi.enabled {
                regs
            } else {
                vec![]
            })
        }) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            folder,
            manager,
            active,
            generation: 1,
            salt: Uuid::new_v4(),
            search: Search::default(),
            names,
            inject: Inject::None,
            pending: None,
        })
    }
    fn base(&self, format: &str, base: &Base) -> Check<Disk> {
        version(format)?;
        let disk = Disk::load(&self.folder)?;
        if self.generation != base.generation || disk.revision != base.revision {
            return Err(Error::Conflict);
        }
        Ok(disk)
    }
    fn view(&self) -> Check<Value> {
        self.view_for(Capability::Legacy)
    }
    fn view_for(&self, cap: Capability) -> Check<Value> {
        let disk = Disk::load(&self.folder)?;
        if !cap.layout()
            && (disk.model.raw.list_layout.is_some() || self.active.raw.list_layout.is_some())
        {
            return Err(Error::Request);
        }
        if !cap.pair() && (disk.model.raw.requires_pair() || self.active.raw.requires_pair()) {
            return Err(Error::Request);
        }
        if !cap.http() && (disk.model.raw.requires_http_v1() || self.active.raw.requires_http_v1())
        {
            return Err(Error::Request);
        }
        let public = Some((disk.revision.as_str(), self.salt));
        Ok(
            json!({"format":cap.format(),"generation":self.generation,"revision":disk.revision,
            "config":disk.model.document(public),"applied":self.active.document(public),
            "pending":disk.model!=self.active||self.pending.as_ref()==Some(&disk.revision),"migration":disk.model.legacy,
            "credential":credential(&disk.model),"applied_credential":credential(&self.active)}),
        )
    }
    // Called under the editor lock, against the same base as validate/save.
    fn check_capability(
        &self,
        disk: &Disk,
        config: Option<&RawValue>,
        cap: Capability,
    ) -> Check<()> {
        if !cap.layout()
            && (disk.model.raw.list_layout.is_some() || self.active.raw.list_layout.is_some())
        {
            return Err(Error::Request);
        }
        if !cap.pair() && (disk.model.raw.requires_pair() || self.active.raw.requires_pair()) {
            return Err(Error::Request);
        }
        if !cap.http() && (self.active.raw.requires_http_v1() || disk.model.raw.requires_http_v1())
        {
            return Err(Error::Request);
        }
        if !cap.output()
            && (self.active.raw.requires_keyboard_v2() || disk.model.raw.requires_keyboard_v2())
        {
            return Err(Error::Request);
        }
        if cap == Capability::Legacy
            && (self.active.raw.keyboard.is_some() || disk.model.raw.keyboard.is_some())
        {
            return Err(Error::Request);
        }
        if let Some(config) = config {
            let fields: HashMap<String, &RawValue> = serde_json::from_str(config.get())?;
            if !cap.layout() && fields.contains_key("list_layout") {
                return Err(Error::Request);
            }
            if !cap.pair() {
                fn contains(v: &Value) -> bool {
                    v.as_array().is_some_and(|xs| {
                        xs.iter()
                            .any(|x| x["message"] == "note_on_off" || contains(&x["actions"]))
                    })
                }
                if let Some(chains) = fields.get("chains")
                    && contains(&serde_json::from_str(chains.get())?)
                {
                    return Err(Error::Request);
                }
            }
            if fields.contains_key("keyboard") != (cap != Capability::Legacy)
                || fields.contains_key("keyboard_output") != cap.output()
            {
                return Err(Error::Request);
            }
            if !cap.output() {
                fn contains(v: &Value) -> bool {
                    v.as_array().is_some_and(|xs| {
                        xs.iter()
                            .any(|x| x["kind"] == "keyboard" || contains(&x["actions"]))
                    })
                }
                if let Some(chains) = fields.get("chains")
                    && contains(&serde_json::from_str(chains.get())?)
                {
                    return Err(Error::Request);
                }
            }
        }
        Ok(())
    }
    fn validate_change(&self, c: Change<Intent>, disk: &Disk) -> Check<(u16, Value)> {
        let (config, mut edits) = http::unpack(c.config, c.format == "http_v1", true)?;
        let (model, _) = self.candidate(disk, config, edits.as_mut())?;
        if matches!(c.secret, Intent::Replace { provided: false }) {
            return Err(Error::Invalid);
        }
        startup::check_target(
            &disk.model.raw,
            &model.raw,
            matches!(c.secret, Intent::Keep {}),
        )
        .map_err(Error::Config)?;
        let mut result = json!({"valid":true});
        if let Some(edit) = edits {
            result["confirm"] = json!(edit.needed);
            result["enable"] = json!(model.raw.http.enabled && !disk.model.raw.http.enabled);
            result["compatibility"] =
                json!(model.raw.requires_http_v1() && !disk.model.raw.requires_http_v1());
        }
        Ok((200, result))
    }
    fn candidate(
        &self,
        old: &Disk,
        config: &RawValue,
        edits: Option<&mut http::Edits>,
    ) -> Check<(Model, Selections)> {
        let mut picks = Selections::new();
        let model = Model::parse_edit(
            config.get(),
            true,
            edits.map(|ed| (ed, &old.model.raw)),
            |id, dir, text| self.resolve(old, id, dir, text, &mut picks),
        )?;
        model.registrations(&self.manual(&model, &picks))?;
        self.recheck(&picks)?;
        self.manager.edit(|s, _| self.verify(s, &picks))?;
        Ok((model, picks))
    }
    #[cfg(test)]
    fn request(&mut self, path: &str, bytes: &[u8]) -> Check<(u16, Value)> {
        self.request_at(path, bytes, Instant::now())
    }
    fn request_at(&mut self, path: &str, bytes: &[u8], start: Instant) -> Check<(u16, Value)> {
        if path == "midi/devices" {
            let deadline = start + Duration::from_secs(3);
            let result = self.devices(serde_json::from_slice(bytes)?, deadline);
            if Instant::now() >= deadline {
                self.search = Search::default();
                return Err(Error::Discovery(discovery::Issue::Timeout));
            }
            return result.map(|v| (200, v));
        }
        let mut scope = discovery::Scope::new(self.manager.clone());
        let result = self.dispatch(path, bytes);
        scope.finish();
        result
    }
    fn dispatch(&mut self, path: &str, bytes: &[u8]) -> Check<(u16, Value)> {
        match path {
            "config" => return Ok((200, self.view()?)),
            #[cfg(test)]
            "status" => return Ok((200, self.status())),
            "midi/connect" => {
                return self
                    .connect(serde_json::from_slice(bytes)?)
                    .map(|v| (200, v));
            }
            "config/validate" => {
                let c: Change<Intent> = serde_json::from_slice(bytes)?;
                let disk = self.base(&c.format, &c.base)?;
                return self.validate_change(c, &disk);
            }
            _ => (),
        }
        #[cfg(test)]
        return self.isolated_update(path, bytes);
        #[cfg(not(test))]
        Err(Error::Request)
    }
    fn save(
        &self,
        disk: &Disk,
        config: &RawValue,
        secret: SecretEdit,
        edits: Option<&mut http::Edits>,
    ) -> Check<(Model, Selections, String)> {
        let (mut model, picks) = self.candidate(disk, config, edits)?;
        secret
            .resolve(&disk.model.raw, &mut model.raw)
            .map_err(|e| match e {
                startup::ApplyError::Invalid(e) => Error::Config(e),
                _ => Error::Save,
            })?;
        model.raw.clone().validate().map_err(Error::Config)?;
        let content = serde_json::to_vec_pretty(&model.document(None))?;
        if Model::disk(&content)? != model {
            return Err(Error::Invalid);
        }
        let revision = store::save(&self.folder, disk, &content, self.inject, || {
            self.recheck(&picks)?;
            self.manager.edit(|s, _| self.verify(s, &picks))
        })?;
        Ok((model, picks, revision))
    }
    #[cfg(test)]
    fn isolated_update(&mut self, path: &str, bytes: &[u8]) -> Check<(u16, Value)> {
        let saving = path == "config/apply";
        let (model, picks, revision) = if saving {
            let c: Change<SecretEdit> = serde_json::from_slice(bytes)?;
            let disk = self.base(&c.format, &c.base)?;
            self.save(&disk, c.config, c.secret, None)?
        } else if path == "config/reapply" {
            let c: Reapply = serde_json::from_slice(bytes)?;
            let disk = self.base(&c.format, &c.base)?;
            (disk.model, Selections::new(), disk.revision)
        } else {
            return Err(Error::Request);
        };
        // Publication has already succeeded. Even a late collision with a
        // live manual port must be reported as pending, not as a failed save.
        let checked = self.recheck(&picks).is_ok();
        let regs = model.registrations(&self.manual(&model, &picks));
        let switched = self.manager.edit(|s, _| {
            if self.inject == Inject::Expired {
                for pick in picks.values() {
                    let src = super::watch::Source::Midi(pick.key.direction);
                    s.signal(src, s.inventory.get(src).epoch, super::watch::Event::Change);
                }
            }
            let applied = checked
                && self.inject != Inject::Switch
                && self.verify(s, &picks).is_ok()
                && regs
                    .is_ok_and(|regs| s.apply(if model.raw.midi.enabled { regs } else { vec![] }));
            if applied && model.raw.midi.enabled {
                Self::transfer(s, &picks);
            }
            applied
        });
        self.search = Search::default();
        if !switched {
            self.pending = Some(revision.clone());
            return Ok((
                409,
                json!({"saved":saving,"revision":revision,"error":"apply","applied_generation":null,
                "message":"適用できません。選択が失効した場合は再検索してください。","config":model.document(Some((&revision,self.salt)))}),
            ));
        }
        self.generation += 1;
        self.pending = None;
        self.active = model;
        Ok((
            200,
            json!({"saved":saving,"applied_generation":self.generation,"revision":revision,
            "config":self.active.document(Some((&revision,self.salt)))}),
        ))
    }
}
#[cfg(test)]
fn response((code, value): (u16, Value)) -> Response {
    (
        StatusCode::from_u16(code).unwrap(),
        [("content-type", "application/json")],
        value.to_string(),
    )
        .into_response()
}
#[cfg(test)]
fn routes(editor: Arc<Mutex<Editor>>) -> Router {
    let mut app = Router::new();
    let search = Arc::new(tokio::sync::Semaphore::new(1));
    for path in [
        "config",
        "status",
        "config/validate",
        "config/apply",
        "config/reapply",
        "midi/devices",
        "midi/connect",
    ] {
        let editor = editor.clone();
        let slot = search.clone();
        let handler = move |body: Bytes| async move {
            let permit = if path == "midi/devices" {
                let Ok(p) = slot.try_acquire_owned() else {
                    return response(Error::Busy.reply());
                };
                Some(p)
            } else {
                None
            };
            let start = Instant::now();
            let task = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                editor
                    .try_lock()
                    .map_err(|_| Error::Busy)?
                    .request_at(path, &body, start)
            });
            let result = if path == "midi/devices" {
                match tokio::time::timeout(Duration::from_secs(3), task).await {
                    Ok(v) => v,
                    Err(_) => return response(Error::Discovery(discovery::Issue::Timeout).reply()),
                }
            } else {
                task.await
            };
            match result {
                Ok(reply) => response(reply.unwrap_or_else(Error::reply)),
                Err(_) => response((503, json!({"saved":null,"error":"outcome_unknown"}))),
            }
        };
        app = app.route(
            &format!("/api/{path}"),
            if matches!(path, "config" | "status") {
                get(handler)
            } else {
                post(handler)
            },
        );
    }
    app.route(
        "/api/preview",
        post(
            async |body: String| match chainhub::config::preview(&body) {
                Ok(value) => response((200, json!(value))),
                Err(e) => response(Error::Config(e).reply()),
            },
        ),
    )
}
