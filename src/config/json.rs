//! Keep each field's original JSON until its variant is known. Unlike parsing into
//! serde_json::Value, this preserves duplicate keys and the original number tokens.
use super::*;
use crate::value::{Conversion, FiniteF32, Kind, Number, Rule, Target, Test};
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

pub mod chain_file;
mod request;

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
        mut parse: impl FnMut(Node<'a>) -> Result<T, ConfigError>,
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
            .ok_or_else(|| ConfigError::new(&path, "missing field").coded("validation.required"))?;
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
            return Err(
                ConfigError::new(format!("{}.{key}", self.path), "unknown field")
                    .coded("validation.unknown_field"),
            );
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
                .ok_or_else(|| {
                    ConfigError::new(n.path, "expected a finite Float32 number")
                        .coded("validation.finite_float")
                })?;
            Value::Float32(float)
        }
        "string" => Value::String(n.read()?),
        "bool" => Value::Bool(n.read()?),
        _ => {
            return Err(
                ConfigError::new(tag.path, "unknown value type").coded("validation.unknown_type")
            );
        }
    };
    o.finish(v)
}
fn number(o: &mut Object, key: &str, kind: Kind) -> Result<Number, ConfigError> {
    let n = o.take(key)?;
    match kind {
        Kind::Int32 => n.read().map(Number::Int),
        Kind::Float32 => n
            .text
            .parse::<f32>()
            .ok()
            .and_then(FiniteF32::new)
            .map(Number::Float)
            .ok_or_else(|| {
                ConfigError::new(n.path, "有限の Float32 が必要です").coded("validation.finite")
            }),
        Kind::Bool => Err(ConfigError::new(n.path, "数値型が必要です").coded("validation.numeric")),
    }
}

fn conversion(node: Node, target: Target) -> Result<Conversion, ConfigError> {
    let mut o = node.object()?;
    let from = o.take("from")?.string_enum()?;
    let to = o.take("to")?.string_enum()?;
    let tag = o.take("kind")?;
    let rule = match tag.read::<String>()?.as_str() {
        "cast" => Rule::Cast,
        "linear" => Rule::Linear {
            in_min: number(&mut o, "in_min", from)?,
            in_max: number(&mut o, "in_max", from)?,
            out_start: number(&mut o, "out_start", to)?,
            out_end: number(&mut o, "out_end", to)?,
            out_of_range: if o.fields.contains_key("out_of_range") {
                Some(o.take("out_of_range")?.string_enum()?)
            } else {
                None
            },
        },
        "bool" => {
            let test = o.take("test")?;
            Rule::Bool {
                condition: match test.read::<String>()?.as_str() {
                    "nonzero" => Test::Nonzero,
                    "at_least" => Test::AtLeast {
                        threshold: number(&mut o, "threshold", from)?,
                    },
                    _ => {
                        return Err(ConfigError::new(test.path, "unknown Bool test")
                            .coded("validation.bool_test"));
                    }
                },
            }
        }
        _ => {
            return Err(
                ConfigError::new(tag.path, "unknown conversion").coded("validation.conversion")
            );
        }
    };
    o.finish(
        Conversion::new(from, to, rule, target)
            .map_err(|(field, e)| ConfigError::new(format!("{}.{field}", node.path), e))?,
    )
}

/// Pure preview boundary. A bad plan is a validation error; a failed trial
/// is an ordinary response and never participates in validation of a draft.
pub fn preview(input: &str) -> Result<serde_json::Value, ConfigError> {
    let mut o = Node {
        text: input,
        path: "$".into(),
    }
    .object()?;
    let target = match o.read::<String>("target")?.as_str() {
        "osc" => Target::Osc,
        "wait" => Target::Wait,
        "loop" => Target::Loop,
        "muted" | "enabled" => Target::State,
        "volume_db" => o.take("mode")?.string_enum::<obs::Volume>()?.target(),
        "midi" => {
            let message = o.take("message")?.string_enum::<midi::SendMessage>()?;
            let key = o.read::<String>("field")?;
            let (_, min, max) = message
                .send_fields()
                .find(|(name, ..)| *name == key)
                .ok_or_else(|| {
                    ConfigError::new("field", "unknown MIDI parameter")
                        .coded("validation.midi_field")
                })?;
            Target::Midi(min, max)
        }
        _ => return Err(ConfigError::new("target", "unknown target").coded("validation.target")),
    };
    let plan = conversion(o.take("convert")?, target)?;
    let sample = o.take("sample")?;
    o.finish(())?;
    let Ok(sample) = value(sample) else {
        return Ok(
            serde_json::json!({"failure":"仮入力の型・数値を確認してください","failure_detail":{"code":"conversion.sample"}}),
        );
    };
    Ok(match plan.apply(&sample) {
        Ok((result, clamped)) => serde_json::json!({"result":result,"clamped":clamped}),
        Err(reason) => {
            // Conversion returns a closed set of static reasons. Keep the original
            // failure for older editors. Never classify arbitrary input strings.
            let code = match reason {
                "Bool が必要です" => "conversion.bool",
                "Bool 判定は数値から Bool への変換です" => "conversion.boolean",
                "入力の最大値は最小値より大きくしてください" => {
                    "conversion.bounds"
                }
                "Cast の型の組み合わせが不正です" => "conversion.cast",
                "Float32 の範囲外です" => "conversion.float_range",
                "入力型が一致しません" => "conversion.input",
                "Int32 の範囲外です" => "conversion.int_range",
                "Loop: Int32 1～10000" => "conversion.loop",
                "MIDI: Int32 の許容範囲外です" => "conversion.midi",
                "数値の出力型が必要です" => "conversion.numeric",
                "操作に対応していない出力型です" => "conversion.output",
                "入力範囲外です（Error）" => "conversion.outside",
                "音量の許容範囲外です" => "conversion.volume_range",
                "音量は Float32 が必要です" => "conversion.volume_type",
                "Wait: Int32 1～3600000 ms" => "conversion.wait",
                _ => return Ok(serde_json::json!({"failure":reason})),
            };
            serde_json::json!({"failure":reason,"failure_detail":{"code":code}})
        }
    })
}

fn source(node: Node, target: Target) -> Result<ValueSource, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("source")?;
    let s = match tag.read::<String>()?.as_str() {
        "loop_index" => ValueSource::LoopIndex,
        "fixed" => ValueSource::Fixed {
            value: value(o.take("value")?)?,
        },
        "input_argument" => ValueSource::InputArgument {
            index: o.read("index")?,
            convert: if o.fields.contains_key("convert") {
                Some(Box::new(conversion(o.take("convert")?, target)?))
            } else {
                None
            },
        },
        _ => {
            return Err(
                ConfigError::new(tag.path, "unknown value source").coded("validation.source")
            );
        }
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
    let m = match tag.read::<String>()?.as_str() {
        "keyboard" => {
            let key = o.take("key")?;
            let modifiers = o.take("modifiers")?;
            let hotkey =
                keyboard::Hotkey::parse(key.read()?, modifiers.array(|v| v.string_enum())?)
                    .ok_or_else(|| {
                        ConfigError::new(
                            &node.path,
                            "未対応のキー・予約操作、または修飾キーの重複です",
                        )
                        .coded("validation.key")
                    })?;
            Match::Keyboard(hotkey)
        }
        "exact" => Match::Exact {
            address: o.read("address")?,
            arguments: o.take("arguments")?.array(value)?,
        },
        "address_only" => Match::AddressOnly {
            address: o.read("address")?,
        },
        "midi" => {
            use midi::Condition::*;
            let input_id = uuid(o.take("input_id")?)?;
            let message: midi::Voice = o.take("message")?.string_enum()?;
            let mut conditions = [Any; 3];
            for (slot, &(name, lo, hi)) in conditions.iter_mut().zip(message.fields()) {
                let mut c = o.take(name)?.object()?;
                let op = c.take("op")?;
                let (min, max) = match op.read::<String>()?.as_str() {
                    "any" => (lo, hi),
                    "exact" => {
                        let v = c.read("value")?;
                        (v, v)
                    }
                    "range" => (c.read("min")?, c.read("max")?),
                    _ => {
                        return Err(ConfigError::new(op.path, "unknown MIDI condition")
                            .coded("validation.condition"));
                    }
                };
                if min < lo || max > hi || min > max {
                    return Err(ConfigError::new(
                        c.path,
                        format!("範囲は{lo}～{hi}、最小値は最大値以下にしてください"),
                    ));
                }
                *slot = c.finish(if min == max {
                    Exact { value: min }
                } else if (min, max) == (lo, hi) {
                    Any
                } else {
                    Range { min, max }
                })?;
            }
            Match::Midi(midi::Filter {
                input_id,
                message,
                conditions,
            })
        }
        _ => return Err(ConfigError::new(tag.path, "unknown match mode").coded("validation.mode")),
    };
    o.finish(m)
}
fn action(node: Node, depth: usize) -> Result<Action, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("kind")?;
    let action = match tag.read::<String>()?.as_str() {
        "keyboard" => {
            use key_output::KeyAction::*;
            let message = o.take("message")?;
            let op = match message.read::<String>()?.as_str() {
                "key_down" => Down(o.read("usage")?, o.read("modifiers")?),
                "key_up" => Up(o.read("usage")?),
                "key_down_up" => Tap(o.read("usage")?, o.read("modifiers")?, o.read("hold_ms")?),
                "consumer" => Consumer(o.read("usage")?),
                "release_all" => ReleaseAll,
                _ => {
                    return Err(ConfigError::new(message.path, "unknown keyboard operation")
                        .coded("validation.action"));
                }
            };
            if !op.valid() {
                return Err(
                    ConfigError::new(&o.path, "invalid keyboard action").coded("validation.action")
                );
            }
            Action::Keyboard(op)
        }
        "obs" => Action::Obs {
            stop_on_failure: request::policy(&mut o)?,
            action: obs_action(&mut o)?,
        },
        "http_request" => Action::HttpRequest(Box::new(
            request::parse(&mut o)
                .map_err(|_| ConfigError::new(&o.path, "invalid HTTP request"))?,
        )),
        "midi" => {
            let output = o.read("output")?;
            let message = o.take("message")?.string_enum::<midi::SendMessage>()?;
            let hold_ms = if matches!(message, midi::SendMessage::Pair(_)) {
                let ms: u32 = o.read("hold_ms")?;
                if ms > 86_400_000 {
                    return Err(ConfigError::new(
                        format!("{}.hold_ms", o.path),
                        "0～86400000 ms",
                    ));
                }
                Some(ms)
            } else {
                None
            };
            let mut values = std::collections::BTreeMap::new();
            for (name, min, max) in message.send_fields() {
                values.insert(name, source(o.take(name)?, Target::Midi(min, max))?);
            }
            Action::Midi(midi::SendAction {
                output,
                message,
                hold_ms,
                values,
            })
        }
        "loop" => {
            check_loop_depth(depth, &o.path)?;
            Action::Loop {
                count: source(o.take("count")?, Target::Loop)?,
                actions: o.take("actions")?.array(|child| action(child, depth + 1))?,
            }
        }
        "osc" => Action::Osc {
            address: o.read("address")?,
            arguments: o.take("arguments")?.array(|n| source(n, Target::Osc))?,
            destination_override: if o.fields.contains_key("destination_override") {
                Some(endpoint(o.take("destination_override")?)?)
            } else {
                None
            },
        },
        "wait" => Action::Wait {
            duration_ms: source(o.take("duration_ms")?, Target::Wait)?,
        },
        "stop_all_chains" => Action::StopAllChains,
        "call_chain" => Action::CallChain {
            chain_id: ChainId(uuid(o.take("chain_id")?)?),
        },
        _ => {
            return Err(
                ConfigError::new(tag.path, "unknown action kind").coded("validation.action")
            );
        }
    };
    o.finish(action)
}
fn fixed_name(node: Node) -> Result<obs::FixedName, ConfigError> {
    let mut o = node.object()?;
    let tag = o.take("source")?;
    match tag.read::<String>()?.as_str() {
        "fixed" => {}
        "input_argument" => {
            return Err(ConfigError::new(
                &node.path,
                "OBS操作対象名の入力引数指定は廃止されました。旧版等で固定名称に修正してください。",
            )
            .coded("validation.dynamic_obs"));
        }
        _ => {
            return Err(
                ConfigError::new(tag.path, "expected fixed OBS name").coded("validation.fixed_obs")
            );
        }
    }
    let name = value(o.take("value")?)?;
    o.finish(
        obs::FixedName::new(name)
            .map_err(|e| ConfigError::new(format!("{}.value", node.path), e))?,
    )
}
fn obs_action(o: &mut Object<'_>) -> Result<ObsAction, ConfigError> {
    let tag = o.take("operation")?;
    Ok(match tag.read::<String>()?.as_str() {
        "set_current_program_scene" => ObsAction::SetCurrentProgramScene {
            scene_name: fixed_name(o.take("scene_name")?)?,
        },
        "set_scene_item_visibility" => {
            let mode = o.take("mode")?;
            ObsAction::SetSceneItemVisibility {
                container_type: o.take("container_type")?.string_enum()?,
                scene_name: o.read("scene_name")?,
                scene_item_id: o.read("scene_item_id")?,
                visibility: match mode.read::<String>()?.as_str() {
                    "set" => obs::Visibility::Set {
                        enabled: source(o.take("enabled")?, Target::State)?,
                    },
                    "toggle" => obs::Visibility::Toggle,
                    _ => {
                        return Err(ConfigError::new(mode.path, "unknown visibility mode")
                            .coded("validation.visibility"));
                    }
                },
            }
        }
        "set_input_mute" => ObsAction::SetInputMute {
            input_name: fixed_name(o.take("input_name")?)?,
            muted: source(o.take("muted")?, Target::State)?,
        },
        "toggle_input_mute" => ObsAction::ToggleInputMute {
            input_name: fixed_name(o.take("input_name")?)?,
        },
        "set_input_volume" => {
            let mode: obs::Volume = o.take("mode")?.string_enum()?;
            ObsAction::SetInputVolume {
                input_name: fixed_name(o.take("input_name")?)?,
                mode,
                volume_db: source(o.take("volume_db")?, mode.target())?,
            }
        }
        "trigger_media_input_action" => ObsAction::TriggerMediaInputAction {
            input_name: fixed_name(o.take("input_name")?)?,
            media_action: o.take("media_action")?.string_enum()?,
        },
        _ => ObsAction::Output {
            operation: tag.string_enum()?,
        },
    })
}

fn obs_config(node: Node) -> Result<ObsConfig, ConfigError> {
    let mut o = node.object()?;
    let ip = o.take("ip")?;
    let config = ObsConfig {
        enabled: o.read("enabled")?,
        ip: ip
            .read::<String>()?
            .parse()
            .map_err(|e| ConfigError::new(ip.path, e))?,
        port: o.read("port")?,
        password_dpapi: if o.fields.contains_key("password_dpapi") {
            let n = o.take("password_dpapi")?;
            Some(crate::obs::Protected(n.read().map_err(|_| {
                ConfigError::new(n.path, "expected protected string")
                    .coded("validation.protected_string")
            })?))
        } else {
            None
        },
    };
    o.finish(config)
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
    parse_config(input, false, false)
}
pub(super) fn parse_editor(input: &str) -> Result<RawConfig, ConfigError> {
    parse_config(input, true, false)
}
fn midi_settings(node: Node<'_>, editor: bool) -> Result<midi::Settings, ConfigError> {
    fn device(node: Node<'_>, input: bool, editor: bool) -> Result<midi::Device, ConfigError> {
        let mut o = node.object()?;
        let d = midi::Device {
            route: if !input {
                None
            } else if editor || o.fields.contains_key("route") {
                Some(o.read("route")?)
            } else {
                Some(midi::Route::Off {})
            },
            id: o.read("id")?,
            name: o.read("name")?,
            binding: o.read("binding")?,
        };
        o.finish(d)
    }
    let mut o = node.object()?;
    let s = midi::Settings {
        enabled: o.read("enabled")?,
        inputs: o.take("inputs")?.array(|n| device(n, true, editor))?,
        outputs: o.take("outputs")?.array(|n| device(n, false, editor))?,
        default_output_id: o.read("default_output_id")?,
    };
    o.finish(s)
}

pub(super) fn parse_config(
    input: &str,
    editor: bool,
    http: bool,
) -> Result<RawConfig, ConfigError> {
    let mut root = Node {
        text: input,
        path: "$".into(),
    }
    .object()?;
    let schema_version = root.read("schema_version")?;
    if schema_version != 1 {
        return Err(
            ConfigError::new("schema_version", "unsupported schema version")
                .coded("validation.schema"),
        );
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
    let triggers = root.take("triggers")?.array(trigger)?;
    let keyboard = if root.fields.contains_key("keyboard") {
        let mut fields = root.take("keyboard")?.object()?;
        let enabled = fields.read("enabled")?;
        let settings = fields.finish(keyboard::Settings { enabled })?;
        (enabled
            || triggers
                .iter()
                .any(|t| matches!(t.condition, Match::Keyboard(_))))
        .then_some(settings)
    } else {
        None
    };
    let config = RawConfig {
        list_layout: if root.fields.contains_key("list_layout") {
            let node = root.take("list_layout")?;
            // Serde structs also accept positional arrays. Require objects at every level.
            let mut layout = node.object()?;
            for key in ["chains", "triggers"] {
                if layout.fields.contains_key(key) {
                    let mut list = layout.take(key)?.object()?;
                    list.take("folders")?.array(|n| n.object().map(|_| ()))?;
                }
            }
            Some(node.read()?)
        } else {
            None
        },
        http: if root.fields.contains_key("http") {
            request::settings(root.take("http")?)
                .map_err(|_| ConfigError::new("http", "invalid HTTP settings"))?
        } else {
            Default::default()
        },
        keyboard_output: if root.fields.contains_key("keyboard_output") {
            let mut fields = root.take("keyboard_output")?.object()?;
            let enabled = fields.read("enabled")?;
            fields.finish(key_output::Permission { enabled })?
        } else {
            Default::default()
        },
        keyboard,
        midi: if editor || root.fields.contains_key("midi") {
            midi_settings(root.take("midi")?, editor)?
        } else {
            midi::Settings::default()
        },
        schema_version,
        obs: if editor || root.fields.contains_key("obs") {
            let obs = obs_config(root.take("obs")?)?;
            if editor && obs.password_dpapi.is_some() {
                return Err(ConfigError::new("obs.password_dpapi", "private field"));
            }
            obs
        } else {
            ObsConfig::default()
        },
        osc,
        log_mode: root.take("log_mode")?.string_enum()?,
        triggers,
        chains: root.take("chains")?.array(chain)?,
    };
    if http && config.http.private_fields() {
        return Err(ConfigError::new("http", "private field"));
    }
    if editor && !http && config.requires_http_v1() {
        return Err(ConfigError::new("http", "new editor required"));
    }
    root.finish(config)
}
