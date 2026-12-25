use chainhub::config::{FailurePolicy, RawConfig, ValidatedConfig, chain_file::*, http::*};
use chainhub::obs::{Failure as O, Outcome};
use serde_json::{Value, json};
use uuid::Uuid;
fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn fixed(s: &str) -> Value {
    json!({"source":"fixed","value":{"type":"string","value":s}})
}
fn base() -> Value {
    let mut v = json!(RawConfig::default());
    v["chains"] = json!([{"name":"A","id":id(1),"retrigger":"ignore","actions":[{"kind":"obs","operation":"pause_record"}]}]);
    v
}
fn http() -> Value {
    let mut v = base();
    v["http"] = json!({"enabled":false,"approvals":[],"profiles":[{"name":"private-name","id":id(3),"origin":"http://127.0.0.1:8080","auth":{"kind":"none"}}]});
    v["chains"][0]["actions"][0] = json!({"kind":"http_request","method":"POST","path":"/command","profile_id":id(3),"query":[{"name":"file","value":fixed("file:///C:/local.mov")}],"headers":[],"body":{"kind":"json","root":{"array":[null,{"value":fixed("local value")}]}},"timeout_ms":500});
    v
}
fn valid(v: &Value) -> ValidatedConfig {
    ValidatedConfig::from_json(&v.to_string()).unwrap()
}
fn reject(v: &Value) {
    assert!(ValidatedConfig::from_json(&v.to_string()).is_err())
}
#[test]
fn conversion_and_transfer_boundaries() {
    let mut v = http();
    let arg = json!({"source":"input_argument","index":3,"convert":{"kind":"linear","from":"int32","to":"int32","in_min":0,"in_max":127,"out_start":0,"out_end":256,"out_of_range":"clamp"}});
    v["chains"][0]["actions"][0]["query"] = json!([{"name":"value","value":arg}]);
    let c = valid(&v);
    let root = c.config().chains[0].id();
    let b = export(&c, root, |_, _| true).unwrap();
    let mut file: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(file["chains"][0]["actions"][0]["query"][0]["value"], arg);
    file["http_profiles"][0]["origin"] = json!("http://127.0.0.1:80");
    assert!(inspect(file.to_string().as_bytes()).is_err());
    for field in ["password", "access_token", "X-Api-Key"] {
        v["chains"][0]["actions"][0]["query"][0]["name"] = json!(field);
        let c = valid(&v);
        assert!(export(&c, root, |_, _| true).is_err());
    }
    v["http"] = json!([false, [], []]);
    reject(&v);
    let mut x = http();
    x["http"]["profiles"][0]["auth"] = json!({"kind":"api_key","header":"X-Key"});
    x["chains"][0]["actions"][0]["headers"] = json!([{"name":"x-key","value":"bad"}]);
    reject(&x);
    let mut raw = valid(&http()).config().clone();
    raw.http.profiles[0].auth.kind = AuthKind::Bearer;
    let pass = serde_json::from_value(json!("bad\r\nheader")).unwrap();
    assert!(
        raw.http.profiles[0]
            .edit_secret(None, SecretEdit::Replace(pass))
            .is_err()
    );
}
#[test]
fn legacy_obs_and_exact_versions() {
    let mut v = base();
    let old = valid(&v);
    assert!(!old.config().requires_http_v1());
    for flag in [json!(true), json!(false)] {
        v["chains"][0]["actions"][0]["stop_on_failure"] = flag.clone();
        let c = valid(&v);
        let b = export(&c, c.config().chains[0].id(), |_, _| false).unwrap();
        let mut file: Value = serde_json::from_slice(&b).unwrap();
        if flag == true {
            assert_eq!(file["format_version"], 1);
            assert!(!file.to_string().contains("stop_on_failure"));
            file["chains"][0]["actions"][0]["stop_on_failure"] = flag;
        } else {
            assert_eq!(file["format_version"], 3);
            assert_eq!(file["http_profiles"], json!([]));
            assert_eq!(file["chains"][0]["actions"][0]["stop_on_failure"], false);
            assert!(inspect_for(&b, true).is_err());
            file["format_version"] = json!(1);
            file.as_object_mut().unwrap().remove("http_profiles");
        }
        assert!(inspect(file.to_string().as_bytes()).is_err());
    }
    for flag in [Value::Null, json!(0), json!("false")] {
        v["chains"][0]["actions"][0]["stop_on_failure"] = flag;
        reject(&v)
    }
    v["chains"][0]["actions"][0] = json!({"kind":"stop_all_chains","stop_on_failure":false});
    reject(&v)
}
#[test]
fn strict_destination_and_payload() {
    let mut v = http();
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        v["chains"][0]["actions"][0]["method"] = json!(method);
        v["chains"][0]["actions"][0]["body"] = if method == "GET" {
            Value::Null
        } else {
            json!({"kind":"text","value":fixed("abc")})
        };
        valid(&v);
    }
    for origin in [
        "http://localhost:80",
        "http://127.1:80",
        "http://127.0.0.1:0",
        "http://127.0.0.1:080",
        "http://127.0.0.1:1@host",
        "http://192.168.0.1:80",
    ] {
        v["http"]["profiles"][0]["origin"] = json!(origin);
        reject(&v);
    }
    v["http"]["profiles"][0]["origin"] = json!("https://127.0.0.1:443");
    valid(&v);
    for (key, value) in [
        ("path", json!("//host")),
        ("path", json!("/../x")),
        ("path", json!("/%2f")),
        ("timeout_ms", json!(99)),
        ("timeout_ms", json!(10001)),
        ("headers", json!([{"name":"Authorization","value":"bad"}])),
        ("headers", json!([{"name":"X","value":"a\r\nb"}])),
        (
            "headers",
            json!([{"name":"x","value":""},{"name":"X","value":""}]),
        ),
        (
            "body",
            json!({"kind":"text","value":fixed(&"a".repeat(65537))}),
        ),
        (
            "body",
            json!({"kind":"text","value":{"source":"loop_index"}}),
        ),
        ("body", json!({"kind":"text","value":{"rebind":"text"}})),
        ("stop_on_failure", Value::Null),
    ] {
        let mut x = v.clone();
        x["chains"][0]["actions"][0][key] = value;
        reject(&x);
    }
}
#[test]
fn dpapi_permission_and_route_changes() {
    for auth in [
        json!({"kind":"basic","username":""}),
        json!({"kind":"bearer"}),
        json!({"kind":"api_key","header":"X-API-Key"}),
    ] {
        let mut v = http();
        v["http"]["profiles"][0]["auth"] = auth;
        let mut raw = valid(&v).config().clone();
        raw.http.enabled = true;
        assert!(raw.clone().validate().is_err());
        raw.http.profiles[0]
            .edit_secret(
                None,
                SecretEdit::Replace(serde_json::from_value(json!("fake-marker")).unwrap()),
            )
            .unwrap();
        raw.confirm_http(id(3)).unwrap();
        let doc = json!(raw);
        assert!(!doc.to_string().contains("fake-marker"));
        let c = valid(&doc);
        assert!(c.approved_http(id(3), None).is_some());
        assert!(c.approved_http(id(3), Some(8080)).is_none());
        let b = export(&c, c.config().chains[0].id(), |k, _| k == "path").unwrap();
        let text = std::str::from_utf8(&b).unwrap();
        assert!(
            !text.contains(
                doc["http"]["profiles"][0]["auth"]["secret_dpapi"]
                    .as_str()
                    .unwrap()
            )
        );
        let mut changed = doc.clone();
        changed["chains"][0]["actions"][0]["path"] = json!("/changed");
        reject(&changed);
        let old = raw.http.profiles[0].clone();
        let p = &mut raw.http.profiles[0];
        p.edit_secret(Some(&old), SecretEdit::Keep).unwrap();
        p.origin = "http://127.0.0.1:8081".into();
        assert!(p.edit_secret(Some(&old), SecretEdit::Keep).is_err());
        raw.http.revoke_all();
        assert!(raw.clone().validate().is_err());
        raw.http.profiles[0]
            .edit_secret(None, SecretEdit::Delete)
            .unwrap();
        raw.validate().unwrap();
    }
}
#[test]
fn call_loop_v3_explicit_assignment_only() {
    let mut v = http();
    let mut req = v["chains"][0]["actions"][0].take();
    req["query"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"i","value":{"source":"loop_index"}}));
    req["stop_on_failure"] = json!(false);
    v["chains"][0]["actions"][0] = json!({"kind":"call_chain","chain_id":id(2)});
    v["chains"].as_array_mut().unwrap().push(json!({"name":"Child","id":id(2),"retrigger":"ignore","actions":[{"kind":"loop","count":{"source":"fixed","value":{"type":"int32","value":2}},"actions":[req]}]}));
    let mut raw = valid(&v).config().clone();
    raw.http.enabled = true;
    raw.confirm_http(id(3)).unwrap();
    let c = raw.validate().unwrap();
    let root = c.config().chains[0].id();
    let b = export(&c, root, |k, _| k == "path").unwrap();
    let s = std::str::from_utf8(&b).unwrap();
    for key in [
        "private-name",
        "127.0.0.1",
        "approvals",
        "local.mov",
        "local value",
        &id(3).to_string(),
    ] {
        assert!(!s.contains(key))
    }
    assert!(s.contains("local_file") && s.contains("rebind"));
    let file: Value = serde_json::from_slice(&b).unwrap();
    let mut map = Bindings::default();
    assert!(import(&c, &b, &map, |_| None).is_err());
    map.profiles.insert(
        serde_json::from_value(file["http_profiles"][0]["id"].clone()).unwrap(),
        id(3),
    );
    assert!(import(&c, &b, &map, |_| None).is_err());
    let (new, newroot) = import(&c, &b, &map, |kind| {
        Some(
            if kind == Rebind::Text {
                "new"
            } else {
                "file:///D:/new.mov"
            }
            .into(),
        )
    })
    .unwrap();
    assert_ne!(root, newroot);
    assert!(new.validate().unwrap().approved_http(id(3), None).is_none());
    assert!(c.approved_http(id(3), None).is_some());
    for (key, value) in [
        ("approvals", json!([])),
        ("http_profiles", json!([])),
        ("format_version", json!(4)),
    ] {
        let mut x = file.clone();
        x[key] = value;
        assert!(inspect(x.to_string().as_bytes()).is_err());
    }
}
#[test]
fn failure_allowlist() {
    let off = FailurePolicy(false);
    for f in [
        Failure::Busy,
        Failure::Connect,
        Failure::Timeout,
        Failure::Transport,
        Failure::Status(401),
        Failure::Status(503),
    ] {
        assert!(off.continues(f.class()) && !FailurePolicy::default().continues(f.class()));
    }
    for f in [
        Failure::Permission,
        Failure::Tls,
        Failure::Invalid,
        Failure::Size,
        Failure::Cancelled,
        Failure::Internal,
    ] {
        assert!(!off.continues(f.class()))
    }
    for o in [
        Outcome::Rejected(600),
        Outcome::Unsent(O::Unavailable),
        Outcome::ReadFailed(O::Timeout),
        Outcome::Unknown(O::Transport),
        Outcome::Unsent(O::Full),
        Outcome::Unknown(O::Close(4009)),
    ] {
        assert!(
            off.continues(o.failure_class())
                && !FailurePolicy::default().continues(o.failure_class())
        );
    }
    for f in [
        O::NotReady,
        O::Cancelled,
        O::Lost,
        O::Malformed,
        O::Protect,
        O::Status(600),
        O::Close(4000),
    ] {
        assert!(!off.continues(Outcome::Unknown(f).failure_class()))
    }
}
