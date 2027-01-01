mod calls;
pub mod http;
mod json;
pub mod key_output;
pub use json::chain_file;
pub mod keyboard;
pub mod layout;
pub use json::preview;
pub mod midi;
mod obs;
pub use obs::{ObsAction, ObsConfig};

use crate::value::{Value, ValueSource};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    net::Ipv4Addr,
    num::NonZeroU16,
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChainId(Uuid);
impl ChainId {
    pub fn uuid(self) -> Uuid {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TriggerId(Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interface {
    LocalOnly,
    AllInterfaces,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogMode {
    Normal,
    Debug,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Retrigger {
    Ignore,
    Restart,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Endpoint {
    pub ip: Ipv4Addr,
    pub port: NonZeroU16,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Receive {
    pub interface: Interface,
    pub port: NonZeroU16,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OscConfig {
    pub receive: Receive,
    pub default_destination: Endpoint,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Keyboard(key_output::KeyAction),
    Midi(midi::SendAction),
    Obs {
        #[serde(flatten)]
        action: ObsAction,
        #[serde(skip_serializing_if = "FailurePolicy::stops")]
        stop_on_failure: FailurePolicy,
    },
    HttpRequest(Box<http::Request>),
    Osc {
        address: String,
        arguments: Vec<ValueSource>,
        #[serde(skip_serializing_if = "Option::is_none")]
        destination_override: Option<Endpoint>,
    },
    Wait {
        duration_ms: ValueSource,
    },
    StopAllChains,
    Loop {
        count: ValueSource,
        actions: Vec<Action>,
    },
    CallChain {
        chain_id: ChainId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FailurePolicy(pub bool);
impl Default for FailurePolicy {
    fn default() -> Self {
        Self(true)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureClass {
    Ordinary,
    Protected,
}
impl FailurePolicy {
    pub fn stops(&self) -> bool {
        self.0
    }
    pub fn continues(self, class: FailureClass) -> bool {
        !self.0 && class == FailureClass::Ordinary
    }
}
impl Action {
    pub fn contains_pair(&self) -> bool {
        match self {
            Self::Midi(send) => send.hold_ms().is_some(),
            Self::Loop { actions, .. } => actions.iter().any(Self::contains_pair),
            _ => false,
        }
    }
    pub fn requires_v3(&self) -> bool {
        match self {
            Self::Obs {
                stop_on_failure, ..
            } => !stop_on_failure.stops(),
            Self::HttpRequest(_) => true,
            Self::Loop { actions, .. } => actions.iter().any(Self::requires_v3),
            _ => false,
        }
    }
    pub fn contains_keyboard(&self) -> bool {
        match self {
            Self::Keyboard(_) => true,
            Self::Loop { actions, .. } => actions.iter().any(Self::contains_keyboard),
            _ => false,
        }
    }
    pub fn osc(address: String) -> Self {
        Self::Osc {
            address,
            arguments: Vec::new(),
            destination_override: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Match {
    Keyboard(keyboard::Hotkey),
    Midi(midi::Filter),
    Exact {
        address: String,
        arguments: Vec<Value>,
    },
    AddressOnly {
        address: String,
    },
}
impl Match {
    fn address(&self) -> Option<&str> {
        match self {
            Self::Exact { address, .. } | Self::AddressOnly { address } => Some(address),
            Self::Midi(_) | Self::Keyboard(_) => None,
        }
    }
    pub fn accepts(&self, args: &[Value]) -> bool {
        match self {
            Self::Exact { arguments, .. } => arguments == args,
            Self::AddressOnly { .. } => true,
            Self::Midi(_) | Self::Keyboard(_) => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chain {
    id: ChainId,
    pub name: String,
    pub retrigger: Retrigger,
    pub actions: Vec<Action>,
}
impl Chain {
    pub fn new(name: String) -> Self {
        Self {
            id: ChainId(Uuid::new_v4()),
            name,
            retrigger: Retrigger::Ignore,
            actions: vec![],
        }
    }
    pub fn id(&self) -> ChainId {
        self.id
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trigger {
    id: TriggerId,
    pub name: String,
    pub enabled: bool,
    #[serde(rename = "match")]
    pub condition: Match,
    pub chain_id: ChainId,
}
impl Trigger {
    pub fn new(name: String, address: String, chain_id: ChainId) -> Self {
        Self {
            id: TriggerId(Uuid::new_v4()),
            name,
            enabled: true,
            condition: Match::Exact {
                address,
                arguments: vec![],
            },
            chain_id,
        }
    }
    pub fn id(&self) -> TriggerId {
        self.id
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RawConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_layout: Option<layout::Layout>,
    #[serde(skip_serializing_if = "http::Settings::empty")]
    pub http: http::Settings,
    #[serde(skip_serializing_if = "key_output::Permission::off")]
    pub keyboard_output: key_output::Permission,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<keyboard::Settings>,
    pub midi: midi::Settings,
    pub schema_version: u32,
    pub obs: ObsConfig,
    pub osc: OscConfig,
    pub log_mode: LogMode,
    pub triggers: Vec<Trigger>,
    pub chains: Vec<Chain>,
}
impl Default for RawConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            list_layout: None,
            http: Default::default(),
            keyboard_output: Default::default(),
            keyboard: None,
            midi: midi::Settings::default(),
            obs: ObsConfig::default(),
            osc: OscConfig {
                receive: Receive {
                    interface: Interface::LocalOnly,
                    port: NonZeroU16::new(19000).unwrap(),
                },
                default_destination: Endpoint {
                    ip: Ipv4Addr::LOCALHOST,
                    port: NonZeroU16::new(9000).unwrap(),
                },
            },
            log_mode: LogMode::Normal,
            triggers: vec![],
            chains: vec![],
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ConfigError {
    pub detail: Option<Box<serde_json::Value>>,
    pub path: String,
    pub reason: String,
    pub related_triggers: Vec<TriggerId>,
}
impl ConfigError {
    pub fn obsolete(&self) -> bool {
        self.detail
            .as_ref()
            .is_some_and(|v| v["code"] == "validation.dynamic_obs")
    }
    pub fn public_error(&self) -> serde_json::Value {
        let mut data = serde_json::json!({"saved":false,"applied_generation":null,"error":"validation","path":self.path,"message":self.reason,"related_triggers":self.related_triggers});
        if let Some(detail) = &self.detail {
            data["detail"] = (**detail).clone();
        }
        data
    }
    fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = Some(Box::new(detail));
        self
    }
    fn coded(self, code: &'static str) -> Self {
        self.with_detail(serde_json::json!({"code":code}))
    }
    pub(crate) fn new(path: impl Into<String>, reason: impl ToString) -> Self {
        Self {
            detail: None,
            path: path.into(),
            reason: reason.to_string(),
            related_triggers: vec![],
        }
    }
}
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}
impl std::error::Error for ConfigError {}

fn check_address(address: &str, path: String) -> Result<(), ConfigError> {
    if !address.starts_with('/') || address.contains('\0') {
        return Err(
            ConfigError::new(path, "expected / prefix and no NUL").coded("validation.address")
        );
    }
    Ok(())
}
fn check_value(value: &Value, path: String) -> Result<(), ConfigError> {
    if matches!(value, Value::String(s) if s.contains('\0')) {
        return Err(ConfigError::new(path, "OSC string contains NUL").coded("validation.nul"));
    }
    Ok(())
}
fn check_name(name: &str, path: String) -> Result<(), ConfigError> {
    if name.trim().is_empty() {
        return Err(ConfigError::new(path, "empty or blank name").coded("validation.name"));
    }
    Ok(())
}

fn check_loop_depth(depth: usize, path: &str) -> Result<(), ConfigError> {
    if depth >= 8 {
        return Err(ConfigError::new(path, "Loop depth exceeds 8").coded("validation.loop_depth"));
    }
    Ok(())
}

fn walk_actions(
    actions: &[Action],
    parent: &str,
    depth: usize,
    visit: &mut impl FnMut(&Action, &str, usize) -> Result<(), ConfigError>,
) -> Result<(), ConfigError> {
    for (i, action) in actions.iter().enumerate() {
        let path = format!("{parent}.actions[{i}]");
        visit(action, &path, depth)?;
        if let Action::Loop { actions, .. } = action {
            check_loop_depth(depth, &path)?;
            walk_actions(actions, &path, depth + 1, visit)?;
        }
    }
    Ok(())
}

impl RawConfig {
    pub fn requires_pair(&self) -> bool {
        self.chains
            .iter()
            .any(|c| c.actions.iter().any(Action::contains_pair))
    }
    pub fn requires_http_v1(&self) -> bool {
        !self.http.empty()
            || self
                .chains
                .iter()
                .any(|c| c.actions.iter().any(Action::requires_v3))
    }
    pub fn has_keyboard_actions(&self) -> bool {
        self.chains
            .iter()
            .any(|c| c.actions.iter().any(Action::contains_keyboard))
    }
    pub fn requires_keyboard_v2(&self) -> bool {
        self.keyboard_output.enabled || self.has_keyboard_actions()
    }
    pub fn from_editor(input: &str) -> Result<Self, ConfigError> {
        json::parse_editor(input)
    }
    pub fn from_http_editor(input: &str) -> Result<Self, ConfigError> {
        json::parse_config(input, true, true)
    }
    pub fn from_json(input: &str) -> Result<Self, ConfigError> {
        json::parse(input)
    }

    pub fn remove_chain(&mut self, id: ChainId) -> Result<Option<Chain>, ConfigError> {
        let related_triggers: Vec<_> = self
            .triggers
            .iter()
            .filter(|t| t.chain_id == id)
            .map(Trigger::id)
            .collect();
        if !related_triggers.is_empty() {
            return Err(ConfigError {
                detail: Some(Box::new(
                    serde_json::json!({"code":"validation.referenced","args":{"chain":id.0}}),
                )),
                path: "chains".into(),
                reason: format!("referenced chain {}", id.0),
                related_triggers,
            });
        }
        for (i, caller) in self.chains.iter().enumerate() {
            walk_actions(
                &caller.actions,
                &format!("chains[{i}]"),
                0,
                &mut |a, p, _| {
                    if matches!(a, Action::CallChain { chain_id } if *chain_id == id) {
                        return Err(ConfigError::new(
                            format!("{p}.chain_id"),
                            format!("chain {} is called by {}", id.0, caller.id.0),
                        ));
                    }
                    Ok(())
                },
            )?;
        }
        let Some(index) = self.chains.iter().position(|c| c.id == id) else {
            return Ok(None);
        };
        let chain = self.chains.remove(index);
        self.remove_layout_chain(id);
        Ok(Some(chain))
    }

    pub fn validate(self) -> Result<ValidatedConfig, ConfigError> {
        self.validate_for(false)
    }
    fn validate_for(self, portable: bool) -> Result<ValidatedConfig, ConfigError> {
        if let Some(layout) = &self.list_layout {
            layout.check(&self)?;
        }
        self.midi.validate()?;
        self.http.validate()?;
        if self.schema_version != 1 {
            return Err(
                ConfigError::new("schema_version", "unsupported schema version")
                    .coded("validation.schema"),
            );
        }
        if self.obs.ip.is_unspecified() || self.obs.ip.is_multicast() || self.obs.ip.is_broadcast()
        {
            return Err(
                ConfigError::new("obs.ip", "invalid OBS IPv4 address").coded("validation.obs_ip")
            );
        }
        let mut chains = HashMap::new();
        let mut http_requests = HashSet::new();
        let mut edges = vec![Vec::new(); self.chains.len()];
        for (i, chain) in self.chains.iter().enumerate() {
            let p = format!("chains[{i}]");
            if chains.insert(chain.id, i).is_some() {
                return Err(ConfigError::new(format!("{p}.id"), "duplicate chain UUID")
                    .coded("validation.chain_id"));
            }
            check_name(&chain.name, format!("{p}.name"))?;
            walk_actions(&chain.actions, &p, 0, &mut |action, p, depth| {
                match action {
                    Action::Keyboard(op) => {
                        if !op.valid() {
                            return Err(ConfigError::new(p, "invalid keyboard output")
                                .coded("validation.action"));
                        }
                    }
                    Action::Midi(a) => a.validate(&self.midi, p, depth)?,
                    Action::Obs { action, .. } => action.validate(p)?,
                    Action::HttpRequest(a) => {
                        a.validate(&self.http, p, depth, portable)?;
                        http_requests.insert(std::ptr::from_ref(a.as_ref()).addr());
                    }
                    Action::CallChain { chain_id } => {
                        edges[i].push((*chain_id, format!("{p}.chain_id")))
                    }
                    Action::Loop { count, actions } => {
                        if actions.is_empty() {
                            return Err(ConfigError::new(
                                format!("{p}.actions"),
                                "empty Loop body",
                            )
                            .coded("validation.empty_loop"));
                        }
                        match count {
                            ValueSource::LoopIndex => {
                                return Err(ConfigError::new(
                                    format!("{p}.count.source"),
                                    "Loop Index cannot specify Loop count",
                                )
                                .coded("validation.loop_count"));
                            }
                            ValueSource::Fixed { value } => {
                                value
                                    .loop_count()
                                    .map_err(|e| ConfigError::new(format!("{p}.count.value"), e))?;
                            }
                            ValueSource::InputArgument { .. } => {}
                        }
                    }
                    Action::Osc {
                        address, arguments, ..
                    } => {
                        check_address(address, format!("{p}.address"))?;
                        for (k, source) in arguments.iter().enumerate() {
                            if let ValueSource::Fixed { value } = source {
                                check_value(value, format!("{p}.arguments[{k}].value.value"))?
                            } else if depth == 0 && matches!(source, ValueSource::LoopIndex) {
                                return Err(ConfigError::new(
                                    format!("{p}.arguments[{k}].source"),
                                    crate::value::ResolveError::LoopScope,
                                ));
                            }
                        }
                    }
                    Action::Wait {
                        duration_ms: ValueSource::Fixed { value },
                    } => {
                        value
                            .wait_ms()
                            .map_err(|e| ConfigError::new(format!("{p}.duration_ms.value"), e))?;
                    }
                    Action::Wait {
                        duration_ms: ValueSource::LoopIndex,
                    } if depth == 0 => {
                        return Err(ConfigError::new(
                            format!("{p}.duration_ms.source"),
                            crate::value::ResolveError::LoopScope,
                        ));
                    }
                    Action::Wait { .. } | Action::StopAllChains => {}
                }
                Ok(())
            })?;
        }
        if edges.iter().any(|e| !e.is_empty()) {
            calls::validate(&self.chains, &chains, &edges)?;
        }
        let mut ids = HashSet::new();
        let mut by_address: HashMap<String, Vec<usize>> = HashMap::new();
        let mut midi_seen = HashMap::new();
        let mut hotkeys = HashMap::new();
        for (i, t) in self.triggers.iter().enumerate() {
            let p = format!("triggers[{i}]");
            if !ids.insert(t.id) {
                return Err(
                    ConfigError::new(format!("{p}.id"), "duplicate trigger UUID")
                        .coded("validation.trigger_id"),
                );
            }
            check_name(&t.name, format!("{p}.name"))?;
            if !chains.contains_key(&t.chain_id) {
                return Err(ConfigError {
                    detail: Some(Box::new(
                        serde_json::json!({"code":"validation.unknown_chain","args":{"chain":t.chain_id.0}}),
                    )),
                    path: format!("{p}.chain_id"),
                    reason: format!("unknown chain {}", t.chain_id.0),
                    related_triggers: vec![t.id],
                });
            }
            if let Match::Keyboard(key) = t.condition {
                if self.keyboard.is_none() {
                    return Err(ConfigError::new("keyboard", "Keyboard 設定が必要です")
                        .coded("validation.keyboard"));
                }
                if t.enabled
                    && let Some(prior) = hotkeys.insert(key, t.id)
                {
                    return Err(ConfigError {
                        detail: Some(Box::new(serde_json::json!({"code":"validation.hotkey"}))),
                        path: format!("{p}.match"),
                        reason: "有効なホットキーが重複しています".into(),
                        related_triggers: vec![prior, t.id],
                    });
                }
                continue;
            }
            if let Match::Midi(filter) = t.condition {
                if !self.midi.inputs.iter().any(|d| d.id == filter.input_id) {
                    return Err(ConfigError::new(
                        format!("{p}.match.input_id"),
                        "登録済みのMIDI入力を指定してください",
                    )
                    .coded("validation.midi_input"));
                }
                if t.enabled
                    && let Some(prior) = midi_seen.insert((filter, t.chain_id), t.id)
                {
                    return Err(ConfigError {
                        detail: Some(Box::new(
                            serde_json::json!({"code":"validation.duplicate_trigger"}),
                        )),
                        path: format!("{p}.match"),
                        reason: "duplicate enabled trigger".into(),
                        related_triggers: vec![prior, t.id],
                    });
                }
                continue;
            }
            let address = t.condition.address().unwrap();
            check_address(address, format!("{p}.match.address"))?;
            if let Match::Exact { arguments, .. } = &t.condition {
                for (j, value) in arguments.iter().enumerate() {
                    check_value(value, format!("{p}.match.arguments[{j}].value"))?
                }
            }
            if t.enabled {
                let bucket = by_address.entry(address.into()).or_default();
                for &other in bucket.iter() {
                    let prior = &self.triggers[other];
                    if prior.chain_id == t.chain_id && prior.condition == t.condition {
                        return Err(ConfigError {
                            detail: Some(Box::new(
                                serde_json::json!({"code":"validation.duplicate_trigger"}),
                            )),
                            path: format!("{p}.match"),
                            reason: "duplicate enabled trigger".into(),
                            related_triggers: vec![prior.id, t.id],
                        });
                    }
                }
                bucket.push(i);
            }
        }
        self.check_http_approvals()?;
        Ok(ValidatedConfig {
            http_requests,
            raw: self,
            chains,
            by_address,
        })
    }
}

#[derive(Debug)]
pub struct ValidatedConfig {
    // Box allocations remain stable for this immutable validated generation.
    http_requests: HashSet<usize>,
    raw: RawConfig,
    chains: HashMap<ChainId, usize>,
    by_address: HashMap<String, Vec<usize>>,
}

#[derive(Debug, PartialEq)]
pub struct Matches<'a> {
    pub triggers: Vec<TriggerId>,
    pub chains: Vec<ChainId>,
    pub arguments: &'a [Value],
}
impl ValidatedConfig {
    pub fn from_json(input: &str) -> Result<Self, ConfigError> {
        RawConfig::from_json(input)?.validate()
    }
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.raw)
    }
    pub fn config(&self) -> &RawConfig {
        &self.raw
    }
    pub fn chain(&self, id: ChainId) -> Option<&Chain> {
        self.chains.get(&id).map(|&i| &self.raw.chains[i])
    }
    /// One step per candidate (including misses), so callers can yield between batches.
    pub fn candidate_indices(&self, address: &str) -> &[usize] {
        self.by_address.get(address).map_or(&[], Vec::as_slice)
    }
    pub fn candidates<'a>(
        &'a self,
        address: &str,
        args: &'a [Value],
    ) -> impl Iterator<Item = Option<&'a Trigger>> {
        self.candidate_indices(address).iter().map(|&i| {
            let t = &self.raw.triggers[i];
            t.condition.accepts(args).then_some(t)
        })
    }
    pub fn match_message<'a>(&self, address: &str, args: &'a [Value]) -> Matches<'a> {
        let mut result = Matches {
            triggers: vec![],
            chains: vec![],
            arguments: args,
        };
        let mut seen = HashSet::new();
        for t in self.candidates(address, args).flatten() {
            result.triggers.push(t.id);
            if seen.insert(t.chain_id) {
                result.chains.push(t.chain_id)
            }
        }
        result
    }
}
