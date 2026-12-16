use super::{ConfigError, check_name};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
                check_name(&d.name, format!("{p}.name"))?;
                if d.id.is_nil() || !ids.insert(d.id) {
                    return Err(ConfigError::new(p, "invalid or duplicate MIDI UUID"));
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
                    _ => return Err(ConfigError::new(p, "invalid MIDI binding")),
                }
                if list[..i]
                    .iter()
                    .any(|old| old.binding.identifies(&d.binding))
                {
                    return Err(ConfigError::new(p, "同じMIDIポートが重複しています"));
                }
            }
        }
        if self
            .default_output_id
            .is_some_and(|id| !self.outputs.iter().any(|d| d.id == id))
        {
            return Err(ConfigError::new(
                "midi.default_output_id",
                "出力を選択してください",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RawConfig;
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
                    id: Uuid::new_v4(),
                    name: "offline".into(),
                    binding: Binding::Manual {},
                });
            }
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
