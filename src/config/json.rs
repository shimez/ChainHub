//! Keep each field's original JSON until its variant is known. Unlike parsing into
//! serde_json::Value, this preserves duplicate keys and the original number tokens.
use super::*;
use crate::value::FiniteF32;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

struct Fields<'a>(BTreeMap<String, &'a RawValue>);
impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = Fields<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut fields = BTreeMap::new();
                while let Some((key, value)) = map.next_entry::<String, &'de RawValue>()? {
                    if fields.contains_key(&key) {
                        return Err(serde::de::Error::custom(format!("duplicate field `{key}`")));
                    }
                    fields.insert(key, value);
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(ObjectVisitor)
    }
}

struct Node<'a> {
    text: &'a str,
    path: String,
}
impl<'a> Node<'a> {
    fn read<T: Deserialize<'a>>(&self) -> Result<T, ConfigError> {
        serde_json::from_str(self.text).map_err(|e| ConfigError::new(&self.path, e))
    }
    fn object(&self) -> Result<Object<'a>, ConfigError> {
        Ok(Object {
            fields: self.read::<Fields>()?.0,
            path: self.path.clone(),
        })
    }
    fn array<T>(
        &self,
        parse: impl Fn(Node<'a>) -> Result<T, ConfigError>,
    ) -> Result<Vec<T>, ConfigError> {
        self.read::<Vec<&RawValue>>()?
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                parse(Node {
                    text: item.get(),
                    path: format!("{}[{i}]", self.path),
                })
            })
            .collect()
    }
    fn string_enum<T: DeserializeOwned>(&self) -> Result<T, ConfigError> {
        self.read::<String>()?;
        self.read()
    }
}
struct Object<'a> {
    fields: BTreeMap<String, &'a RawValue>,
    path: String,
}
impl<'a> Object<'a> {
    fn take(&mut self, key: &str) -> Result<Node<'a>, ConfigError> {
        let path = if self.path == "$" {
            key.into()
        } else {
            format!("{}.{key}", self.path)
        };
        let raw = self
            .fields
            .remove(key)
            .ok_or_else(|| ConfigError::new(&path, "missing field"))?;
        Ok(Node {
            text: raw.get(),
            path,
        })
    }
    fn read<T: Deserialize<'a>>(&mut self, key: &str) -> Result<T, ConfigError> {
        self.take(key)?.read()
    }
    fn finish<T>(self, value: T) -> Result<T, ConfigError> {
        if let Some(key) = self.fields.keys().next() {
            return Err(ConfigError::new(
                format!("{}.{key}", self.path),
                "unknown field",
            ));
        }
        Ok(value)
    }
}

fn value(node: Node) -> Result<Value, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("type")?;
    let n = o.take("value")?;
    let v = match tag.read::<String>()?.as_str() {
        "int32" => Value::Int32(n.read()?),
        "float32" => {
            // Parsing the numeric token directly preserves -0 and avoids double rounding.
            let float = n
                .text
                .parse::<f32>()
                .ok()
                .and_then(FiniteF32::new)
                .ok_or_else(|| ConfigError::new(n.path, "expected a finite Float32 number"))?;
            Value::Float32(float)
        }
        "string" => Value::String(n.read()?),
        "bool" => Value::Bool(n.read()?),
        _ => return Err(ConfigError::new(tag.path, "unknown value type")),
    };
    o.finish(v)
}
fn source(node: Node) -> Result<ValueSource, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("source")?;
    let s = match tag.read::<String>()?.as_str() {
        "loop_index" => ValueSource::LoopIndex,
        "fixed" => ValueSource::Fixed {
            value: value(o.take("value")?)?,
        },
        "input_argument" => ValueSource::InputArgument {
            index: o.read("index")?,
        },
        _ => return Err(ConfigError::new(tag.path, "unknown value source")),
    };
    o.finish(s)
}
fn endpoint(node: Node) -> Result<Endpoint, ConfigError> {
    let mut o = node.object()?;
    let ip = o.take("ip")?;
    let ip = ip
        .read::<String>()?
        .parse()
        .map_err(|e| ConfigError::new(ip.path, e))?;
    let port = o.read("port")?;
    o.finish(Endpoint { ip, port })
}
fn condition(node: Node) -> Result<Match, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("mode")?;
    let address = o.read("address")?;
    let m = match tag.read::<String>()?.as_str() {
        "exact" => Match::Exact {
            address,
            arguments: o.take("arguments")?.array(value)?,
        },
        "address_only" => Match::AddressOnly { address },
        _ => return Err(ConfigError::new(tag.path, "unknown match mode")),
    };
    o.finish(m)
}
fn action(node: Node, depth: usize) -> Result<Action, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("kind")?;
    let action = match tag.read::<String>()?.as_str() {
        "loop" => {
            check_loop_depth(depth, &o.path)?;
            Action::Loop {
                count: source(o.take("count")?)?,
                actions: o.take("actions")?.array(|child| action(child, depth + 1))?,
            }
        }
        "osc" => Action::Osc {
            address: o.read("address")?,
            arguments: o.take("arguments")?.array(source)?,
            destination_override: if o.fields.contains_key("destination_override") {
                Some(endpoint(o.take("destination_override")?)?)
            } else {
                None
            },
        },
        "wait" => Action::Wait {
            duration_ms: source(o.take("duration_ms")?)?,
        },
        "stop_all_chains" => Action::StopAllChains,
        "call_chain" => Action::CallChain {
            chain_id: ChainId(uuid(o.take("chain_id")?)?),
        },
        _ => return Err(ConfigError::new(tag.path, "unknown action kind")),
    };
    o.finish(action)
}
fn uuid(node: Node) -> Result<Uuid, ConfigError> {
    node.read::<String>()?
        .parse()
        .map_err(|e| ConfigError::new(node.path, e))
}
fn trigger(node: Node) -> Result<Trigger, ConfigError> {
    let mut o = node.object()?;
    let t = Trigger {
        id: TriggerId(uuid(o.take("id")?)?),
        name: o.read("name")?,
        enabled: o.read("enabled")?,
        condition: condition(o.take("match")?)?,
        chain_id: ChainId(uuid(o.take("chain_id")?)?),
    };
    o.finish(t)
}
fn chain(node: Node) -> Result<Chain, ConfigError> {
    let mut o = node.object()?;
    let c = Chain {
        id: ChainId(uuid(o.take("id")?)?),
        name: o.read("name")?,
        retrigger: o.take("retrigger")?.string_enum()?,
        actions: o.take("actions")?.array(|node| action(node, 0))?,
    };
    o.finish(c)
}
pub(super) fn parse(input: &str) -> Result<RawConfig, ConfigError> {
    let mut root = Node {
        text: input,
        path: "$".into(),
    }
    .object()?;
    let schema_version = root.read("schema_version")?;
    if schema_version != 1 {
        return Err(ConfigError::new(
            "schema_version",
            "unsupported schema version",
        ));
    }
    let mut osc = root.take("osc")?.object()?;
    let mut rx = osc.take("receive")?.object()?;
    let receive = Receive {
        interface: rx.take("interface")?.string_enum()?,
        port: rx.read("port")?,
    };
    let receive = rx.finish(receive)?;
    let default_destination = endpoint(osc.take("default_destination")?)?;
    let osc = osc.finish(OscConfig {
        receive,
        default_destination,
    })?;
    let config = RawConfig {
        schema_version,
        osc,
        log_mode: root.take("log_mode")?.string_enum()?,
        triggers: root.take("triggers")?.array(trigger)?,
        chains: root.take("chains")?.array(chain)?,
    };
    root.finish(config)
}
