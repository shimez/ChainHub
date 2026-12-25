use super::*;
use crate::obs::{Connection, Media, Operation, Output, Protected};
use std::net::SocketAddrV4;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ObsConfig {
    pub enabled: bool,
    pub ip: Ipv4Addr,
    pub port: NonZeroU16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_dpapi: Option<Protected>,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ip: Ipv4Addr::LOCALHOST,
            port: NonZeroU16::new(4455).unwrap(),
            password_dpapi: None,
        }
    }
}

impl ObsConfig {
    pub fn endpoint(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.ip, self.port.get())
    }
    pub fn connection(&self) -> Option<Connection> {
        self.enabled.then(|| Connection {
            endpoint: self.endpoint(),
            password: self.password_dpapi.clone(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Container {
    Scene,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Volume {
    Absolute,
    Relative,
}

impl Volume {
    pub(super) fn target(self) -> crate::value::Target {
        match self {
            Self::Absolute => crate::value::Target::Absolute,
            Self::Relative => crate::value::Target::Relative,
        }
    }
}

// Retain the fixed String envelope on disk without an executable value source.
#[derive(Debug, Clone, PartialEq)]
pub struct FixedName(String);
impl FixedName {
    pub(super) fn new(value: Value) -> Result<Self, &'static str> {
        match value {
            Value::String(s) if !s.is_empty() && !s.contains('\0') => Ok(Self(s)),
            _ => Err("expected a nonempty String without NUL"),
        }
    }
}
impl Serialize for FixedName {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ValueSource::Fixed {
            value: Value::String(self.0.clone()),
        }
        .serialize(s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Visibility {
    Set { enabled: ValueSource },
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum ObsAction {
    SetCurrentProgramScene {
        scene_name: FixedName,
    },
    SetSceneItemVisibility {
        container_type: Container,
        scene_name: String,
        scene_item_id: u64,
        #[serde(flatten)]
        visibility: Visibility,
    },
    SetInputMute {
        input_name: FixedName,
        muted: ValueSource,
    },
    ToggleInputMute {
        input_name: FixedName,
    },
    SetInputVolume {
        input_name: FixedName,
        mode: Volume,
        volume_db: ValueSource,
    },
    TriggerMediaInputAction {
        input_name: FixedName,
        media_action: Media,
    },
    #[serde(untagged)]
    Output {
        operation: Output,
    },
}

fn boolean(value: &Value) -> Result<bool, &'static str> {
    match value {
        Value::Bool(b) => Ok(*b),
        _ => Err("expected Bool"),
    }
}
fn volume(value: &Value, mode: Volume) -> Result<f64, &'static str> {
    let Value::Float32(db) = value else {
        return Err("expected Float32");
    };
    mode.target().check(value)?;
    Ok(db.get().into())
}

impl ObsAction {
    pub fn read_label(&self) -> Option<&'static str> {
        match self {
            Self::SetSceneItemVisibility {
                visibility: Visibility::Toggle,
                ..
            } => Some("GetSceneItemEnabled"),
            Self::SetInputVolume {
                mode: Volume::Relative,
                ..
            } => Some("GetInputVolume"),
            _ => None,
        }
    }
    pub(super) fn validate(&self, path: &str) -> Result<(), ConfigError> {
        let check = |field: &str,
                     source: &ValueSource,
                     rule: &dyn Fn(&Value) -> Result<(), &'static str>| {
            match source {
                ValueSource::InputArgument { .. } => Ok(()),
                ValueSource::LoopIndex => Err(ConfigError::new(
                    format!("{path}.{field}.source"),
                    "Loop Index unavailable for OBS",
                )
                .coded("validation.obs_index")),
                ValueSource::Fixed { value } => {
                    rule(value).map_err(|e| ConfigError::new(format!("{path}.{field}.value"), e))
                }
            }
        };
        match self {
            Self::SetSceneItemVisibility {
                scene_name,
                scene_item_id,
                visibility,
                ..
            } => {
                if scene_name.is_empty() || scene_name.contains('\0') {
                    return Err(ConfigError::new(
                        format!("{path}.scene_name"),
                        "invalid container name",
                    )
                    .coded("validation.container"));
                }
                if *scene_item_id > 9_007_199_254_740_991 {
                    return Err(ConfigError::new(
                        format!("{path}.scene_item_id"),
                        "unsafe integer",
                    )
                    .coded("validation.unsafe_integer"));
                }
                if let Visibility::Set { enabled } = visibility {
                    check("enabled", enabled, &|v| boolean(v).map(drop))?;
                }
                Ok(())
            }
            Self::SetInputMute { muted, .. } => check("muted", muted, &|v| boolean(v).map(drop)),
            Self::SetInputVolume {
                mode, volume_db, ..
            } => check("volume_db", volume_db, &|v| volume(v, *mode).map(drop)),
            Self::SetCurrentProgramScene { .. }
            | Self::ToggleInputMute { .. }
            | Self::TriggerMediaInputAction { .. }
            | Self::Output { .. } => Ok(()),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::SetCurrentProgramScene { .. } => "SetCurrentProgramScene",
            Self::SetSceneItemVisibility { .. } => "SetSceneItemEnabled",
            Self::SetInputMute { .. } => "SetInputMute",
            Self::ToggleInputMute { .. } => "ToggleInputMute",
            Self::SetInputVolume { .. } => "SetInputVolume",
            Self::TriggerMediaInputAction { .. } => "TriggerMediaInputAction",
            Self::Output { operation } => operation.request(),
        }
    }

    pub fn resolve(&self, input: &[Value]) -> Result<Operation, String> {
        fn read<'a>(
            source: &'a ValueSource,
            input: &'a [Value],
        ) -> Result<std::borrow::Cow<'a, Value>, String> {
            source.resolve(input).map_err(|e| e.to_string())
        }
        Ok(match self {
            Self::SetCurrentProgramScene { scene_name } => Operation::Program(scene_name.0.clone()),
            Self::SetSceneItemVisibility {
                scene_name,
                scene_item_id,
                visibility,
                ..
            } => match visibility {
                Visibility::Toggle => Operation::ToggleItem {
                    container: scene_name.clone(),
                    id: *scene_item_id,
                },
                Visibility::Set { enabled } => Operation::Item {
                    container: scene_name.clone(),
                    id: *scene_item_id,
                    enabled: boolean(read(enabled, input)?.as_ref())?,
                },
            },
            Self::SetInputMute { input_name, muted } => {
                Operation::Mute(input_name.0.clone(), boolean(read(muted, input)?.as_ref())?)
            }
            Self::ToggleInputMute { input_name } => Operation::ToggleMute(input_name.0.clone()),
            Self::SetInputVolume {
                input_name,
                mode,
                volume_db,
            } => {
                let target = input_name.0.clone();
                let db = volume(read(volume_db, input)?.as_ref(), *mode)?;
                match mode {
                    Volume::Absolute => Operation::Volume(target, db),
                    Volume::Relative => Operation::AdjustVolume(target, db),
                }
            }
            Self::TriggerMediaInputAction {
                input_name,
                media_action,
            } => Operation::Media(input_name.0.clone(), *media_action),
            Self::Output { operation } => Operation::Output(*operation),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    #[test]
    fn disabled_configuration_still_enforces_obs_shapes_and_bounds() {
        let mut cfg = json!(RawConfig::default());
        cfg["chains"] =
            json!([{"name":"obs","id":Uuid::new_v4(),"retrigger":"ignore","actions":[]}]);
        let parse = |action: Json| {
            let mut raw = cfg.clone();
            raw["chains"][0]["actions"] = json!([action]);
            ValidatedConfig::from_json(&raw.to_string())
        };
        let name = json!({"source":"fixed","value":{"type":"string","value":"Mic"}});
        for (mode, lo, hi) in [("absolute", -100, 26), ("relative", -126, 126)] {
            let action = |value: Json| json!({"kind":"obs","operation":"set_input_volume","input_name":name,"mode":mode,"volume_db":value});
            for n in [lo - 1, lo, hi, hi + 1] {
                let fixed = json!({"source":"fixed","value":{"type":"float32","value":n}});
                assert_eq!(parse(action(fixed)).is_ok(), (lo..=hi).contains(&n));
            }
            for source in [
                json!({"source":"fixed","value":{"type":"int32","value":0}}),
                json!({"source":"input_argument","index":0}),
                json!({"source":"loop_index"}),
            ] {
                assert!(parse(action(source)).is_err());
            }
            let valid = action(json!({"source":"fixed","value":{"type":"float32","value":1.25}}));
            let disk = parse(valid).unwrap().to_json().unwrap();
            assert!(ValidatedConfig::from_json(&disk.replace("1.25", "1e80")).is_err());
        }
        let item = json!({"kind":"obs","operation":"set_scene_item_visibility","container_type":"scene","scene_name":"A","scene_item_id":9007199254740991u64,"mode":"toggle"});
        let disk = parse(item.clone()).unwrap().to_json().unwrap();
        for invalid in ["9007199254740992", "-1", "1.0", "1e2", "null"] {
            assert!(
                ValidatedConfig::from_json(&disk.replace("9007199254740991", invalid)).is_err()
            );
        }
        for (key, value) in [
            ("scene_name", json!("")),
            ("scene_name", json!("X\0Y")),
            ("scene_name", name.clone()),
            ("enabled", json!(true)),
            ("delayMs", json!(1)),
            ("container_type", json!("source")),
            ("mode", json!("set")),
        ] {
            let mut bad = item.clone();
            bad[key] = value;
            assert!(parse(bad).is_err());
        }
        let muted = json!({"kind":"obs","operation":"set_input_mute","input_name":name,"muted":{"source":"loop_index"}});
        assert!(parse(json!({"kind":"loop","count":{"source":"fixed","value":{"type":"int32","value":1}},"actions":[muted]})).is_err());
        let mut bad = cfg.clone();
        for (field, value) in [
            ("password", json!("x")),
            ("password_dpapi", Json::Null),
            ("enabled", json!(1)),
            ("ip", json!("localhost")),
            ("ip", json!("::1")),
            ("ip", json!("224.0.0.1")),
            ("port", json!(0)),
            ("port", json!(65536)),
        ] {
            bad["obs"] = cfg["obs"].clone();
            bad["obs"][field] = value;
            assert!(ValidatedConfig::from_json(&bad.to_string()).is_err());
        }
        assert!(
            ValidatedConfig::from_json(
                &disk.replace("\"enabled\": false", "\"enabled\": false,\"enabled\":true")
            )
            .is_err()
        );
        assert!(parse(json!({"kind":"obs","operation":"get_version"})).is_err());
    }
}
