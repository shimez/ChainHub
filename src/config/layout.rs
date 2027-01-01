use super::*;

// Missing and explicit null are different on the wire.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<List>, D::Error> {
    List::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    chains: Option<List>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    triggers: Option<List>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    folders: Vec<Folder>,
    unfiled: Vec<Uuid>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Folder {
    id: Uuid,
    name: String,
    items: Vec<Uuid>,
}

fn space(c: char) -> bool {
    c == '\u{feff}' || c.is_whitespace() && c != '\u{85}'
}
impl Layout {
    fn ids(raw: &RawConfig) -> [Vec<Uuid>; 2] {
        [
            raw.chains.iter().map(|x| x.id.0).collect(),
            raw.triggers.iter().map(|x| x.id.0).collect(),
        ]
    }
    pub(super) fn check(&self, raw: &RawConfig) -> Result<(), ConfigError> {
        let ids = Self::ids(raw);
        let all: HashSet<_> = ids.iter().flatten().copied().collect();
        for ((key, list), order) in [("chains", &self.chains), ("triggers", &self.triggers)]
            .into_iter()
            .zip(ids)
        {
            let Some(list) = list else { continue };
            let path = format!("list_layout.{key}");
            let mut left: HashSet<_> = order.into_iter().collect();
            let mut folders = HashSet::new();
            let mut names = HashSet::new();
            for (i, f) in list.folders.iter().enumerate() {
                let p = format!("{path}.folders[{i}]");
                if f.id.is_nil() || all.contains(&f.id) || !folders.insert(f.id) {
                    return Err(
                        ConfigError::new(format!("{p}.id"), "invalid folder ID").coded("layout.id")
                    );
                }
                if f.name.is_empty()
                    || f.name.chars().count() > 64
                    || f.name.trim_matches(space) != f.name
                    || f.name.chars().any(char::is_control)
                {
                    return Err(ConfigError::new(format!("{p}.name"), "invalid folder name")
                        .coded("layout.invalid"));
                }
                if !names.insert(&f.name) {
                    return Err(
                        ConfigError::new(format!("{p}.name"), "duplicate folder name")
                            .coded("layout.duplicate"),
                    );
                }
                check_items(&mut left, &f.items, &format!("{p}.items"))?;
            }
            check_items(&mut left, &list.unfiled, &format!("{path}.unfiled"))?;
            if !left.is_empty() {
                return Err(ConfigError::new(path, "missing item").coded("layout.missing"));
            }
        }
        Ok(())
    }
}
fn check_items(left: &mut HashSet<Uuid>, items: &[Uuid], path: &str) -> Result<(), ConfigError> {
    for (i, id) in items.iter().enumerate() {
        if !left.remove(id) {
            return Err(
                ConfigError::new(format!("{path}[{i}]"), "unknown or duplicate item")
                    .coded("layout.item"),
            );
        }
    }
    Ok(())
}
impl RawConfig {
    pub(super) fn remove_layout_chain(&mut self, id: ChainId) {
        if let Some(list) = self.list_layout.as_mut().and_then(|l| l.chains.as_mut()) {
            list.unfiled.retain(|x| *x != id.0);
            for folder in &mut list.folders {
                folder.items.retain(|x| *x != id.0);
            }
            self.normalize_layout();
        }
    }
    pub fn normalize_layout(&mut self) {
        if self.list_layout.is_none() {
            return;
        }
        let ids = Layout::ids(self);
        if let Some(l) = &mut self.list_layout {
            for (slot, order) in [&mut l.chains, &mut l.triggers].into_iter().zip(ids) {
                if slot
                    .as_ref()
                    .is_some_and(|v| v.folders.is_empty() && v.unfiled == order)
                {
                    *slot = None
                }
            }
            if l.chains.is_none() && l.triggers.is_none() {
                self.list_layout = None
            }
        }
    }
    pub fn folder_ids(&self) -> [Vec<Uuid>; 2] {
        let Some(l) = &self.list_layout else {
            return Default::default();
        };
        [&l.chains, &l.triggers].map(|s| {
            s.iter()
                .flat_map(|x| x.folders.iter().map(|f| f.id))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn layout_partition_and_execution() {
        let mut c = RawConfig {
            chains: vec![Chain::new("A".into()), Chain::new("A".into())],
            ..Default::default()
        };
        let a = c.chains[0].id;
        let b = c.chains[1].id;
        c.triggers = vec![
            Trigger::new("T".into(), "/a".into(), a),
            Trigger::new("V".into(), "/b".into(), b),
        ];
        let (t, u) = (c.triggers[0].id, c.triggers[1].id);
        let before = c.clone().validate().unwrap();
        let id = Uuid::new_v4();
        let mut wire = json!(c);
        wire["list_layout"] = json!({"chains":{"folders":[{"id":id,"name":"A","items":[b]}],"unfiled":[a]},"triggers":{"folders":[],"unfiled":[u,t]}});
        let parse = |v: &serde_json::Value| ValidatedConfig::from_json(&v.to_string());
        let after = parse(&wire).unwrap();
        for addr in ["/a", "/b"] {
            assert_eq!(
                before.match_message(addr, &[]),
                after.match_message(addr, &[])
            );
            assert_eq!(
                before.candidate_indices(addr),
                after.candidate_indices(addr)
            );
        }
        assert_eq!(before.config().chains, after.config().chains);
        assert_eq!(before.config().triggers, after.config().triggers);
        for bad in [
            json!([b]),
            json!([]),
            json!([t]),
            json!([Uuid::new_v4()]),
            json!([a, a]),
            json!(null),
        ] {
            let mut v = wire.clone();
            v["list_layout"]["chains"]["unfiled"] = bad;
            assert!(parse(&v).is_err());
        }
        for bad in [json!(a), json!(t), json!(Uuid::nil())] {
            let mut v = wire.clone();
            v["list_layout"]["chains"]["folders"][0]["id"] = bad;
            assert!(parse(&v).is_err());
        }
        let mut v = wire.clone();
        v["list_layout"]["chains"]["folders"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"B","id":id,"items":[]}));
        assert!(parse(&v).is_err());
        for bad in [
            json!(null),
            json!([[], []]),
            json!({"chains":[[],[]]}),
            json!({"triggers":{"folders":[],"unfiled":[],"extra":true}}),
        ] {
            v["list_layout"] = bad;
            assert!(parse(&v).is_err());
        }
        let mut retained = after.config().clone();
        assert!(retained.remove_chain(a).is_err());
        assert_eq!(&retained, after.config());
        retained.normalize_layout();
        assert_eq!(&retained, after.config());
    }
    #[test]
    fn layout_contract() {
        let mut c = RawConfig::default();
        let a = Uuid::new_v4();
        let folder = |name: String| json!({"id":Uuid::new_v4(),"name":name,"items":[]});
        let list = |names: Vec<&str>| json!({"folders":names.into_iter().map(|x|folder(x.into())).collect::<Vec<_>>(),"unfiled":[]});
        let good = list(vec!["A", "a", "Ａ", "é", "e\u{301}", &"😀".repeat(64)]);
        c.list_layout =
            Some(serde_json::from_value(json!({"chains":good,"triggers":good})).unwrap());
        c.clone().validate().unwrap();
        c.normalize_layout();
        assert!(c.list_layout.is_some());
        for n in [
            "",
            " ",
            " a",
            "a\u{feff}",
            "\u{85}",
            "x\ny",
            &"😀".repeat(65),
            "a",
        ] {
            c.list_layout =
                Some(serde_json::from_value(json!({"chains":list(vec!["a",n])})).unwrap());
            assert!(c.clone().validate().is_err());
        }
        for x in [
            json!({"chains":null}),
            json!({"chains":{"folders":[]}}),
            json!({"other":[]}),
        ] {
            assert!(serde_json::from_value::<Layout>(x).is_err());
        }
        assert!(
            serde_json::from_str::<Layout>(
                r#"{"chains":{"folders":[],"unfiled":[],"unfiled":[]}}"#
            )
            .is_err()
        );
        c.list_layout = Some(serde_json::from_value(json!({"chains":list(vec![])})).unwrap());
        c.normalize_layout();
        assert!(c.list_layout.is_none());
        let mut left = HashSet::from([a]);
        assert!(check_items(&mut left, &[a, a], "test").is_err());
    }
}
