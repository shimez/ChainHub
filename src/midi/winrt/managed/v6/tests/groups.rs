use super::*;

fn binding(n: u8) -> Value {
    json!({"kind":"winrt","endpoint_id":format!("endpoint{n}"),"identity":{
        "kind":"usb_group","instance":format!("instance{n}"),"parent":"USB\\parent",
        "container":id(77),"ump":"shared","transport":id(78),"group":n}})
}
fn config() -> Value {
    let mut v = example();
    for (name, i, n) in [("inputs", 0, 0), ("inputs", 1, 15), ("outputs", 0, 0)] {
        v["midi"][name][i]["binding"] = binding(n);
    }
    v
}
fn parse(v: &Value) -> Check<Model> {
    Model::disk(v.to_string().as_bytes())
}
fn legacy() -> Value {
    let mut b = binding(0);
    b["identity"]["kind"] = json!("usb");
    for k in ["transport", "group"] {
        b["identity"].as_object_mut().unwrap().remove(k);
    }
    b
}
#[test]
fn group_editor_requires_explicit_fresh_selection() {
    let mut old = config();
    old["midi"]["inputs"][0]["binding"] = legacy();
    old["midi"]["inputs"][1]["binding"] = json!({"kind":"reselect"});
    old["midi"]["outputs"][0]["binding"] = legacy();
    let dir = folder(&old);
    let mut e = start(&dir);
    let initial = Disk::load(&dir).unwrap();
    e.manager.edit(|s, _| {
        let rows = [0, 15].map(|group| {
            let name = format!("endpoint{group}");
            Row {
                key: key(
                    Input,
                    &name,
                    Proof::Usb {
                        instance: format!("instance{group}"),
                        parent: "USB\\parent".into(),
                        container: id(77),
                        ump: Some("shared".into()),
                    },
                ),
                container: Some(id(77)),
                usb: Observation {
                    parent: Some("USB\\parent".into()),
                    ump: Some("shared".into()),
                    transport: Some(id(78)),
                    group: Some(group),
                },
            }
        });
        let lane = s.inventory.lane(Input);
        s.publish(
            Midi(Input),
            lane.epoch,
            lane.revision,
            Ok(Snapshot::Ports(rows.into())),
        );
    });
    let ports = search(&mut e);
    assert_eq!(
        ports
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["input"] == true)
            .count(),
        2
    );
    let mut c = change(&e);
    call(&mut e, "config/validate", &c, 200);
    assert_eq!(bytes(&e), initial.bytes);
    select(&mut c, &ports, 0);
    select(&mut c, &ports, 1);
    let fresh = search(&mut e);
    assert!(
        e.request("config/apply", &serde_json::to_vec(&c).unwrap())
            .is_err()
    );
    assert_eq!(bytes(&e), initial.bytes);
    select(&mut c, &fresh, 0);
    select(&mut c, &fresh, 1);
    call(&mut e, "config/apply", &c, 200);
    let saved = Disk::load(&dir).unwrap();
    assert_eq!(
        saved.model.document(None)["midi"]["inputs"],
        config()["midi"]["inputs"]
    );
    assert_eq!(
        fs::read(dir.join(format!("config.pre-midi-group.{}.bak", initial.revision))).unwrap(),
        initial.bytes
    );
    let original_rows = e.manager.edit(|s, _| s.inventory.lane(Input).rows.clone());
    let publish = |rows: Vec<Row>| {
        e.manager.edit(|s, _| {
            let lane = s.inventory.lane(Input);
            s.publish(
                Midi(Input),
                lane.epoch,
                lane.revision,
                Ok(Snapshot::Ports(rows)),
            );
        })
    };
    publish(original_rows[..1].to_vec());
    let mut changed = original_rows.clone();
    changed[0].usb.group = Some(9);
    publish(changed);
    assert_eq!(e.midi_status()["devices"][0]["state_code"], "port_changed");
    publish(original_rows[..1].to_vec());
    assert_eq!(
        e.midi_status()["devices"][1]["state_code"],
        "reconnect_wait"
    );
    let found = search(&mut e);
    assert_eq!(found[0]["registered"], json!(id(1)));
    let view = e.view().unwrap();
    call(
        &mut e,
        "config/reapply",
        &json!({"format":FORMAT,"base":base(&view)}),
        200,
    );
    assert_eq!(bytes(&e), saved.bytes);
    assert!(e.active == saved.model);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn group_roundtrip_conflict_and_prepare() {
    let v = config();
    let model = parse(&v).unwrap();
    assert!(model.has_usb_group() && !model.legacy);
    let out = model.document(None);
    assert!(model == parse(&out).unwrap());
    assert_eq!(out["midi"], v["midi"]);
    let public = model.document(Some(("revision", id(100))));
    assert!(!public.to_string().contains("shared"));
    let dir = folder(&v);
    assert!(crate::midi::Midi::new().prepare(&dir, None, None).is_ok());
    fs::remove_dir_all(dir).unwrap();
    for (path, val) in [
        ("group", json!(0)),
        ("group", json!(-1)),
        ("group", json!(16)),
        ("group", json!("1")),
        ("group", json!(1.2)),
        ("instance", json!("")),
        ("parent", json!("PCI\\a")),
        ("parent", json!("USB\\other")),
        ("container", json!(id(88))),
        ("container", json!(Uuid::nil())),
        ("transport", json!(Uuid::nil())),
        ("transport", json!(LOOP)),
        ("transport", json!(id(99))),
        ("ump", json!(" ")),
        ("unknown", json!(1)),
        ("kind", json!("unknown")),
    ] {
        let mut bad = v.clone();
        bad["midi"]["inputs"][1]["binding"]["identity"][path] = val;
        assert!(parse(&bad).is_err(), "{path}");
    }
    for k in [
        "group",
        "parent",
        "instance",
        "container",
        "ump",
        "transport",
    ] {
        let mut bad = v.clone();
        bad["midi"]["inputs"][0]["binding"]["identity"]
            .as_object_mut()
            .unwrap()
            .remove(k);
        assert!(parse(&bad).is_err());
    }
    for ep in ["endpoint0", "ENDPOINT0", ""] {
        let mut bad = v.clone();
        bad["midi"]["inputs"][1]["binding"]["endpoint_id"] = json!(ep);
        assert!(parse(&bad).is_err());
    }
    let mut mixed = v;
    mixed["midi"]["inputs"][0]["binding"] = legacy();
    assert!(parse(&mixed).is_err());
    mixed["midi"]["inputs"][0]["binding"]["identity"]["ump"] = Value::Null;
    assert!(parse(&mixed).is_err());
    mixed["midi"]["inputs"][0]["binding"]["identity"]["ump"] = json!("separate");
    let other = parse(&mixed).unwrap();
    assert_eq!(other.document(None)["midi"], mixed["midi"]);
}
fn http_config() -> Value {
    let mut v = config();
    v["http"] = json!({"enabled":true,"profiles":[{"id":id(90),"name":"local","origin":"http://127.0.0.1:8080","auth":{"kind":"none"}}],"approvals":[]});
    v["chains"][0]["actions"] = json!([{"kind":"http_request","profile_id":id(90),"method":"GET","path":"/","body":null,"query":[],"headers":[],"timeout_ms":500}]);
    v["midi"]["inputs"].as_array_mut().unwrap().pop();
    v
}
fn edit(confirm: bool) -> http::Edits {
    serde_json::from_value(json!({"enable":false,"profiles":[{"id":id(90),"allow":true,"confirm":confirm,"credential":{"action":"keep"}}]})).unwrap()
}
#[test]
fn group_http_reconfirmation_is_route_scoped() {
    let mut m = parse(&http_config()).unwrap();
    m.raw.confirm_http(id(90)).unwrap();
    let saved = m.document(None);
    let same = parse(&saved).unwrap();
    assert!(
        same.raw
            .clone()
            .validate()
            .unwrap()
            .approved_http(id(90), None)
            .is_some()
    );
    let mut changes = vec![legacy(), binding(1)];
    for (name, val) in [
        ("group", json!(1)),
        ("instance", json!("other")),
        ("parent", json!("USB\\other")),
        ("container", json!(id(99))),
        ("ump", json!("other")),
        ("transport", json!(id(99))),
    ] {
        let mut b = binding(0);
        b["identity"][name] = val;
        changes.push(b);
    }
    let mut ep = binding(0);
    ep["endpoint_id"] = json!("different");
    changes.push(ep);
    for b in changes {
        let mut stale = saved.clone();
        stale["midi"]["inputs"][0]["binding"] = b;
        assert!(parse(&stale).is_err());
        stale["http"]["approvals"] = json!([]);
        let mut next = parse(&stale).unwrap();
        assert!(edit(false).resolve(&mut next.raw, &same.raw).is_err());
        edit(true).resolve(&mut next.raw, &same.raw).unwrap();
        assert!(parse(&next.document(None)).is_ok());
        // Reversing the change includes migration from the old USB representation.
        let mut original = parse(&http_config()).unwrap();
        assert!(edit(false).resolve(&mut original.raw, &next.raw).is_err());
    }
    for kind in ["winrt_manual", "reselect"] {
        let mut v = http_config();
        v["midi"]["inputs"][0]["binding"] = json!({"kind":kind});
        assert!(parse(&v).unwrap().raw.confirm_http(id(90)).is_err());
    }
    let mut v = http_config();
    v["midi"]["inputs"]
        .as_array_mut()
        .unwrap()
        .push(config()["midi"]["inputs"][1].clone());
    for group in [15, 12] {
        v["midi"]["inputs"][1]["binding"]["identity"]["group"] = json!(group);
        let mut next = parse(&v).unwrap();
        edit(false).resolve(&mut next.raw, &m.raw).unwrap();
        assert!(parse(&next.document(None)).is_ok());
        m = next;
    }
}

#[test]
fn mp_c2_http_origin_must_remain_current_after_dispatch() {
    use crate::midi::winrt::short;
    use crate::midi::{Midi as Manager, Router, Step};
    let mut model = parse(&http_config()).unwrap();
    model.raw.confirm_http(id(90)).unwrap();
    let valid = model.raw.clone().validate().unwrap();
    assert!(valid.approved_http(id(90), None).is_some());
    let m = Manager::new();
    let regs = model.registrations(&HashMap::new()).unwrap();
    let row = Row {
        key: key(
            Input,
            "endpoint0",
            Proof::Usb {
                instance: "instance0".into(),
                parent: "USB\\parent".into(),
                container: id(77),
                ump: Some("shared".into()),
            },
        ),
        container: Some(id(77)),
        usb: Observation {
            parent: Some("USB\\parent".into()),
            ump: Some("shared".into()),
            transport: Some(id(78)),
            group: Some(0),
        },
    };
    let publish = |s: &mut State| {
        let lane = s.inventory.lane(Input);
        s.publish(
            Midi(Input),
            lane.epoch,
            lane.revision,
            Ok(Snapshot::Ports(vec![row.clone()])),
        );
    };
    let (generation, stamp) = m.h.edit(|s, t| {
        s.settings = model.raw.midi.clone();
        s.router = Router::prepare(&valid).unwrap();
        assert!(s.apply(regs.clone()));
        let epoch = s.restart(Midi(Input));
        s.signal(Midi(Input), epoch, Event::Complete);
        publish(s);
        let n = s.reserve(id(1), t).unwrap();
        assert!(s.ready(n, t));
        let stamp = s.leases[&n].stamp;
        for _ in 0..2 {
            s.receive(stamp, id(1), short(&[0xc0, 6]).unwrap());
        }
        (s.config, stamp)
    });
    let (step, source) = m.step_source(generation);
    assert!(matches!(step, Step::Request(_, [1, 6, _], 2)));
    let n = source.unwrap();
    assert!(m.input_current(generation, n));
    assert!(!m.input_current(generation + 1, n));
    m.h.edit(|s, _| s.signal(Midi(Input), s.inventory.lane(Input).epoch, Event::Change));
    assert!(!m.input_current(generation, n));
    assert!(matches!(m.step_source(generation).0, Step::Continue));
    m.h.edit(|s, t| {
        publish(s);
        s.invalidate(n);
        s.retired(n, Exit::Released, t);
        let other = s.reserve(id(1), t).unwrap();
        assert!(s.ready(other, t));
        s.receive(stamp, id(1), short(&[0xc0, 7]).unwrap());
        assert!(s.apply(regs));
    });
    assert!(!m.input_current(generation, n));
    assert!(matches!(m.step_source(generation + 1).0, Step::Idle));
}

fn save_doc(dir: &Path, disk: &Disk, v: &Value) -> String {
    store::save(dir, disk, v.to_string().as_bytes(), Inject::None, || Ok(())).unwrap()
}
#[test]
fn group_backup_both_orders_and_combined() {
    let plain = json!(RawConfig::default());
    let mut http = plain.clone();
    http["http"] = http_config()["http"].clone();
    for (first, source, second) in [
        (config(), Backup::MidiGroup, Backup::Http),
        (http, Backup::Http, Backup::MidiGroup),
    ] {
        let dir = folder(&plain);
        let old = Disk::load(&dir).unwrap();
        save_doc(&dir, &old, &first);
        let mid = Disk::load(&dir).unwrap();
        let current = save_doc(&dir, &mid, &http_config());
        let file =
            |kind: Backup, rev: &str| dir.join(format!("config.pre-{}.{rev}.bak", kind.label()));
        assert_eq!(fs::read(file(source, &old.revision)).unwrap(), old.bytes);
        assert_eq!(fs::read(file(second, &mid.revision)).unwrap(), mid.bytes);
        assert!(restore_121(&dir, &current, second, &mid.revision).is_err());
        assert_eq!(Disk::load(&dir).unwrap().revision, current);
        assert_eq!(
            restore_121(&dir, &current, source, &old.revision).unwrap(),
            old.revision
        );
        assert_eq!(Disk::load(&dir).unwrap().bytes, old.bytes);
        assert_eq!(fs::read(file(second, &mid.revision)).unwrap(), mid.bytes);
        fs::remove_dir_all(dir).unwrap();
    }
    let dir = folder(&plain);
    let old = Disk::load(&dir).unwrap();
    save_doc(&dir, &old, &http_config());
    for label in ["http", "midi-group"] {
        assert_eq!(
            fs::read(dir.join(format!("config.pre-{label}.{}.bak", old.revision))).unwrap(),
            old.bytes
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn group_backup_protection_and_races() {
    for inject in [
        Inject::Short,
        Inject::Corrupt,
        Inject::Protection,
        Inject::Conflict,
        Inject::Replace,
        Inject::None,
    ] {
        let dir = folder(&json!(RawConfig::default()));
        let old = Disk::load(&dir).unwrap();
        let bak = dir.join(format!("config.pre-midi-group.{}.bak", old.revision));
        if inject == Inject::None {
            fs::write(&bak, b"preserve").unwrap();
        }
        assert!(
            store::save(&dir, &old, config().to_string().as_bytes(), inject, || Ok(
                ()
            ))
            .is_err()
        );
        if inject == Inject::None {
            assert_eq!(fs::read(&bak).unwrap(), b"preserve");
        }
        let mut expected = old.bytes;
        if inject == Inject::Conflict {
            expected.push(b' ')
        }
        assert_eq!(fs::read(dir.join("config.json")).unwrap(), expected);
        fs::remove_dir_all(dir).unwrap();
    }
}
