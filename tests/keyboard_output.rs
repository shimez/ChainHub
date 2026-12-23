use chainhub::config::{RawConfig, ValidatedConfig};
use serde_json::json;

#[test]
fn keyboard_strict_operations_and_shape() {
    let mut cfg = json!(RawConfig::default());
    cfg["chains"] = json!([{"name":"ops","id":uuid::Uuid::new_v4(),"retrigger":"restart","actions":[
        {"kind":"keyboard","message":"key_down","usage":4,"modifiers":255},
        {"kind":"keyboard","message":"key_up","usage":4},
        {"kind":"keyboard","message":"key_down_up","usage":104,"modifiers":0,"hold_ms":86400000},
        {"kind":"keyboard","message":"consumer","usage":233},
        {"kind":"keyboard","message":"release_all"}
    ]}]);
    let text = cfg.to_string();
    let parsed = ValidatedConfig::from_json(&text).unwrap();
    assert_eq!(json!(parsed.config()), cfg);
    for bad in [
        "-1",
        "-0",
        "1.5",
        "1e1",
        "86400001",
        "null",
        "true",
        "\"33\"",
        "0,\"hold_ms\":0",
    ] {
        assert!(
            ValidatedConfig::from_json(&text.replace("86400000", bad)).is_err(),
            "{bad}"
        );
    }
    for (from, to) in [
        ("\"usage\":4", "\"usage\":69"),
        ("\"usage\":233", "\"usage\":4"),
        ("\"modifiers\":255", "\"modifiers\":256"),
        ("\"usage\":4", "\"usage\":15"),
        (
            "\"message\":\"key_up\"",
            "\"message\":\"key_up\",\"modifiers\":0",
        ),
        (
            "\"message\":\"release_all\"",
            "\"message\":\"release_all\",\"usage\":4",
        ),
        (
            "\"message\":\"consumer\"",
            "\"message\":\"consumer\",\"hold_ms\":1",
        ),
        ("\"modifiers\":0,", ""),
        ("\"usage\":104", "\"usage\":104,\"x\":null"),
    ] {
        let bad = text.replace(from, to);
        assert_ne!(bad, text);
        assert!(ValidatedConfig::from_json(&bad).is_err(), "{bad}");
    }
}
