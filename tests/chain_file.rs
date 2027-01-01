use chainhub::config::{
    RawConfig, ValidatedConfig,
    chain_file::{MAX_BYTES, inspect},
};
use serde_json::{Value, json};
use uuid::Uuid;

fn id(i: u128) -> String {
    Uuid::from_u128(i).to_string()
}
fn file(actions: Value) -> Value {
    json!({"format":"chainhub.action-chains","format_version":1,"product_version":"1.1.0",
        "root_chain_id":id(1),"midi_outputs":[],
        "chains":[{"id":id(1),"retrigger":"ignore","name":"A","actions":actions}]})
}
fn fixed(ty: &str, x: Value) -> Value {
    json!({"source":"fixed","value":{"type":ty,"value":x}})
}
fn int(x: i32) -> Value {
    fixed("int32", json!(x))
}
fn call(n: u128) -> Value {
    json!({"kind":"call_chain","chain_id":id(n)})
}
fn repeat(n: i32, a: Value) -> Value {
    json!({"kind":"loop","count":int(n),"actions":[a]})
}
fn stop() -> Value {
    json!({"kind":"stop_all_chains"})
}
#[test]
fn pair_requires_exact_version_and_capability() {
    let mut v = file(json!([repeat(2, call(2))]));
    let pair = json!({"kind":"midi","message":"note_on_off","hold_ms":250,"output":{"mode":"default"},"channel":int(1),"note":int(60),"velocity":int(1)});
    v["chains"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":id(2),"name":"B","retrigger":"ignore","actions":[repeat(2,pair)]}));
    v["http_profiles"] = json!([]);
    v["format_version"] = json!(4);
    round(&v);
    assert!(chainhub::config::chain_file::inspect_http(v.to_string().as_bytes()).is_err());
    for version in [1, 2, 3, 5] {
        let mut bad = v.clone();
        bad["format_version"] = json!(version);
        if version < 3 {
            bad.as_object_mut().unwrap().remove("http_profiles");
        }
        assert!(inspect(bad.to_string().as_bytes()).is_err());
    }
    v["chains"][1]["actions"] = json!([stop()]);
    bad(&v, "format_version");
}
#[test]
fn keyboard_requires_exact_version_and_capability() {
    let mut v = file(json!([repeat(2, call(2))]));
    v["chains"].as_array_mut().unwrap().push(json!({"id":id(2),"name":"B","retrigger":"ignore","actions":[{"kind":"keyboard","message":"release_all"}]}));
    bad(&v, "format_version");
    v["format_version"] = json!(2);
    round(&v);
    assert!(chainhub::config::chain_file::inspect_for(v.to_string().as_bytes(), false).is_err());
    for token in ["2.0", "2e0", "3"] {
        assert!(
            inspect(
                v.to_string()
                    .replace(
                        "\"format_version\":2",
                        &format!("\"format_version\":{token}")
                    )
                    .as_bytes()
            )
            .is_err()
        );
    }
    v["chains"][1]["actions"][0]["usage"] = json!(4);
    assert!(inspect(v.to_string().as_bytes()).is_err());
}
fn round(v: &Value) {
    let bytes = inspect(v.to_string().as_bytes()).unwrap();
    assert_eq!(&serde_json::from_slice::<Value>(&bytes).unwrap(), v);
    assert_eq!(inspect(&bytes).unwrap(), bytes);
}
fn bad(v: &Value, code: &str) {
    let Err(e) = inspect(v.to_string().as_bytes()) else {
        panic!("expected {code}");
    };
    assert_eq!(e.code, code, "{e:?}");
    assert!(!e.path.is_empty());
}

#[test]
fn envelope_and_private_data() {
    let mut v = file(json!([]));
    v["product_version"] = json!("99.0.2147483648");
    round(&v);
    for key in v.as_object().unwrap().keys() {
        let mut copy = v.clone();
        copy.as_object_mut().unwrap().remove(key);
        bad(&copy, "required");
    }
    for (key, value, err) in [
        ("format", json!("other"), "format"),
        ("format_version", json!("1"), "format_version"),
        ("format_version", json!(1.0), "format_version"),
        ("format_version", json!(2), "format_version"),
        ("product_version", json!("01.2.3"), "product_version"),
        ("product_version", json!("1.0"), "product_version"),
        (
            "product_version",
            json!("1.2.12345678901"),
            "product_version",
        ),
        ("root_chain_id", json!(id(0)), "uuid"),
        ("root_chain_id", json!("bad"), "uuid"),
        ("root_chain_id", json!(id(15).to_uppercase()), "uuid"),
        ("root_chain_id", json!(id(2)), "missing_root"),
        ("chains", json!([]), "missing_root"),
        ("chains", json!(null), "invalid_value"),
        ("midi_outputs", json!({}), "invalid_value"),
        ("triggers", json!([]), "unknown_field"),
        ("settings", json!({}), "unknown_field"),
        ("password_dpapi", json!("secret"), "unknown_field"),
    ] {
        let mut copy = v.clone();
        copy[key] = value;
        bad(&copy, err);
    }
    let text = v.to_string();
    assert!(inspect(format!("\u{feff}{text}").as_bytes()).is_ok());
    assert_eq!(inspect(&[0xff]).unwrap_err().code, "utf8");
    for s in [
        "{".into(),
        format!("{text}[]"),
        format!("\u{feff}\u{feff}{text}"),
    ] {
        assert_eq!(inspect(s.as_bytes()).unwrap_err().code, "json");
    }
    let duplicate = text.replace("\"name\":", r#""n\u0061me":"B","name":"#);
    assert_eq!(
        inspect(duplicate.as_bytes()).unwrap_err().code,
        "duplicate_key"
    );
    let private = file(json!([{"kind":"stop_all_chains","SECRET.key":"SECRET.payload"}]));
    let e = inspect(private.to_string().as_bytes()).unwrap_err();
    assert_eq!(e.code, "unknown_field");
    assert!(!format!("{e:?}").contains("SECRET"));
    bad(&file(json!([{"kind":"future"}])), "unknown_action");
    bad(
        &file(json!([{"kind":"obs","operation":"future"}])),
        "invalid_value",
    );
    bad(&file(json!([{"kind":"wait"}])), "required");
    bad(&json!(RawConfig::default()), "required");
}

fn graph(n: usize) -> Value {
    let mut v = file(json!([]));
    for i in 2..=n {
        let mut c = v["chains"][0].clone();
        c["id"] = json!(id(i as u128));
        v["chains"].as_array_mut().unwrap().push(c);
    }
    v
}
#[test]
fn reachability_and_longest_call_path() {
    let mut v = graph(4);
    v["chains"][0]["actions"] = json!([call(2), repeat(10000, call(3)), call(2)]);
    bad(&v, "unreachable");
    v["chains"][1]["actions"] = json!([call(4)]);
    v["chains"][2]["actions"] = json!([call(4)]);
    round(&v);
    v["chains"][3]["actions"] = json!([call(1)]);
    bad(&v, "cycle");
    v["chains"][3]["id"] = json!(id(1));
    bad(&v, "duplicate_id");
    bad(&file(json!([call(1)])), "cycle");
    bad(&file(json!([call(2)])), "missing_call");
    for n in [17, 18] {
        let mut v = graph(n);
        for i in 1..n {
            v["chains"][i - 1]["actions"] = Value::Array(vec![call(i as u128 + 1); 8]);
        }
        v["chains"].as_array_mut().unwrap().reverse();
        if n == 17 {
            round(&v);
        } else {
            bad(&v, "call_depth");
        }
    }
}

#[test]
fn midi_seven_voices_and_slot_integrity() {
    let mut actions = vec![];
    for (message, fields) in [
        ("note_on", vec![("note", 127), ("velocity", 0)]),
        ("note_off", vec![("note", 0), ("release_velocity", 127)]),
        ("control_change", vec![("controller", 1), ("value", 127)]),
        ("program_change", vec![("program", 0)]),
        ("pitch_bend", vec![("bend", -8192)]),
        ("channel_pressure", vec![("pressure", 0)]),
        ("poly_pressure", vec![("note", 33), ("pressure", 90)]),
    ] {
        let mut a =
            json!({"kind":"midi","output":{"mode":"default"},"message":message,"channel":int(16)});
        for (field, n) in fields {
            a[field] = int(n);
        }
        actions.push(a);
    }
    round(&file(json!(actions)));
    let mut a = actions[0].clone();
    a["output"] = json!({"mode":"device","output_id":id(2)});
    let mut v = file(json!([a, a]));
    bad(&v, "missing_output");
    v["midi_outputs"] = json!([{"id":id(2),"name":"port"}]);
    round(&v);
    v["chains"][0]["actions"][1]["output"]["output_id"] = json!(id(1));
    bad(&v, "missing_output");
    v["midi_outputs"][0]["id"] = json!(id(1));
    bad(&v, "duplicate_id");
    let mut slots = vec![];
    for i in 2..=18 {
        slots.push(json!({"id":id(i),"name":"port"}));
        a["output"]["output_id"] = json!(id(i));
        actions.push(a.clone());
        let mut v = file(json!(actions));
        v["midi_outputs"] = json!(slots);
        if i == 18 {
            bad(&v, "outputs");
        } else {
            round(&v);
        }
    }
    let mut v = file(json!([]));
    v["midi_outputs"] = json!([slots[0]]);
    bad(&v, "unused_output");
    for (k, val) in [
        ("channel", int(17)),
        ("note", int(-1)),
        ("message", json!({"note_on":null})),
        ("output", json!({"mode":"default","output_id":id(2)})),
    ] {
        let mut a = actions[0].clone();
        a[k] = val;
        bad(&file(json!([a])), "invalid_value");
    }
}

#[test]
fn obs_operations() {
    let name = fixed("string", json!("Stage"));
    let b = fixed("bool", json!(false));
    let mut ops = vec![
        json!({"operation":"set_current_program_scene","scene_name":name}),
        json!({"operation":"set_scene_item_visibility","container_type":"group","scene_name":"Stage","scene_item_id":9007199254740991u64,"mode":"set","enabled":b}),
        json!({"operation":"set_input_mute","input_name":name,"muted":b}),
        json!({"operation":"toggle_input_mute","input_name":name}),
        json!({"operation":"set_input_volume","input_name":name,"mode":"absolute","volume_db":fixed("float32",json!(-100.0))}),
        json!({"operation":"trigger_media_input_action","media_action":"next","input_name":name}),
    ];
    for op in "start_stream stop_stream start_record stop_record pause_record resume_record start_virtual_cam stop_virtual_cam toggle_virtual_cam start_replay_buffer stop_replay_buffer toggle_replay_buffer save_replay_buffer".split_whitespace() {
        ops.push(json!({"operation":op}));
    }
    assert_eq!(ops.len(), 19);
    for a in &mut ops {
        a["kind"] = json!("obs");
    }
    round(&file(json!(ops)));
    ops[1]["scene_item_id"] = json!(9007199254740992u64);
    bad(&file(json!(ops)), "invalid_value");
    ops[0]["scene_name"] = json!({"source":"input_argument","index":1});
    bad(&file(json!([ops[0]])), "invalid_value");
}

#[test]
fn values_loops_and_destinations() {
    let index = json!({"source":"loop_index"});
    let input = |plan: Value| json!({"source":"input_argument","index":u64::MAX,"convert":plan});
    let mut linear = json!({"kind":"linear","from":"float32","to":"int32","in_min":0.0,"in_max":1.0,"out_start":0,"out_end":127});
    let mut args = vec![
        fixed("float32", json!(-0.0)),
        int(i32::MIN),
        int(i32::MAX),
        fixed("string", json!("名")),
        fixed("bool", json!(true)),
        input(json!({"kind":"cast","from":"int32","to":"float32"})),
        input(json!({"kind":"bool","from":"int32","to":"bool","test":"at_least","threshold":1})),
        input(linear.clone()),
    ];
    for policy in ["error", "clamp"] {
        linear["out_of_range"] = json!(policy);
        args.push(input(linear.clone()));
    }
    let mut osc = json!({"kind":"osc","address":"/a","arguments":args});
    let v = file(json!([osc]));
    round(&v);
    let result = String::from_utf8(inspect(v.to_string().as_bytes()).unwrap()).unwrap();
    assert!(result.contains("-0.0") && result.contains("18446744073709551615"));
    osc["destination_override"] = json!({"ip":"192.0.2.1","port":65535});
    osc["arguments"] = json!([index]);
    bad(&file(json!([osc])), "invalid_value");
    let mut nested = osc.clone();
    for _ in 0..8 {
        nested = repeat(10000, nested);
    }
    round(&file(json!([nested])));
    bad(&file(json!([repeat(1, nested)])), "loop_depth");
    for n in [0, 10001] {
        bad(&file(json!([repeat(n, stop())])), "invalid_value");
    }
    bad(
        &file(json!([{"kind":"loop","actions":[],"count":int(1)}])),
        "empty_loop",
    );
    linear["in_max"] = json!(0.0);
    for arg in [
        input(linear),
        json!({"source":"input_argument","index":0}),
        fixed("int32", json!(2147483648u64)),
    ] {
        osc["arguments"] = json!([arg]);
        bad(&file(json!([osc])), "invalid_value");
    }
    osc["arguments"] = json!([]);
    osc["destination_override"]["port"] = json!(0);
    bad(&file(json!([osc])), "invalid_value");
    for n in [0, 1, 3600000, 3600001] {
        let v = file(json!([{"kind":"wait","duration_ms":int(n)}]));
        if n == 0 || n > 3600000 {
            bad(&v, "invalid_value");
        } else {
            round(&v);
        }
    }
}

#[test]
fn limits_do_not_change_configuration_contract() {
    let mut text = file(json!([])).to_string();
    text.push_str(&" ".repeat(MAX_BYTES - text.len()));
    assert!(inspect(text.as_bytes()).is_ok());
    text.push(' ');
    assert_eq!(inspect(text.as_bytes()).unwrap_err().code, "size");
    for n in [128, 129] {
        let mut v = graph(n);
        v["chains"][0]["actions"] = Value::Array((2..=n as u128).map(call).collect());
        if n == 128 {
            round(&v);
        } else {
            bad(&v, "chains");
        }
    }
    let mut v = file(Value::Array(vec![stop(); 2048]));
    round(&v);
    v["chains"][0]["actions"][0] = repeat(1, stop());
    bad(&v, "actions");
    let mut cfg = json!(RawConfig::default());
    cfg["chains"] = v["chains"].clone();
    ValidatedConfig::from_json(&cfg.to_string()).unwrap();
    let mut v = file(json!([]));
    v["chains"][0]["name"] = json!("é".repeat(8192));
    round(&v);
    v["chains"][0]["name"] = json!("é".repeat(8193));
    bad(&v, "string_size");
    for (s, code) in [
        (format!(r#"{{"{}":0}}"#, "x".repeat(16385)), "string_size"),
        (
            format!("{}0{}", "[".repeat(48), "]".repeat(48)),
            "invalid_value",
        ),
        ("[".repeat(50000), "json_depth"),
        (format!("[{}0]", "0,".repeat(65534)), "invalid_value"),
        (format!("[{}0]", "0,".repeat(65535)), "values"),
    ] {
        assert_eq!(inspect(s.as_bytes()).unwrap_err().code, code);
    }
}

#[test]
fn normalized_output_also_obeys_byte_limit() {
    let arg = fixed("float32", json!(0));
    let osc = json!({"kind":"osc","address":"/a","arguments":[arg,arg,arg]});
    let mut v = file(Value::Array(vec![osc; 2048]));
    let before = v.to_string().len();
    let pad = (MAX_BYTES - before) / 2048;
    for a in v["chains"][0]["actions"].as_array_mut().unwrap() {
        a["address"] = json!(format!("/a{}", "p".repeat(pad)));
    }
    assert!(v.to_string().len() <= MAX_BYTES);
    bad(&v, "normalized_size");
}
