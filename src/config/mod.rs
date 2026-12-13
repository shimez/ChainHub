mod calls;
mod json;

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
    CallChain {
        chain_id: ChainId,
    },
}

impl Action {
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
    Exact {
        address: String,
        arguments: Vec<Value>,
    },
    AddressOnly {
        address: String,
    },
}
impl Match {
    fn address(&self) -> &str {
        match self {
            Self::Exact { address, .. } | Self::AddressOnly { address } => address,
        }
    }
    pub fn accepts(&self, args: &[Value]) -> bool {
        match self {
            Self::Exact { arguments, .. } => arguments == args,
            Self::AddressOnly { .. } => true,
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
    pub schema_version: u32,
    pub osc: OscConfig,
    pub log_mode: LogMode,
    pub triggers: Vec<Trigger>,
    pub chains: Vec<Chain>,
}
impl Default for RawConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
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
    pub path: String,
    pub reason: String,
    pub related_triggers: Vec<TriggerId>,
}
impl ConfigError {
    fn new(path: impl Into<String>, reason: impl ToString) -> Self {
        Self {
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
        return Err(ConfigError::new(path, "expected / prefix and no NUL"));
    }
    Ok(())
}
fn check_value(value: &Value, path: String) -> Result<(), ConfigError> {
    if matches!(value, Value::String(s) if s.contains('\0')) {
        return Err(ConfigError::new(path, "OSC string contains NUL"));
    }
    Ok(())
}
fn check_name(name: &str, path: String) -> Result<(), ConfigError> {
    if name.trim().is_empty() {
        return Err(ConfigError::new(path, "empty or blank name"));
    }
    Ok(())
}

impl RawConfig {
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
                path: "chains".into(),
                reason: format!("referenced chain {}", id.0),
                related_triggers,
            });
        }
        for (i, caller) in self.chains.iter().enumerate() {
            if let Some(j) = caller
                .actions
                .iter()
                .position(|a| matches!(a, Action::CallChain { chain_id } if *chain_id == id))
            {
                return Err(ConfigError::new(
                    format!("chains[{i}].actions[{j}].chain_id"),
                    format!("chain {} is called by {}", id.0, caller.id.0),
                ));
            }
        }
        Ok(self
            .chains
            .iter()
            .position(|c| c.id == id)
            .map(|index| self.chains.remove(index)))
    }

    pub fn validate(self) -> Result<ValidatedConfig, ConfigError> {
        if self.schema_version != 1 {
            return Err(ConfigError::new(
                "schema_version",
                "unsupported schema version",
            ));
        }
        let mut chains = HashMap::new();
        let mut has_calls = false;
        for (i, chain) in self.chains.iter().enumerate() {
            let p = format!("chains[{i}]");
            if chains.insert(chain.id, i).is_some() {
                return Err(ConfigError::new(format!("{p}.id"), "duplicate chain UUID"));
            }
            check_name(&chain.name, format!("{p}.name"))?;
            for (j, action) in chain.actions.iter().enumerate() {
                let p = format!("{p}.actions[{j}]");
                match action {
                    Action::CallChain { .. } => has_calls = true,
                    Action::Osc {
                        address, arguments, ..
                    } => {
                        check_address(address, format!("{p}.address"))?;
                        for (k, source) in arguments.iter().enumerate() {
                            if let ValueSource::Fixed { value } = source {
                                check_value(value, format!("{p}.arguments[{k}].value.value"))?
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
                        duration_ms: ValueSource::InputArgument { .. },
                    }
                    | Action::StopAllChains => {}
                }
            }
        }
        if has_calls {
            calls::validate(&self.chains, &chains)?;
        }
        let mut ids = HashSet::new();
        let mut by_address: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, t) in self.triggers.iter().enumerate() {
            let p = format!("triggers[{i}]");
            if !ids.insert(t.id) {
                return Err(ConfigError::new(
                    format!("{p}.id"),
                    "duplicate trigger UUID",
                ));
            }
            check_name(&t.name, format!("{p}.name"))?;
            if !chains.contains_key(&t.chain_id) {
                return Err(ConfigError {
                    path: format!("{p}.chain_id"),
                    reason: format!("unknown chain {}", t.chain_id.0),
                    related_triggers: vec![t.id],
                });
            }
            check_address(t.condition.address(), format!("{p}.match.address"))?;
            if let Match::Exact { arguments, .. } = &t.condition {
                for (j, value) in arguments.iter().enumerate() {
                    check_value(value, format!("{p}.match.arguments[{j}].value"))?
                }
            }
            if t.enabled {
                let bucket = by_address.entry(t.condition.address().into()).or_default();
                for &other in bucket.iter() {
                    let prior = &self.triggers[other];
                    if prior.chain_id == t.chain_id && prior.condition == t.condition {
                        return Err(ConfigError {
                            path: format!("{p}.match"),
                            reason: "duplicate enabled trigger".into(),
                            related_triggers: vec![prior.id, t.id],
                        });
                    }
                }
                bucket.push(i);
            }
        }
        Ok(ValidatedConfig {
            raw: self,
            chains,
            by_address,
        })
    }
}

#[derive(Debug)]
pub struct ValidatedConfig {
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
