use super::*;
use serde::{
    Deserialize, Serialize,
    de::{Deserializer, SeqAccess, Visitor},
};
use serde_json::{Value, value::RawValue};

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "category", rename_all = "snake_case", deny_unknown_fields)]
pub enum List {
    Scenes {},
    Groups {},
    Audio {},
    Media {},
    SceneItems { container: String },
    GroupItems { container: String },
}

impl List {
    pub fn container(&self) -> Option<&str> {
        match self {
            Self::SceneItems { container } | Self::GroupItems { container } => Some(container),
            _ => None,
        }
    }
    pub(super) fn request(&self) -> &'static str {
        match self {
            Self::Scenes {} => "GetSceneList",
            Self::Groups {} => "GetGroupList",
            Self::Audio {} | Self::Media {} => "GetInputList",
            Self::SceneItems { .. } => "GetSceneItemList",
            Self::GroupItems { .. } => "GetGroupSceneItemList",
        }
    }
    pub(super) fn parse(&self, data: &RawValue) -> Result<CandidateBatch, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Arrays<'a> {
            #[serde(borrow)]
            scenes: Option<&'a RawValue>,
            groups: Option<&'a RawValue>,
            inputs: Option<&'a RawValue>,
            scene_items: Option<&'a RawValue>,
        }
        let arrays: Arrays = serde_json::from_str(data.get()).map_err(|_| Failure::Malformed)?;
        let array = match self {
            Self::Scenes {} => arrays.scenes,
            Self::Groups {} => arrays.groups,
            Self::Audio {} | Self::Media {} => arrays.inputs,
            _ => arrays.scene_items,
        }
        .ok_or(Failure::Malformed)?;
        serde_json::Deserializer::from_str(array.get())
            .deserialize_seq(self)
            .map_err(|_| Failure::Malformed)
    }
}

#[derive(Serialize)]
pub struct Candidate {
    pub name: String,
    pub id: Option<u64>,
}
pub struct CandidateBatch {
    pub items: Vec<Candidate>,
    pub truncated: bool,
    pub unavailable: bool,
    pub stale_at: Instant,
}

// Filter before applying the per-category limit. Keep only the current
// element and the projected names/IDs, never the peer's arbitrary metadata.
impl<'de> Visitor<'de> for &List {
    type Value = CandidateBatch;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a candidate array")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = Vec::new();
        let mut truncated = false;
        let mut caps = false;
        while let Some(v) = seq.next_element::<Value>()? {
            let mut id = None;
            let name = match self {
                List::Scenes {} => v["sceneName"].as_str(),
                List::Groups {} => v.as_str(),
                List::Audio {} => {
                    let Some(bits) = v["inputKindCaps"].as_u64() else {
                        truncated = true;
                        continue;
                    };
                    caps = true;
                    if bits & 2 == 0 {
                        continue;
                    }
                    v["inputName"].as_str()
                }
                List::Media {} => {
                    match v
                        .get("unversionedInputKind")
                        .unwrap_or(&v["inputKind"])
                        .as_str()
                    {
                        Some("ffmpeg_source" | "vlc_source") => v["inputName"].as_str(),
                        Some(kind) if !kind.is_empty() => continue,
                        _ => None,
                    }
                }
                _ => {
                    id = v["sceneItemId"]
                        .as_u64()
                        .filter(|n| *n <= 9_007_199_254_740_991);
                    id.and_then(|_| v["sourceName"].as_str())
                }
            };
            if let Some(name) = name.filter(|s| !s.is_empty() && !s.contains('\0'))
                && items.len() < 500
            {
                items.push(Candidate {
                    name: name.into(),
                    id,
                });
            } else {
                truncated = true
            }
        }
        Ok(CandidateBatch {
            items,
            truncated,
            unavailable: matches!(self, List::Audio {}) && !caps && truncated,
            stale_at: Instant::now() + Duration::from_secs(60),
        })
    }
}
