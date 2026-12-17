use chainhub::{
    config::{Action, RawConfig, ValidatedConfig, preview},
    value::{FiniteF32, Value},
};
use serde_json::{Value as Json, json};
use uuid::Uuid;

fn config(actions: Json) -> Json {
    let mut cfg = json!(RawConfig::default());
    cfg.as_object_mut().unwrap().remove("midi");
    cfg["chains"] =
        json!([{"id":Uuid::new_v4(),"name":"変換","retrigger":"ignore","actions":actions}]);
    cfg
}
fn float(n: f32) -> Value {
    Value::Float32(FiniteF32::new(n).unwrap())
}
fn reference(rule: &Json) -> Json {
    json!({"source":"input_argument","index":1,"convert":rule})
}
fn check(rule: &Json, x: Value, expect: Option<Value>, clamp: bool) {
    let raw = config(json!([{"kind":"osc","address":"/test","arguments":[reference(rule)]}]));
    let cfg = ValidatedConfig::from_json(&raw.to_string()).unwrap();
    let disk = cfg.to_json().unwrap();
    assert_eq!(
        cfg.config(),
        ValidatedConfig::from_json(&disk).unwrap().config()
    );
    let Action::Osc { arguments, .. } = &cfg.config().chains[0].actions[0] else {
        panic!()
    };
    let trial = preview(&json!({"target":"osc","convert":rule,"sample":x}).to_string()).unwrap();
    let actual = arguments[0].resolve(std::slice::from_ref(&x));
    if let Some(value) = expect {
        assert_eq!(actual.unwrap().as_ref(), &value);
        assert_eq!(trial, json!({"result":value,"clamped":clamp}));
    } else {
        assert!(actual.unwrap_err().to_string().contains("argument 1"));
        assert!(trial["failure"].is_string());
    }
}

#[test]
fn cast_and_bool_independent_expectations() {
    use Value::{Bool as B, Int32 as I};
    let cast = json!({"kind":"cast","from":"float32","to":"int32"});
    for (n, expected) in [
        (-1.5, Some(I(-2))),
        (1.5, Some(I(2))),
        (-2147483648., Some(I(i32::MIN))),
        (2147483648., None),
        (f32::MAX, None),
    ] {
        check(&cast, float(n), expected, false);
    }
    check(&cast, I(1), None, false);
    check(
        &json!({"kind":"cast","from":"int32","to":"float32"}),
        I(16_777_217),
        Some(float(16_777_216.)),
        false,
    );
    for b in [false, true] {
        let n = i32::from(b);
        for (to, expected) in [("int32", I(n)), ("float32", float(n as f32))] {
            check(
                &json!({"kind":"cast","from":"bool","to":to}),
                B(b),
                Some(expected),
                false,
            );
        }
    }
    for n in [-1., -0., 0., 1.] {
        check(
            &json!({"kind":"bool","from":"float32","to":"bool","test":"nonzero"}),
            float(n),
            Some(B(n != 0.)),
            false,
        );
    }
    for n in [63, 64, 65] {
        check(
            &json!({"kind":"bool","from":"int32","to":"bool","test":"at_least","threshold":64}),
            I(n),
            Some(B(n >= 64)),
            false,
        );
    }
}

#[test]
fn linear_endpoints_policy_and_precision() {
    use Value::Int32 as I;
    let mut rule = json!({"kind":"linear","from":"int32","to":"int32","in_min":10,"in_max":110,"out_start":1,"out_end":11});
    for (a, b) in [(1, 11), (11, 1)] {
        rule["out_start"] = json!(a);
        rule["out_end"] = json!(b);
        for policy in [None, Some("error"), Some("clamp")] {
            if let Some(p) = policy {
                rule["out_of_range"] = json!(p)
            } else {
                rule.as_object_mut().unwrap().remove("out_of_range");
            }
            for (n, expected) in [(9, a), (10, a), (60, 6), (110, b), (111, b)] {
                let outside = !(10..=110).contains(&n);
                let clamp = outside && policy == Some("clamp");
                check(
                    &rule,
                    I(n),
                    (!outside || clamp).then_some(I(expected)),
                    clamp,
                );
            }
        }
    }
    let reverse = json!({"kind":"linear","from":"float32","to":"int32","in_min":0,"in_max":1,"out_start":127,"out_end":0});
    check(&reverse, float(0.5), Some(I(64)), false);
    let wide = json!({"kind":"linear","from":"int32","to":"int32","in_min":i32::MIN,"in_max":i32::MAX,"out_start":i32::MAX,"out_end":i32::MIN});
    check(&wide, I(0), Some(I(-1)), false);
}

#[test]
fn reject_bad_plans_before_running() {
    let linear = json!({"kind":"linear","from":"float32","to":"int32","in_min":0,"in_max":1,"out_start":1,"out_end":10});
    let wait = |r: Json| config(json!([{"kind":"wait","duration_ms":r}])).to_string();
    let rejects = |raw: String| assert!(ValidatedConfig::from_json(&raw).is_err(), "{raw}");
    for invalid in [
        json!({"in_min":1}),
        json!({"in_min":2}),
        json!({"in_min":16777216,"in_max":16777217}),
        json!({"to":"float32"}),
        json!({"out_start":0,"out_of_range":"clamp"}),
        json!({"out_end":3600001}),
        json!({"out_of_range":null}),
        json!({"extra":true}),
        json!({"from":"bool"}),
        json!({"to":"bool"}),
    ] {
        let mut r = linear.clone();
        r.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        rejects(wait(reference(&r)));
    }
    for v in [
        r#""in_max":1,"in_max":2"#,
        r#""in_max":1e80"#,
        r#""in_max":"NaN""#,
    ] {
        rejects(wait(reference(&linear)).replace("\"in_max\":1", v));
    }
    rejects(wait(
        json!({"source":"fixed","value":{"type":"int32","value":1},"convert":linear}),
    ));
    rejects(wait(json!({"source":"loop_index","convert":linear})));
    for rule in [
        json!({"kind":"cast","from":"int32","to":"int32"}),
        json!({"kind":"cast","from":"string","to":"int32"}),
        json!({"kind":"cast","from":"float32","to":"int32","out_of_range":"error"}),
        json!({"kind":"bool","from":"int32","to":"bool","test":"nonzero","threshold":1}),
        json!({"kind":"bool","from":"int32","to":"bool","test":"at_least"}),
        json!({"kind":"cast","from":"bool","to":"int32","convert":linear}),
        Json::Null,
    ] {
        rejects(
            config(json!([{"kind":"osc","address":"/a","arguments":[reference(&rule)]}]))
                .to_string(),
        )
    }
}

#[test]
fn conversion_cannot_bypass_destination_limits() {
    for (target, max) in [("wait", 3_600_000), ("loop", 10_000)] {
        let cast = json!({"kind":"cast","from":"float32","to":"int32"});
        for n in [0, 1, max, max + 1] {
            let source = reference(&cast);
            let action = if target == "wait" {
                json!({"kind":"wait","duration_ms":source})
            } else {
                json!({"kind":"loop","count":source,"actions":[{"kind":"stop_all_chains"}]})
            };
            let cfg = ValidatedConfig::from_json(&config(json!([action])).to_string()).unwrap();
            let source = match &cfg.config().chains[0].actions[0] {
                Action::Wait { duration_ms } => duration_ms,
                Action::Loop { count, .. } => count,
                _ => panic!(),
            };
            let expected = (1..=max).contains(&n);
            assert_eq!(source.resolve(&[float(n as f32)]).is_ok(), expected);
            let trial = preview(
                &json!({"target":target,"convert":cast,"sample":float(n as f32)}).to_string(),
            )
            .unwrap();
            assert_eq!(trial["failure"].is_null(), expected);
        }
    }
    let mut req = json!({"target":"midi","message":"note_on","field":"channel","convert":{"kind":"cast","from":"float32","to":"int32"},"sample":float(17.)});
    assert!(preview(&req.to_string()).unwrap()["failure"].is_string());
    req["field"] = json!("velocity");
    req["sample"] = json!(float(0.));
    assert_eq!(
        preview(&req.to_string()).unwrap()["result"],
        json!(Value::Int32(0))
    );
}

#[test]
fn unversioned_save_cannot_strip_a_conversion_without_midi() {
    use chainhub::startup;
    let folder = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let original = startup::load(&folder).unwrap().to_json().unwrap();
    let converted=config(json!([{"kind":"loop","count":{"source":"fixed","value":{"type":"int32","value":2}},
        "actions":[{"kind":"wait","duration_ms":reference(&json!({"kind":"cast","from":"float32","to":"int32"}))}]}])).to_string();
    let path = folder.join("config.json");
    assert!(startup::save(&folder, &converted).is_err());
    std::fs::write(&path, &converted).unwrap();
    assert!(startup::load(&folder).is_ok());
    assert!(startup::save(&folder, &original).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), converted);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn retired_obs_names_reject_entire_nested_config() {
    for (op, extra) in [
        ("set_current_program_scene", json!({})),
        (
            "set_input_mute",
            json!({"muted":{"source":"input_argument","index":2}}),
        ),
        ("toggle_input_mute", json!({})),
        (
            "set_input_volume",
            json!({"mode":"relative","volume_db":{"source":"input_argument","index":2}}),
        ),
        (
            "trigger_media_input_action",
            json!({"media_action":"restart"}),
        ),
    ] {
        let key = if op == "set_current_program_scene" {
            "scene_name"
        } else {
            "input_name"
        };
        let mut a = extra;
        a["kind"] = json!("obs");
        a["operation"] = json!(op);
        a[key] = json!({"source":"fixed","value":{"type":"string","value":" マイク A "}});
        let mut cfg = config(
            json!([{"kind":"stop_all_chains"},{"kind":"loop","count":{"source":"fixed","value":{"type":"int32","value":1}},"actions":[a]}]),
        );
        let saved = ValidatedConfig::from_json(&cfg.to_string())
            .unwrap()
            .to_json()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Json>(&saved).unwrap()["chains"],
            cfg["chains"]
        );
        cfg["chains"][0]["actions"][1]["actions"][0][key] =
            json!({"source":"input_argument","index":1});
        let err = ValidatedConfig::from_json(&cfg.to_string()).err().unwrap();
        assert_eq!(err.path, format!("chains[0].actions[1].actions[0].{key}"));
        assert!(err.reason.contains("廃止") && err.reason.contains("固定"));
    }
}
