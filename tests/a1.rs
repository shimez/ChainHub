use chainhub::{
    config::*,
    value::{FiniteF32, ResolveError, Value, ValueSource},
};
use serde_json::{Value as Json, json};
use std::num::NonZeroUsize;

// Use the actual approved examples, not a second hand-maintained schema fixture.
fn example(index: usize) -> &'static str {
    include_str!("../docs/phase1-technical-design.md")
        .split("```json")
        .nth(index + 1)
        .unwrap()
        .split("```")
        .next()
        .unwrap()
}

fn edit() -> Json {
    serde_json::from_str(example(1)).unwrap()
}

fn rejected(input: &str, path: &str) -> ConfigError {
    let err = ValidatedConfig::from_json(input).unwrap_err();
    assert_eq!(err.path, path, "{err}");
    err
}

#[test]
fn v01_approved_examples_round_trip() {
    for i in 0..2 {
        let cfg = ValidatedConfig::from_json(example(i)).unwrap();
        let copy = ValidatedConfig::from_json(&cfg.to_json().unwrap()).unwrap();
        assert_eq!(cfg.config(), copy.config());
        if i == 0 {
            assert_eq!(cfg.config(), &RawConfig::default());
        }
    }
}

#[test]
fn v01_all_value_types_round_trip() {
    let mut fixture = edit();
    fixture["triggers"][0]["match"]["arguments"] = json!([
        {"type":"int32","value":-123},
        {"type":"float32","value":1.25},
        {"type":"float32","value":-0.0},
        {"type":"string","value":"演出開始"},
        {"type":"bool","value":true},
        {"type":"bool","value":false}
    ]);
    let expected = [
        Value::Int32(-123),
        Value::Float32(FiniteF32::new(1.25).unwrap()),
        Value::Float32(FiniteF32::new(-0.0).unwrap()),
        Value::String("演出開始".into()),
        Value::Bool(true),
        Value::Bool(false),
    ];
    let loaded = ValidatedConfig::from_json(&fixture.to_string()).unwrap();
    let reloaded = ValidatedConfig::from_json(&loaded.to_json().unwrap()).unwrap();
    for config in [&loaded, &reloaded] {
        let Match::Exact { arguments, .. } = &config.config().triggers[0].condition else {
            panic!("expected Exact Match");
        };
        assert_eq!(arguments, &expected);
        let Value::Float32(zero) = arguments[2] else {
            panic!("expected Float32");
        };
        assert!(zero.get().is_sign_negative());
    }
}

#[test]
fn v02_float_duplicate_rules_agree_with_matching() {
    let mut fixture = edit();
    let exact = |tag, value| json!({"mode":"exact","address":"/start","arguments":[{"type":tag,"value":value}]});
    fixture["triggers"][0]["match"] = exact("float32", json!(0.0));
    fixture["triggers"][1]["match"] = exact("float32", json!(-0.0));
    let raw = RawConfig::from_json(&fixture.to_string()).unwrap();
    let ids = [raw.triggers[0].id(), raw.triggers[1].id()];
    let error = raw.validate().unwrap_err();
    assert_eq!(error.path, "triggers[1].match");
    assert_eq!(error.related_triggers, ids);

    fixture["triggers"][1]["enabled"] = json!(false);
    let config = ValidatedConfig::from_json(&fixture.to_string()).unwrap();
    let float = |n| Value::Float32(FiniteF32::new(n).unwrap());
    assert_eq!(
        config.match_message("/start", &[float(-0.0)]).triggers,
        [ids[0]]
    );

    fixture["triggers"][1]["enabled"] = json!(true);
    fixture["triggers"][0]["match"] = exact("float32", json!(1.0));
    fixture["triggers"][1]["match"] = exact("int32", json!(1));
    let config = ValidatedConfig::from_json(&fixture.to_string()).unwrap();
    assert_eq!(
        config.match_message("/start", &[float(1.0)]).triggers,
        [ids[0]]
    );
    assert_eq!(
        config.match_message("/start", &[Value::Int32(1)]).triggers,
        [ids[1]]
    );
}

// Mutate each object and required field in the examples, including nested variants.
fn object_paths(v: &Json, path: &str, paths: &mut Vec<String>) {
    match v {
        Json::Object(o) => {
            paths.push(path.to_owned());
            for (key, value) in o {
                object_paths(value, &format!("{path}/{key}"), paths)
            }
        }
        Json::Array(a) => {
            for (i, value) in a.iter().enumerate() {
                object_paths(value, &format!("{path}/{i}"), paths)
            }
        }
        _ => {}
    }
}
#[test]
fn v01_strict_objects_keys_and_types() {
    let fixture = edit();
    let mut paths = vec![];
    object_paths(&fixture, "", &mut paths);
    for path in paths {
        let object = fixture.pointer(&path).unwrap().as_object().unwrap();
        for key in object.keys() {
            let mut mutated = fixture.clone();
            mutated
                .pointer_mut(&path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(key);
            let result = ValidatedConfig::from_json(&mutated.to_string());
            assert_eq!(
                result.is_ok(),
                key == "destination_override",
                "missing {path}/{key}"
            );
            for bad in [Json::Null, json!({"unexpected_value":0})] {
                let mut mutated = fixture.clone();
                mutated.pointer_mut(&path).unwrap()[key] = bad;
                assert!(
                    ValidatedConfig::from_json(&mutated.to_string()).is_err(),
                    "{path}/{key}"
                );
            }
        }
        let mut mutated = fixture.clone();
        mutated.pointer_mut(&path).unwrap()["alien"] = json!(0);
        assert!(
            ValidatedConfig::from_json(&mutated.to_string())
                .unwrap_err()
                .path
                .ends_with(".alien")
        );
        let serialized = object.keys().next().unwrap();
        let original = fixture.pointer(&path).unwrap().to_string();
        let duplicate = format!("{{\"{serialized}\":null,{}", &original[1..]);
        let text = fixture.to_string().replacen(&original, &duplicate, 1);
        assert!(
            ValidatedConfig::from_json(&text)
                .unwrap_err()
                .reason
                .contains("duplicate field")
        );
    }
}

#[test]
fn v01_schema_network_and_tags() {
    for (path, values) in [
        (
            "/schema_version",
            vec![json!(0), json!(2), json!("1"), json!(1.0)],
        ),
        ("/osc/receive/interface", vec![json!("specific")]),
        ("/osc/receive/port", vec![json!(0), json!(65536), json!(-1)]),
        (
            "/osc/default_destination/ip",
            vec![json!("localhost"), json!("::1")],
        ),
        (
            "/chains/0/actions/3/destination_override/port",
            vec![json!(0)],
        ),
        (
            "/chains/0/actions/3/destination_override/ip",
            vec![json!("bad")],
        ),
        (
            "/chains/0/actions/0/arguments/0/source",
            vec![json!("scale")],
        ),
        ("/chains/0/actions/0/kind", vec![json!("loop")]),
        ("/triggers/0/match/mode", vec![json!("wildcard")]),
    ] {
        for bad in values {
            let mut cfg = edit();
            *cfg.pointer_mut(path).unwrap() = bad;
            assert!(
                ValidatedConfig::from_json(&cfg.to_string()).is_err(),
                "{path}"
            );
        }
    }
    for port in [1, 65535] {
        let mut cfg = edit();
        cfg["osc"]["receive"] = json!({"interface":"all_interfaces","port":port});
        assert!(ValidatedConfig::from_json(&cfg.to_string()).is_ok());
    }
    let mut cfg = edit();
    cfg["triggers"][1]["match"]["arguments"] = json!([]);
    rejected(&cfg.to_string(), "triggers[1].match.arguments");
}

#[test]
fn v01_numeric_representation_limits() {
    let fixture = edit().to_string();
    let token = r#"{"type":"int32","value":500}"#;
    assert!(fixture.contains(token));
    for (tag, number, valid) in [
        ("int32", "-2147483648", true),
        ("int32", "2147483647", true),
        ("int32", "-2147483649", false),
        ("int32", "2147483648", false),
        ("int32", "500.0", false),
        ("float32", "3.4028235e38", true),
        ("float32", "3.5e38", false),
        ("float32", "-3.5e38", false),
        ("float32", "\"1.0\"", false),
        ("float32", "-0", true),
    ] {
        let input = fixture.replace(token, &format!(r#"{{"type":"{tag}","value":{number}}}"#));
        let cfg = ValidatedConfig::from_json(&input);
        if valid {
            let cfg = cfg.unwrap();
            if number == "-0" {
                let Match::Exact { arguments, .. } = &cfg.config().triggers[0].condition else {
                    panic!()
                };
                let Value::Float32(z) = arguments[0] else {
                    panic!()
                };
                assert!(z.get().is_sign_negative());
            }
        } else {
            assert_eq!(
                cfg.unwrap_err().path,
                "triggers[0].match.arguments[0].value"
            );
        }
    }
}

#[test]
fn v01_address_and_osc_string_nul() {
    for (pointer, path) in [
        ("/triggers/0/match/address", "triggers[0].match.address"),
        (
            "/chains/0/actions/0/address",
            "chains[0].actions[0].address",
        ),
    ] {
        for bad in ["", "start", "/a\0b"] {
            let mut cfg = edit();
            *cfg.pointer_mut(pointer).unwrap() = json!(bad);
            rejected(&cfg.to_string(), path);
        }
    }
    let mut cfg = edit();
    cfg["chains"][0]["actions"][0]["arguments"][0]["value"] =
        json!({"type":"string","value":"a\0b"});
    rejected(
        &cfg.to_string(),
        "chains[0].actions[0].arguments[0].value.value",
    );
}

#[test]
fn v02_ids_references_and_edit_defaults() {
    let mut cfg = RawConfig::default();
    let mut c = Chain::new("一".into());
    let id = c.id();
    c.name = "二".into();
    assert_eq!(id, c.id());
    assert_eq!(c.retrigger, Retrigger::Ignore);
    assert!(c.actions.is_empty());
    cfg.chains.push(c);
    let mut t = Trigger::new("二".into(), "/x".into(), id);
    let tid = t.id();
    assert!(matches!(t.condition, Match::Exact { .. }) && t.enabled);
    assert!(matches!(
        Action::osc("/x".into()),
        Action::Osc {
            destination_override: None,
            ..
        }
    ));
    t.name = "　".into();
    cfg.triggers.push(t);
    assert_eq!(cfg.clone().validate().unwrap_err().path, "triggers[0].name");
    cfg.triggers[0].name = "二".into();
    assert_eq!(tid, cfg.triggers[0].id());
    cfg.triggers[0].enabled = false;
    assert_eq!(
        cfg.remove_chain(id).unwrap_err().related_triggers,
        vec![tid]
    );
    assert!(cfg.clone().validate().unwrap().chain(id).is_some());
    cfg.chains.clear();
    assert_eq!(
        cfg.clone().validate().unwrap_err().path,
        "triggers[0].chain_id"
    );
    cfg.triggers.clear();
    cfg.chains.push(Chain::new("二".into()));
    let new = cfg.chains[0].id();
    assert_ne!(id, new);
    assert!(cfg.clone().validate().is_ok());
    assert!(cfg.remove_chain(new).unwrap().is_some());
}
#[test]
fn v02_uuid_syntax_and_duplicates() {
    for (pointer, path) in [
        ("/chains/0/id", "chains[0].id"),
        ("/triggers/0/id", "triggers[0].id"),
        ("/triggers/0/chain_id", "triggers[0].chain_id"),
    ] {
        let mut cfg = edit();
        *cfg.pointer_mut(pointer).unwrap() = json!("bad-uuid");
        rejected(&cfg.to_string(), path);
    }
    let mut cfg = RawConfig::from_json(example(1)).unwrap();
    cfg.chains.push(cfg.chains[0].clone());
    assert_eq!(cfg.clone().validate().unwrap_err().path, "chains[1].id");
    cfg.chains.pop();
    cfg.triggers.push(cfg.triggers[0].clone());
    assert_eq!(cfg.validate().unwrap_err().path, "triggers[2].id");
}

#[test]
fn v02_duplicate_matrix_and_enabling() {
    for condition in [
        Match::Exact {
            address: "/x".into(),
            arguments: vec![],
        },
        Match::AddressOnly {
            address: "/x".into(),
        },
    ] {
        for a in [true, false] {
            for b in [true, false] {
                let mut cfg = RawConfig::from_json(example(1)).unwrap();
                cfg.triggers[0].condition = condition.clone();
                cfg.triggers[1].condition = condition.clone();
                cfg.triggers[0].enabled = a;
                cfg.triggers[1].enabled = b;
                assert_eq!(cfg.clone().validate().is_err(), a && b);
                cfg.triggers[0].enabled = true;
                cfg.triggers[1].enabled = true;
                assert_eq!(
                    cfg.clone().validate().unwrap_err().related_triggers.len(),
                    2
                );
                let other = Chain::new(cfg.chains[0].name.clone());
                cfg.triggers[1].chain_id = other.id();
                cfg.chains.push(other);
                assert!(cfg.validate().is_ok());
            }
        }
    }
}
#[test]
fn v03_dispatch_sets_are_per_message() {
    for reverse in [false, true] {
        let mut raw = RawConfig::from_json(example(1)).unwrap();
        let other = Chain::new("other".into());
        let mut t = Trigger::new("other".into(), "/start".into(), other.id());
        t.condition = raw.triggers[1].condition.clone();
        raw.triggers.push(t);
        raw.chains.push(other);
        let mut hidden = Trigger::new("hidden".into(), "/start".into(), raw.triggers[0].chain_id);
        hidden.enabled = false;
        raw.triggers.push(hidden);
        if reverse {
            raw.triggers.reverse();
        }
        let cfg = raw.validate().unwrap();
        for _ in 0..2 {
            let matches = cfg.match_message("/start", &[Value::Int32(500)]);
            assert_eq!(matches.arguments, &[Value::Int32(500)]);
            let expected: Vec<_> = cfg
                .config()
                .triggers
                .iter()
                .filter(|t| t.enabled)
                .map(Trigger::id)
                .collect();
            assert_eq!(matches.triggers, expected);
            assert_eq!(matches.chains.len(), 2);
            for c in &cfg.config().chains {
                assert!(matches.chains.contains(&c.id()));
            }
        }
        assert!(
            cfg.match_message("/Start", &[Value::Int32(500)])
                .chains
                .is_empty()
        );
        assert_eq!(cfg.match_message("/start", &[]).triggers.len(), 2);
        let other_input = [Value::String("only Address Only matches".into())];
        let address_only = cfg.match_message("/start", &other_input);
        assert_eq!(address_only.triggers.len(), 2);
        assert_eq!(address_only.arguments, other_input);
    }
}

#[test]
fn v03_exact_compares_type_value_order_and_length() {
    let f = |v| Value::Float32(FiniteF32::new(v).unwrap());
    let args = vec![
        Value::Int32(1),
        f(-0.0),
        Value::String("x".into()),
        Value::Bool(true),
    ];
    let mut raw = RawConfig::from_json(example(1)).unwrap();
    raw.triggers.truncate(1);
    raw.triggers[0].condition = Match::Exact {
        address: "/x".into(),
        arguments: args.clone(),
    };
    let cfg = raw.validate().unwrap();
    let mut equal = args.clone();
    equal[1] = f(0.0);
    assert_eq!(cfg.match_message("/x", &equal).chains.len(), 1);
    for (index, replacement) in [
        (0, f(1.0)),
        (1, f(f32::from_bits(1))),
        (2, Value::String("X".into())),
        (3, Value::Bool(false)),
    ] {
        let mut input = args.clone();
        input[index] = replacement;
        assert!(cfg.match_message("/x", &input).chains.is_empty());
    }
    equal.swap(0, 1);
    assert!(cfg.match_message("/x", &equal).chains.is_empty());
    assert!(cfg.match_message("/x", &args[..3]).chains.is_empty());
}

#[test]
fn v04_resolve_mixed_repeated_and_missing() {
    let input = [
        Value::String("a".into()),
        Value::Bool(false),
        Value::Int32(5),
    ];
    let arg = |n| ValueSource::InputArgument {
        index: NonZeroUsize::new(n).unwrap(),
        convert: None,
    };
    let sources = [
        arg(3),
        ValueSource::Fixed {
            value: Value::Bool(true),
        },
        arg(1),
        arg(3),
    ];
    let values: Vec<_> = sources
        .iter()
        .map(|s| s.resolve(&input).unwrap().into_owned())
        .collect();
    assert_eq!(
        values,
        [
            input[2].clone(),
            Value::Bool(true),
            input[0].clone(),
            input[2].clone()
        ]
    );
    assert_eq!(
        arg(1).resolve(&[]),
        Err(ResolveError::MissingArgument { index: 1, count: 0 })
    );
    for value in &input {
        assert_eq!(
            ValueSource::Fixed {
                value: value.clone()
            }
            .resolve(&[]),
            Ok(std::borrow::Cow::Borrowed(value))
        );
    }
    let float = Value::Float32(FiniteF32::new(1.25).unwrap());
    assert_eq!(
        ValueSource::Fixed {
            value: float.clone()
        }
        .resolve(&[]),
        Ok(std::borrow::Cow::Borrowed(&float))
    );
}
#[test]
fn v04_reference_representation_boundaries() {
    let fixture = edit().to_string();
    let max = usize::MAX;
    for invalid in [
        "0".into(),
        "-1".into(),
        "1.5".into(),
        (max as u128 + 1).to_string(),
    ] {
        let text = fixture.replace("\"index\":1", &format!("\"index\":{invalid}"));
        rejected(&text, "chains[0].actions[0].arguments[1].index");
    }
    let text = fixture.replace("\"index\":1", &format!("\"index\":{max}"));
    let cfg = ValidatedConfig::from_json(&text).unwrap();
    let Action::Wait { duration_ms } = &cfg.config().chains[0].actions[1] else {
        panic!()
    };
    assert_eq!(
        duration_ms.resolve(&[Value::Bool(true)]),
        Err(ResolveError::MissingArgument {
            index: max,
            count: 1
        })
    );
}
#[test]
fn v04_fixed_and_dynamic_wait_boundaries() {
    let mut cfg = edit();
    for (tag, number, ok) in [
        ("int32", json!(0), false),
        ("int32", json!(1), true),
        ("int32", json!(3600000), true),
        ("int32", json!(3600001), false),
        ("float32", json!(500.0), false),
    ] {
        cfg["chains"][0]["actions"][1]["duration_ms"] =
            json!({"source":"fixed","value":{"type":tag,"value":number}});
        assert_eq!(ValidatedConfig::from_json(&cfg.to_string()).is_ok(), ok);
    }
    let cfg = ValidatedConfig::from_json(example(1)).unwrap();
    let Action::Wait { duration_ms } = &cfg.config().chains[0].actions[1] else {
        panic!()
    };
    for ms in [0, 1, 3600000, 3600001] {
        let input = [Value::Int32(ms)];
        assert_eq!(
            duration_ms.resolve(&input).unwrap().wait_ms().is_ok(),
            (1..=3600000).contains(&ms)
        );
    }
    assert_eq!(
        duration_ms
            .resolve(&[Value::Float32(FiniteF32::new(500.0).unwrap())])
            .unwrap()
            .wait_ms(),
        Err(ResolveError::WaitType)
    );
}
