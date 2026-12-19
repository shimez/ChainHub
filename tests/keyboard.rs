use chainhub::config::{RawConfig, ValidatedConfig};
use serde_json::{Value, json};
use uuid::Uuid;

fn fixture() -> Value {
    let mut raw = json!(RawConfig::default());
    let root = Uuid::new_v4();
    raw["keyboard"] = json!({"enabled":false});
    raw["chains"] = json!([{"id":root,"name":"test","retrigger":"ignore","actions":[]}]);
    raw["triggers"] = json!([{"id":Uuid::new_v4(),"name":"one","enabled":true,"chain_id":root,
        "match":{"mode":"keyboard","key":"K","modifiers":["shift","ctrl"]}}]);
    raw
}
fn parse(raw: &Value) -> Result<ValidatedConfig, chainhub::config::ConfigError> {
    ValidatedConfig::from_json(&raw.to_string())
}
#[test]
fn keyboard_canonical_disk_and_strict_model() {
    let mut raw = fixture();
    let cfg = parse(&raw).unwrap();
    let disk: Value = serde_json::from_str(&cfg.to_json().unwrap()).unwrap();
    assert_eq!(
        disk["triggers"][0]["match"]["modifiers"],
        json!(["ctrl", "shift"])
    );
    assert_eq!(disk["keyboard"]["enabled"], false);
    assert!(cfg.candidate_indices("/").is_empty());
    for bad in [
        json!({"key":"A","modifiers":["ctrl","ctrl"]}),
        json!({"key":"K","modifiers":["win"]}),
        json!({"key":"K","modifiers":[],"address":"/"}),
        json!({"key":"K"}),
        json!({"key":"K","modifiers":null}),
    ] {
        let mut item = bad;
        item["mode"] = json!("keyboard");
        raw["triggers"][0]["match"] = item;
        assert!(parse(&raw).is_err());
    }
    let mut raw = fixture();
    raw.as_object_mut().unwrap().remove("keyboard");
    assert!(parse(&raw).is_err());
    raw["triggers"] = json!([]);
    let old = parse(&raw).unwrap().to_json().unwrap();
    assert!(!old.contains("keyboard"));
    raw["keyboard"] = json!({"enabled":false});
    assert_eq!(parse(&raw).unwrap().to_json().unwrap(), old);
    raw["keyboard"] = json!({"enabled":true});
    assert!(parse(&raw).unwrap().config().keyboard.unwrap().enabled);
}
#[test]
fn keyboard_duplicates_across_chains_even_when_off() {
    let mut raw = fixture();
    let id = Uuid::new_v4();
    raw["chains"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":id,"name":"other","retrigger":"restart","actions":[]}));
    raw["triggers"].as_array_mut().unwrap().push(
        json!({"id":Uuid::new_v4(),"name":"two","enabled":true,"chain_id":id,
        "match":{"mode":"keyboard","key":"K","modifiers":["ctrl","shift"]}}),
    );
    for enabled in [false, true] {
        raw["keyboard"]["enabled"] = json!(enabled);
        raw["triggers"][1]["enabled"] = json!(false);
        parse(&raw).unwrap();
        raw["triggers"][1]["enabled"] = json!(true);
        assert_eq!(parse(&raw).unwrap_err().related_triggers.len(), 2);
    }
}
