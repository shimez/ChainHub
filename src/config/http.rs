//! HTTP model, authorization boundary and isolated Windows transport.
mod render;
mod runtime;
mod wire;
use super::*;
use crate::obs::{Password, Protected};
pub use runtime::{Key, Outcome, Pool, Ticket, management_port};

fn invalid() -> ConfigError {
    ConfigError::new("http", "invalid HTTP configuration or authorization")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    None,
    Basic,
    Bearer,
    ApiKey,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Auth {
    pub kind: AuthKind,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub username: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub header: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    secret_dpapi: Option<String>,
}
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
impl fmt::Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: Uuid,
    pub name: String,
    pub origin: String,
    pub auth: Auth,
}
#[derive(Deserialize)]
#[serde(
    tag = "action",
    content = "password",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum SecretEdit {
    Keep,
    Replace(Password),
    Delete,
}
impl Profile {
    fn binding(&self) -> Vec<u8> {
        serde_json::to_vec(&(
            "ChainHub:http:v1",
            self.id,
            &self.origin,
            self.auth.kind,
            &self.auth.username,
            &self.auth.header,
        ))
        .unwrap()
    }
    pub fn has_secret(&self) -> bool {
        self.auth.secret_dpapi.is_some()
    }
    pub fn edit_secret(
        &mut self,
        old: Option<&Profile>,
        edit: SecretEdit,
    ) -> Result<(), ConfigError> {
        self.auth.secret_dpapi = match edit {
            SecretEdit::Delete => None,
            SecretEdit::Keep => {
                let old = old
                    .filter(|p| p.binding() == self.binding())
                    .ok_or_else(invalid)?;
                old.auth.secret_dpapi.clone()
            }
            SecretEdit::Replace(value) if self.auth.kind != AuthKind::None => Some(
                value
                    .seal_for(self.binding(), self.auth.kind != AuthKind::Basic)
                    .map_err(|_| invalid())?
                    .0,
            ),
            _ => return Err(invalid()),
        };
        Ok(())
    }
    pub fn port(&self) -> Option<u16> {
        let port = self
            .origin
            .strip_prefix("http://127.0.0.1:")
            .or_else(|| self.origin.strip_prefix("https://127.0.0.1:"))?;
        let n = port.parse::<NonZeroU16>().ok()?;
        (port == n.to_string()).then_some(n.get())
    }
    fn validate(&self, enabled: bool) -> Result<(), ConfigError> {
        let a = &self.auth;
        let fields = match a.kind {
            AuthKind::Basic => {
                a.header.is_none()
                    && a.username.as_ref().is_some_and(|s| {
                        s.len() <= 512 && !s.contains(':') && !s.chars().any(char::is_control)
                    })
            }
            AuthKind::ApiKey => {
                a.username.is_none() && a.header.as_deref().is_some_and(header_name)
            }
            AuthKind::Bearer | AuthKind::None => a.username.is_none() && a.header.is_none(),
        };
        if self.id.is_nil()
            || self.port().is_none()
            || self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.name.chars().any(char::is_control)
            || !fields
        {
            return Err(invalid());
        }
        if let Some(blob) = &a.secret_dpapi {
            if a.kind == AuthKind::None || blob.len() > 16384 {
                return Err(invalid());
            }
            Protected(blob.clone())
                .verify_for(self.binding(), a.kind != AuthKind::Basic)
                .map_err(|_| invalid())?;
        } else if enabled && a.kind != AuthKind::None {
            return Err(invalid());
        }
        Ok(())
    }
    pub(super) fn placeholder(id: Uuid) -> Self {
        Self {
            id,
            name: id.to_string(),
            origin: "http://127.0.0.1:1".into(),
            auth: Auth {
                kind: AuthKind::None,
                username: None,
                header: None,
                secret_dpapi: None,
            },
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(skip)]
    routes: std::collections::BTreeMap<Uuid, String>,
    pub enabled: bool,
    pub profiles: Vec<Profile>,
    approvals: Vec<Approval>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    profile_id: Uuid,
    revision: String,
}
impl Settings {
    pub fn public(&self) -> serde_json::Value {
        let profiles: Vec<_> = self
            .profiles
            .iter()
            .map(|p| {
                let mut profile = p.clone();
                profile.auth.secret_dpapi = None;
                let mut v = serde_json::json!(profile);
                v["stored"] = p.has_secret().into();
                v["allowed"] = self.approvals.iter().any(|a| a.profile_id == p.id).into();
                v
            })
            .collect();
        serde_json::json!({"enabled":self.enabled,"profiles":profiles})
    }
    pub(super) fn private_fields(&self) -> bool {
        !self.approvals.is_empty() || self.profiles.iter().any(Profile::has_secret)
    }
    /// Only the Windows binding decoder supplies this projection, never JSON.
    pub fn bind_input(&mut self, id: Uuid, identity: &[u8]) -> Result<(), ConfigError> {
        self.routes.insert(
            id,
            crate::startup::revision(identity).map_err(|_| invalid())?,
        );
        Ok(())
    }
    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn revoke_all(&mut self) {
        self.enabled = false;
        self.routes.clear();
        self.approvals.clear()
    }
    pub fn revoke(&mut self, id: Uuid) {
        self.approvals.retain(|a| a.profile_id != id)
    }
    pub fn profile(&self, id: Uuid) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        if self.profiles.len() > 16
            || self.approvals.len() > self.profiles.len()
            || (!self.enabled && !self.approvals.is_empty())
        {
            return Err(invalid());
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for p in &self.profiles {
            if !ids.insert(p.id) || !names.insert(p.name.trim().to_lowercase()) {
                return Err(invalid());
            }
            p.validate(self.enabled)?;
        }
        Ok(())
    }
}
impl RawConfig {
    // A previous grant can be carried forward only when the protected
    // projection is identical. The persisted revision still covers all inputs.
    fn relevant_revision(&self, id: Uuid) -> Result<String, ConfigError> {
        self.revision_for(id, true)
    }
    pub fn unchanged_grant(&self, old: &Self, id: Uuid) -> Result<bool, ConfigError> {
        Ok(old.http.enabled
            && old.http.approvals.iter().any(|a| a.profile_id == id)
            && old.relevant_revision(id)? == self.relevant_revision(id)?)
    }
    // A review covers each referencing chain and every route leading to it.
    // Traverse backwards once; never expand all paths in a shared DAG.
    fn http_revision(&self, id: Uuid) -> Result<String, ConfigError> {
        self.revision_for(id, false)
    }
    fn revision_for(&self, id: Uuid, relevant: bool) -> Result<String, ConfigError> {
        let profile = self.http.profile(id).ok_or_else(invalid)?;
        let mut included = HashSet::new();
        let mut parents: HashMap<ChainId, Vec<ChainId>> = HashMap::new();
        for c in &self.chains {
            walk_actions(&c.actions, "chains", 0, &mut |a, _, _| {
                match a {
                    Action::HttpRequest(r) if r.profile_id == id => {
                        included.insert(c.id);
                    }
                    Action::CallChain { chain_id } => {
                        parents.entry(*chain_id).or_default().push(c.id)
                    }
                    _ => (),
                }
                Ok(())
            })?;
        }
        let mut todo: Vec<_> = included.iter().copied().collect();
        while let Some(child) = todo.pop() {
            for &parent in parents.get(&child).into_iter().flatten() {
                if included.insert(parent) {
                    todo.push(parent)
                }
            }
        }
        let chains: Vec<_> = self
            .chains
            .iter()
            .filter(|c| included.contains(&c.id))
            .collect();
        let triggers: Vec<_> = self
            .triggers
            .iter()
            .filter(|t| included.contains(&t.chain_id))
            .collect();
        let mut routes = std::collections::BTreeMap::new();
        for t in &triggers {
            if t.enabled
                && let Match::Midi(filter) = &t.condition
            {
                let input = filter.key().0;
                routes.insert(input, self.http.routes.get(&input).ok_or_else(invalid)?);
            }
        }
        if relevant {
            let osc = triggers
                .iter()
                .any(|t| !matches!(t.condition, Match::Midi(_) | Match::Keyboard(_)));
            let keyboard = triggers
                .iter()
                .any(|t| matches!(t.condition, Match::Keyboard(_)));
            let inputs: Vec<_> = self
                .midi
                .inputs
                .iter()
                .filter(|i| routes.contains_key(&i.id))
                .collect();
            let data = serde_json::to_vec(&(
                profile,
                chains,
                triggers,
                osc.then_some(&self.osc.receive),
                keyboard.then_some(&self.keyboard),
                (!inputs.is_empty()).then_some(self.midi.enabled),
                inputs,
                routes,
            ))
            .map_err(|_| invalid())?;
            return crate::startup::revision(&data).map_err(|_| invalid());
        }
        let mut bytes = serde_json::to_vec(&(
            profile,
            chains,
            triggers,
            &self.osc.receive,
            &self.keyboard,
            &self.midi.inputs,
            self.midi.enabled,
        ))
        .map_err(|_| invalid())?;
        if !routes.is_empty() {
            bytes.extend(serde_json::to_vec(&routes).map_err(|_| invalid())?);
        }
        crate::startup::revision(&bytes).map_err(|_| invalid())
    }
    pub fn confirm_http(&mut self, id: Uuid) -> Result<(), ConfigError> {
        if !self.http.enabled {
            return Err(invalid());
        }
        let revision = self.http_revision(id)?;
        self.http.revoke(id);
        self.http.approvals.push(Approval {
            profile_id: id,
            revision,
        });
        Ok(())
    }
    pub(super) fn check_http_approvals(&self) -> Result<(), ConfigError> {
        let mut seen = HashSet::new();
        for a in &self.http.approvals {
            if !seen.insert(a.profile_id) || a.revision != self.http_revision(a.profile_id)? {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
impl ValidatedConfig {
    /// Submission separately reserves the port against live management listeners.
    pub fn approved_http(&self, id: Uuid, management_port: Option<u16>) -> Option<&Profile> {
        let h = &self.config().http;
        let p = h.profile(id)?;
        (h.enabled && h.approvals.iter().any(|a| a.profile_id == id) && p.port() != management_port)
            .then_some(p)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rebind {
    Text,
    LocalFile,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Parameter {
    Source(ValueSource),
    Missing { rebind: Rebind },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Query {
    pub name: String,
    pub value: Parameter,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub name: String,
    pub value: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Member {
    pub name: String,
    pub node: JsonNode,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum JsonNode {
    Null,
    Scalar { value: Parameter },
    Array { array: Vec<JsonNode> },
    Object { object: Vec<Member> },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    Text { value: Parameter },
    Json { root: JsonNode },
}
#[derive(Clone, PartialEq, Serialize)]
pub struct Request {
    pub profile_id: Uuid,
    pub method: Method,
    pub path: String,
    pub query: Vec<Query>,
    pub headers: Vec<Header>,
    pub body: Option<Body>,
    pub timeout_ms: u32,
    #[serde(skip_serializing_if = "FailurePolicy::stops")]
    pub stop_on_failure: FailurePolicy,
}
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HTTP Request")
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    Busy,
    Connect,
    Transport,
    Timeout,
    Status(u16),
    Permission,
    Tls,
    Invalid,
    Size,
    Cancelled,
    Internal,
}
impl Failure {
    pub fn class(self) -> FailureClass {
        match self {
            Self::Busy
            | Self::Connect
            | Self::Transport
            | Self::Timeout
            | Self::Status(300..=599) => FailureClass::Ordinary,
            _ => FailureClass::Protected,
        }
    }
}
fn header_name(s: &str) -> bool {
    let key = s.to_ascii_lowercase();
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
        && !key.starts_with("proxy-")
        && !matches!(
            key.as_str(),
            "authorization"
                | "host"
                | "connection"
                | "content-length"
                | "transfer-encoding"
                | "te"
                | "trailer"
                | "expect"
                | "upgrade"
                | "cookie"
                | "set-cookie"
                | "content-type"
                | "content-encoding"
                | "accept-encoding"
                | "keep-alive"
        )
}
fn component_len(s: &str) -> usize {
    s.bytes()
        .map(|c| {
            if c.is_ascii_alphanumeric() || b"-._~".contains(&c) {
                1
            } else {
                3
            }
        })
        .sum()
}
impl Parameter {
    fn sample(&self, depth: usize, portable: bool) -> Result<serde_json::Value, ConfigError> {
        use serde_json::json;
        match self {
            Self::Source(ValueSource::Fixed { value }) => Ok(match value {
                Value::String(s) if !s.contains('\0') => json!(s),
                Value::String(_) => return Err(invalid()),
                Value::Int32(i) => json!(i),
                Value::Bool(b) => json!(b),
                Value::Float32(n) => json!(n.get()),
            }),
            Self::Source(ValueSource::InputArgument { .. }) => Ok(json!("")),
            Self::Source(ValueSource::LoopIndex) if depth > 0 => Ok(json!(1)),
            Self::Missing { .. } if portable => Ok(json!("")),
            _ => Err(invalid()),
        }
    }
}
impl JsonNode {
    fn sample(
        &self,
        depth: usize,
        portable: bool,
        level: usize,
        left: &mut usize,
    ) -> Result<serde_json::Value, ConfigError> {
        use serde_json::Value as J;
        if level > 16 || *left == 0 {
            return Err(invalid());
        }
        *left -= 1;
        let mut child = |v: &Self| v.sample(depth, portable, level + 1, left);
        Ok(match self {
            Self::Null => J::Null,
            Self::Scalar { value } => value.sample(depth, portable)?,
            Self::Array { array } => J::Array(array.iter().map(child).collect::<Result<_, _>>()?),
            Self::Object { object } => {
                let mut map = serde_json::Map::new();
                for m in object {
                    if m.name.contains('\0')
                        || map.insert(m.name.clone(), child(&m.node)?).is_some()
                    {
                        return Err(invalid());
                    }
                }
                J::Object(map)
            }
        })
    }
}
impl Request {
    pub fn new(profile_id: Uuid) -> Self {
        Self {
            profile_id,
            method: Method::Get,
            path: "/".into(),
            query: vec![],
            headers: vec![],
            body: None,
            timeout_ms: 3000,
            stop_on_failure: FailurePolicy::default(),
        }
    }
    pub(super) fn validate(
        &self,
        settings: &Settings,
        path: &str,
        depth: usize,
        portable: bool,
    ) -> Result<(), ConfigError> {
        self.check(settings, depth, portable)
            .map_err(|_| ConfigError::new(path, "invalid HTTP request"))
    }
    // The owner repeats these checks and bounds the resolved wire representation.
    fn check(&self, settings: &Settings, depth: usize, portable: bool) -> Result<(), ConfigError> {
        let profile = settings.profile(self.profile_id).ok_or_else(invalid)?;
        self.check_profile(profile, depth, portable)
    }
    fn check_profile(
        &self,
        profile: &Profile,
        depth: usize,
        portable: bool,
    ) -> Result<(), ConfigError> {
        if !(100..=10000).contains(&self.timeout_ms)
            || self.query.len() > 32
            || self.headers.len() > 32
            || !self.path.starts_with('/')
            || self.path.contains("//")
            || self.path.split('/').any(|s| matches!(s, "." | ".."))
            || !self
                .path
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&c))
        {
            return Err(invalid());
        }
        let mut size = self.path.len();
        for q in &self.query {
            if q.name.is_empty() || q.name.chars().any(char::is_control) {
                return Err(invalid());
            }
            let v = q.value.sample(depth, portable)?;
            size += 2
                + component_len(&q.name)
                + v.as_str()
                    .map_or_else(|| v.to_string().len(), component_len);
        }
        if size > 4096 {
            return Err(invalid());
        }
        let mut names = HashSet::new();
        if let Some(k) = &profile.auth.header {
            names.insert(k.to_ascii_lowercase());
        }
        let mut bytes = 0;
        for h in &self.headers {
            if !header_name(&h.name)
                || !names.insert(h.name.to_ascii_lowercase())
                || !h.value.bytes().all(|c| (32..=126).contains(&c))
            {
                return Err(invalid());
            }
            bytes += h.name.len() + h.value.len() + 4;
        }
        if bytes > 8192 || self.method == Method::Get && self.body.is_some() {
            return Err(invalid());
        }
        let len = match &self.body {
            None => 0,
            Some(Body::Text { value }) => {
                let v = value.sample(depth, portable)?;
                v.as_str().map_or_else(|| v.to_string().len(), str::len)
            }
            Some(Body::Json { root }) => root
                .sample(depth, portable, 1, &mut 1024)?
                .to_string()
                .len(),
        };
        if len > 65536 {
            return Err(invalid());
        }
        Ok(())
    }
}
