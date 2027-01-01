use super::{ConfigError, check_name};
use crate::value::{Value, ValueSource};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Output {
    Default {},
    Device { output_id: Uuid },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SendAction {
    pub(super) output: Output,
    pub(super) message: SendMessage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) hold_ms: Option<u32>,
    #[serde(flatten)]
    pub(super) values: std::collections::BTreeMap<&'static str, ValueSource>,
}
impl SendAction {
    pub fn hold_ms(&self) -> Option<u32> {
        self.hold_ms
    }
    pub fn target(&self, s: &Settings) -> Option<Uuid> {
        match self.output {
            Output::Default {} => s.default_output_id,
            Output::Device { output_id } => Some(output_id),
        }
    }
    fn fields(&self) -> impl Iterator<Item = (&'static str, i32, i32)> {
        self.message.send_fields()
    }
    pub(super) fn validate(&self, s: &Settings, p: &str, depth: usize) -> Result<(), ConfigError> {
        if !s.outputs.iter().any(|d| Some(d.id) == self.target(s)) {
            return Err(ConfigError::new(
                format!("{p}.output"),
                "Settingsで既定出力を設定するか、登録済み出力を選択してください",
            )
            .coded("validation.output"));
        }
        for (k, min, max) in self.fields() {
            match &self.values[k] {
                ValueSource::Fixed { value } if !matches!(value,Value::Int32(n) if (min..=max).contains(n)) =>
                {
                    return Err(ConfigError::new(
                        format!("{p}.{k}.value.value"),
                        format!("Int32 {min}～{max}"),
                    ));
                }
                ValueSource::LoopIndex if depth == 0 => {
                    return Err(ConfigError::new(
                        format!("{p}.{k}.source"),
                        crate::value::ResolveError::LoopScope,
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn resolve(&self, input: &[Value], index: Option<&Value>) -> Result<u32, String> {
        let mut data = [0; 3];
        for ((k, min, max), slot) in self.fields().zip(&mut data) {
            match self.values[k]
                .resolve_in(input, index)
                .map_err(|e| format!("{k}: {e}"))?
                .as_ref()
            {
                Value::Int32(n) if (min..=max).contains(n) => *slot = *n,
                _ => return Err(format!("{k}: Int32 {min}～{max} が必要です")),
            }
        }
        let [ch, a, b] = data;
        let voice = self.message.voice();
        let status = match voice {
            Voice::NoteOff => 0x80,
            Voice::NoteOn => 0x90,
            Voice::PolyPressure => 0xa0,
            Voice::ControlChange => 0xb0,
            Voice::ProgramChange => 0xc0,
            Voice::ChannelPressure => 0xd0,
            Voice::PitchBend => 0xe0,
        };
        let (a, b) = if voice == Voice::PitchBend {
            ((a + 8192) & 127, (a + 8192) >> 7)
        } else {
            (a, b)
        };
        Ok(u32::from_le_bytes([
            status | (ch - 1) as u8,
            a as u8,
            b as u8,
            0,
        ]))
    }
}

pub const LIMIT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    NoteOn,
    NoteOff,
    ControlChange,
    ProgramChange,
    PitchBend,
    PolyPressure,
    ChannelPressure,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum SendMessage {
    Single(Voice),
    Pair(PairMessage),
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PairMessage {
    NoteOnOff,
}
impl SendMessage {
    fn voice(self) -> Voice {
        match self {
            Self::Single(v) => v,
            Self::Pair(_) => Voice::NoteOn,
        }
    }
    pub(super) fn send_fields(self) -> impl Iterator<Item = (&'static str, i32, i32)> {
        self.voice().fields().iter().map(move |&(k, min, max)| {
            (
                k,
                if k == "velocity" && matches!(self, Self::Single(_)) {
                    0
                } else {
                    min
                },
                max,
            )
        })
    }
}
impl Voice {
    pub fn fields(self) -> &'static [(&'static str, i32, i32)] {
        const CH: (&str, i32, i32) = ("channel", 1, 16);
        const NOTE: (&str, i32, i32) = ("note", 0, 127);
        const PRESSURE: (&str, i32, i32) = ("pressure", 0, 127);
        match self {
            Self::NoteOn => &[CH, NOTE, ("velocity", 1, 127)],
            Self::NoteOff => &[CH, NOTE, ("release_velocity", 0, 127)],
            Self::ControlChange => &[CH, ("controller", 0, 127), ("value", 0, 127)],
            Self::ProgramChange => &[CH, ("program", 0, 127)],
            Self::PitchBend => &[CH, ("bend", -8192, 8191)],
            Self::PolyPressure => &[CH, NOTE, PRESSURE],
            Self::ChannelPressure => &[CH, PRESSURE],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Condition {
    Any,
    Exact { value: i32 },
    Range { min: i32, max: i32 },
}
impl Condition {
    pub fn accepts(self, x: i32) -> bool {
        match self {
            Self::Any => true,
            Self::Exact { value } => x == value,
            Self::Range { min, max } => (min..=max).contains(&x),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Filter {
    pub(super) input_id: Uuid,
    pub(super) message: Voice,
    pub(super) conditions: [Condition; 3],
}
impl Filter {
    pub fn key(self) -> (Uuid, Voice, u8) {
        let channel = match self.conditions[0] {
            Condition::Exact { value } => value as u8,
            _ => 0,
        };
        (self.input_id, self.message, channel)
    }
    pub fn accepts(self, args: [i32; 3]) -> bool {
        self.conditions.iter().zip(args).all(|(c, x)| c.accepts(x))
    }
}
impl Serialize for Filter {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = s.serialize_map(None)?;
        map.serialize_entry("input_id", &self.input_id)?;
        map.serialize_entry("message", &self.message)?;
        for ((name, _, _), c) in self.message.fields().iter().zip(self.conditions) {
            map.serialize_entry(name, &c)?;
        }
        map.end()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    Manual {},
    Interface {
        path: String,
    },
    Pnp {
        instance_id: String,
        container_id: Uuid,
        port_key: String,
    },
}

impl Binding {
    pub fn identifies(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Interface { path: x }, Self::Interface { path: y }) => x.eq_ignore_ascii_case(y),
            (
                Self::Pnp {
                    instance_id: x,
                    container_id: c,
                    port_key: p,
                },
                Self::Pnp {
                    instance_id: y,
                    container_id: d,
                    port_key: q,
                },
            ) => c == d && x.eq_ignore_ascii_case(y) && p.eq_ignore_ascii_case(q),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub binding: Binding,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Route {
    Off {},
    Full { output_id: Uuid },
    Filtered { output_id: Uuid },
}
impl Device {
    pub fn destination(&self) -> Option<Uuid> {
        match self.route? {
            Route::Off {} => None,
            Route::Full { output_id } | Route::Filtered { output_id } => Some(output_id),
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub enabled: bool,
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    pub default_output_id: Option<Uuid>,
}

impl Settings {
    pub fn devices(&self) -> impl Iterator<Item = (bool, &Device)> {
        self.inputs
            .iter()
            .map(|d| (true, d))
            .chain(self.outputs.iter().map(|d| (false, d)))
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let mut ids = std::collections::HashSet::new();
        for (key, list) in [("inputs", &self.inputs), ("outputs", &self.outputs)] {
            if list.len() > LIMIT {
                return Err(ConfigError::new(format!("midi.{key}"), "最大16件です"));
            }
            for (i, d) in list.iter().enumerate() {
                let p = format!("midi.{key}[{i}]");
                if (key == "outputs" && d.route.is_some())
                    || d.destination()
                        .is_some_and(|id| !self.outputs.iter().any(|o| o.id == id))
                {
                    return Err(ConfigError::new(
                        format!("{p}.route"),
                        "Pass Through の転送先には登録済みの出力を選択してください",
                    )
                    .coded("validation.route_output"));
                }
                check_name(&d.name, format!("{p}.name"))?;
                if d.id.is_nil() || !ids.insert(d.id) {
                    return Err(ConfigError::new(p, "invalid or duplicate MIDI UUID")
                        .coded("validation.midi_id"));
                }
                let valid = |s: &str| !s.trim().is_empty() && !s.contains('\0');
                match &d.binding {
                    Binding::Manual {} => continue,
                    Binding::Interface { path } if valid(path) => {}
                    Binding::Pnp {
                        instance_id,
                        container_id,
                        port_key,
                    } if valid(instance_id) && valid(port_key) && !container_id.is_nil() => {}
                    _ => {
                        return Err(
                            ConfigError::new(p, "invalid MIDI binding").coded("validation.binding")
                        );
                    }
                }
                if list[..i]
                    .iter()
                    .any(|old| old.binding.identifies(&d.binding))
                {
                    return Err(ConfigError::new(p, "同じMIDIポートが重複しています")
                        .coded("validation.duplicate_port"));
                }
            }
        }
        if self
            .default_output_id
            .is_some_and(|id| !self.outputs.iter().any(|d| d.id == id))
        {
            return Err(
                ConfigError::new("midi.default_output_id", "出力を選択してください")
                    .coded("validation.choose_output"),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RawConfig;
    use serde_json::json;
    #[test]
    fn pass_through_disk_defaults_and_strict_editor() {
        let mut c = json!(RawConfig::default());
        let input = Uuid::new_v4();
        let output = Uuid::new_v4();
        c["midi"]["inputs"] = json!([{"id":input,"name":"A","binding":{"kind":"manual"}}]);
        c["midi"]["outputs"] = json!([{"id":output,"name":"A","binding":{"kind":"manual"}}]);
        let text = c.to_string();
        let disk = RawConfig::from_json(&text).unwrap();
        assert_eq!(disk.midi.inputs[0].route, Some(Route::Off {}));
        assert!(RawConfig::from_editor(&text).is_err());
        for bad in [
            json!(null),
            json!({"mode":"off","output_id":output}),
            json!({"mode":"full"}),
            json!({"mode":"filtered","output_id":input}),
            json!({"mode":"future"}),
            json!({"mode":"filtered","output_id":output,"rewrite":1}),
        ] {
            c["midi"]["inputs"][0]["route"] = bad;
            assert!(
                RawConfig::from_json(&c.to_string())
                    .and_then(RawConfig::validate)
                    .is_err()
            );
        }
        c["midi"]["inputs"][0]["route"] = json!({"mode":"full","output_id":output});
        let text = c.to_string();
        RawConfig::from_editor(&text).unwrap().validate().unwrap();
        assert!(
            RawConfig::from_json(
                &text.replace("\"mode\":\"full\"", "\"mode\":\"off\",\"mode\":\"full\"")
            )
            .is_err()
        );
        c["midi"]["outputs"][0]["route"] = json!({"mode":"off"});
        assert!(RawConfig::from_json(&c.to_string()).is_err());
    }
    #[test]
    fn send_voice_bytes_and_strict_sources() {
        use crate::config::{Action, ValidatedConfig};
        let id = Uuid::new_v4();
        let mut cfg = json!(RawConfig::default());
        cfg["midi"]["outputs"] = json!([{"id":id,"name":"off","binding":{"kind":"manual"}}]);
        cfg["midi"]["default_output_id"] = json!(id);
        cfg["chains"] =
            json!([{"id":Uuid::new_v4(),"name":"caller","retrigger":"ignore","actions":[]}]);
        let fixed = |x: i32| json!({"source":"fixed","value":{"type":"int32","value":x}});
        for (voice, ch, values, word) in [
            (
                "note_off",
                1,
                json!({"note":fixed(60),"release_velocity":fixed(127)}),
                0x7f3c80,
            ),
            (
                "note_on",
                16,
                json!({"note":fixed(127),"velocity":fixed(0)}),
                0x7f9f,
            ),
            (
                "poly_pressure",
                1,
                json!({"note":fixed(1),"pressure":fixed(2)}),
                0x0201a0,
            ),
            (
                "control_change",
                16,
                json!({"controller":fixed(7),"value":fixed(64)}),
                0x4007bf,
            ),
            ("program_change", 1, json!({"program":fixed(127)}), 0x7fc0),
            (
                "channel_pressure",
                16,
                json!({"pressure":fixed(64)}),
                0x40df,
            ),
            ("pitch_bend", 1, json!({"bend":fixed(-8192)}), 0xe0),
            ("pitch_bend", 16, json!({"bend":fixed(0)}), 0x4000ef),
            ("pitch_bend", 1, json!({"bend":fixed(8191)}), 0x7f7fe0),
        ] {
            let mut a = values;
            a["kind"] = json!("midi");
            a["message"] = json!(voice);
            a["channel"] = fixed(ch);
            a["output"] = json!({"mode":"default"});
            cfg["chains"][0]["actions"] = json!([a]);
            let parsed = ValidatedConfig::from_json(&cfg.to_string()).unwrap();
            let Action::Midi(send) = &parsed.config().chains[0].actions[0] else {
                panic!()
            };
            assert_eq!(send.resolve(&[], None).unwrap(), word);
            assert_eq!(
                serde_json::to_value(parsed.config()).unwrap()["chains"][0]["actions"][0],
                a
            );
        }
        let reject = |cfg: &serde_json::Value| {
            assert!(ValidatedConfig::from_json(&cfg.to_string()).is_err())
        };
        let mut pair = cfg.clone();
        for (ms, ch, n, v, word) in [
            (0, 1, 0, 1, 0x010090),
            (1, 16, 127, 127, 0x7f7f9f),
            (250, 1, 60, 64, 0x403c90),
            (86_400_000, 1, 60, 1, 0x013c90),
        ] {
            let output = if ms == 1 {
                json!({"mode":"device","output_id":id})
            } else {
                json!({"mode":"default"})
            };
            let a = json!({"kind":"midi","message":"note_on_off","output":output,"hold_ms":ms,"channel":fixed(ch),"note":fixed(n),"velocity":fixed(v)});
            pair["chains"][0]["actions"] = json!([a]);
            let parsed = ValidatedConfig::from_json(&pair.to_string()).unwrap();
            let Action::Midi(send) = &parsed.config().chains[0].actions[0] else {
                panic!()
            };
            assert_eq!(send.resolve(&[], None), Ok(word));
            assert_eq!(send.hold_ms(), Some(ms));
            assert_eq!(json!(parsed.config())["chains"][0]["actions"][0], a);
        }
        for (field, x) in [
            ("channel", fixed(0)),
            ("channel", fixed(17)),
            ("note", fixed(-1)),
            ("note", fixed(128)),
            ("velocity", fixed(0)),
            ("velocity", fixed(128)),
            ("release_velocity", fixed(0)),
            ("hold_ms", json!(-1)),
            ("hold_ms", json!(86400001)),
            ("hold_ms", json!(1.5)),
            ("hold_ms", fixed(1)),
            ("hold_ms", json!("0")),
        ] {
            let mut bad = pair.clone();
            bad["chains"][0]["actions"][0][field] = x;
            reject(&bad);
        }
        let text = pair.to_string();
        for replacement in ["", "\"hold_ms\":1,\"hold_ms\":0,"] {
            assert!(
                ValidatedConfig::from_json(&text.replace("\"hold_ms\":86400000,", replacement))
                    .is_err()
            );
        }
        for (k, v) in [
            ("bend", fixed(8192)),
            ("bend", fixed(-8193)),
            ("channel", fixed(0)),
            ("channel", fixed(17)),
            ("note", fixed(0)),
            ("bend", json!({"source":"loop_index"})),
            (
                "bend",
                json!({"source":"fixed","value":{"type":"float32","value":1}}),
            ),
            ("output", json!({"mode":"default","output_id":id})),
            (
                "output",
                json!({"mode":"device","output_id":Uuid::new_v4()}),
            ),
        ] {
            let mut bad = cfg.clone();
            bad["chains"][0]["actions"][0][k] = v;
            reject(&bad);
        }
        cfg["midi"]["default_output_id"] = json!(null);
        reject(&cfg);
        cfg["chains"][0]["actions"][0]["output"] = json!({"mode":"device","output_id":id});
        cfg["chains"][0]["actions"][0]["bend"] = json!({"source":"loop_index"});
        let callee = cfg["chains"][0]["id"].clone();
        cfg["chains"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"outer","retrigger":"ignore","actions":[{"kind":"loop","count":fixed(2),"actions":[{"kind":"call_chain","chain_id":callee}]}]}));
        reject(&cfg);
    }
    #[test]
    fn legacy_disk_and_strict_editor() {
        let mut legacy = serde_json::to_value(RawConfig::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("midi");
        let text = legacy.to_string();
        assert_eq!(
            RawConfig::from_json(&text).unwrap().midi,
            Settings::default()
        );
        assert!(RawConfig::from_editor(&text).is_err());
        let mut s = Settings::default();
        for _ in 0..16 {
            for list in [&mut s.inputs, &mut s.outputs] {
                list.push(Device {
                    route: None,
                    id: Uuid::new_v4(),
                    name: "offline".into(),
                    binding: Binding::Manual {},
                });
            }
        }
        for d in &mut s.inputs {
            d.route = Some(Route::Off {});
        }
        s.default_output_id = Some(s.outputs[0].id);
        s.validate().unwrap();
        let mut item = s.inputs[0].clone();
        item.id = Uuid::new_v4();
        s.inputs.push(item.clone());
        assert!(s.validate().is_err());
        s.inputs.pop();
        s.outputs.push(item);
        assert!(s.validate().is_err());
        s.outputs.pop();
        legacy["midi"] = serde_json::to_value(&s).unwrap();
        let text = legacy.to_string();
        assert_eq!(RawConfig::from_editor(&text).unwrap().midi, s);
        for bad in ["\"route\":{},", "\"name\":\"dup\","] {
            assert!(
                RawConfig::from_json(&text.replacen("\"name\":", &format!("{bad}\"name\":"), 1))
                    .is_err()
            );
        }
        s.default_output_id = Some(s.inputs[0].id);
        assert!(s.validate().is_err());
        s.default_output_id = None;
        s.outputs[0].id = s.inputs[0].id;
        assert!(s.validate().is_err());
    }
}
