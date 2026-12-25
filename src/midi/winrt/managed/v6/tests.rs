use super::super::{
    Exit, Reason, Stage,
    watch::{Event, Recovery, SOURCES, Snapshot, Source::*},
};
use super::*;
mod groups;
mod revision;
#[test]
fn http_approval_tracks_real_winrt_input() {
    let mut v = example();
    let profile = id(90);
    v["http"] = json!({"enabled":true,"approvals":[],"profiles":[{"id":profile,"name":"local","origin":"http://127.0.0.1:8080","auth":{"kind":"none"}}]});
    v["chains"][0]["actions"] = json!([{"kind":"http_request","profile_id":profile,"method":"GET","path":"/","body":null,"query":[],"headers":[],"timeout_ms":3000}]);
    let device = |n: &str| json!({"kind":"winrt","endpoint_id":n,"identity":{"kind":"usb","instance":"midi","parent":"USB\\parent","container":id(77),"ump":n}});
    v["midi"]["inputs"][0]["binding"] = device("device-one");
    let parse = |v: &Value| Model::disk(v.to_string().as_bytes());
    let mut model = parse(&v).unwrap();
    model.raw.confirm_http(profile).unwrap();
    let mut d = model.document(None);
    assert!(
        parse(&d)
            .unwrap()
            .raw
            .validate()
            .unwrap()
            .approved_http(profile, None)
            .is_some()
    );
    for b in [
        device("device-two"),
        json!({"kind":"winrt_manual"}),
        json!({"kind":"reselect"}),
    ] {
        d["midi"]["inputs"][0]["binding"] = b.clone();
        assert!(parse(&d).is_err());
        let mut fresh = d.clone();
        fresh["http"]["approvals"] = json!([]);
        let mut raw = parse(&fresh).unwrap().raw;
        assert_eq!(raw.confirm_http(profile).is_ok(), b["kind"] == "winrt");
    }
}
#[test]
fn http_first_incompatible_save_and_offline_restore() {
    for inject in [
        Inject::Short,
        Inject::Corrupt,
        Inject::Protection,
        Inject::Conflict,
        Inject::Replace,
        Inject::None,
    ] {
        let mut v = json!(RawConfig::default());
        let dir = folder(&v);
        let old = Disk::load(&dir).unwrap();
        v["chains"] = json!([{"id":id(1),"name":"A","retrigger":"ignore","actions":[{"kind":"obs","operation":"pause_record","stop_on_failure":false}]}]);
        let result = store::save(&dir, &old, v.to_string().as_bytes(), inject, || Ok(()));
        let bak = dir.join(format!("config.pre-http.{}.bak", old.revision));
        if inject == Inject::None {
            let next = result.unwrap();
            assert_eq!(fs::read(&bak).unwrap(), old.bytes);
            assert!(restore_121(&dir, &old.revision, Backup::Http, &old.revision).is_err());
            assert_eq!(
                restore_121(&dir, &next, Backup::Http, &old.revision).unwrap(),
                old.revision
            );
            assert_eq!(fs::read(&bak).unwrap(), old.bytes);
        } else {
            assert!(result.is_err())
        }
        let mut expected = old.bytes;
        if inject == Inject::Conflict {
            expected.push(b' ')
        }
        assert_eq!(fs::read(dir.join("config.json")).unwrap(), expected);
        fs::remove_dir_all(dir).unwrap();
    }
}
fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn example() -> Value {
    let mut v = json!(RawConfig::default());
    v["midi"] = json!({"enabled":true,"inputs":[
        {"id":id(1),"name":"パッド","binding":{"kind":"interface","path":"usb-in"},"route":{"mode":"filtered","output_id":id(3)}},
        {"id":id(2),"name":"キーボード","binding":{"kind":"manual"},"route":{"mode":"full","output_id":id(3)}}],
        "outputs":[{"id":id(3),"name":"シンセ","binding":{"kind":"pnp","instance_id":"midi","container_id":id(77),"port_key":"out"}}],
        "default_output_id":id(3)});
    let action = |output: Value| {
        json!({"kind":"midi","message":"program_change","output":output,
        "channel":{"source":"fixed","value":{"type":"int32","value":1}},
        "program":{"source":"input_argument","index":2,"convert":{"kind":"linear","from":"int32","to":"int32","in_min":0,"in_max":127,"out_start":127,"out_end":0}}})
    };
    v["chains"] = json!([{"id":id(4),"name":"Program","retrigger":"ignore","actions":[
        action(json!({"mode":"default"})),action(json!({"mode":"device","output_id":id(3)})),
        {"kind":"osc","address":"/after","arguments":[]}]}]);
    v["triggers"] = json!([{"id":id(5),"name":"選択","enabled":true,"chain_id":id(4),"match":{
        "mode":"midi","input_id":id(1),"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}}}]);
    v
}
fn folder(v: &Value) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chainhub-v3-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("config.json"), format!("  {v}\r\n")).unwrap();
    dir
}
fn key(dir: Direction, name: &str, proof: Proof) -> Key {
    Key {
        direction: dir,
        id: name.into(),
        proof,
    }
}
fn usb(dir: Direction, name: &str) -> Key {
    key(
        dir,
        name,
        Proof::Usb {
            instance: "midi".into(),
            container: id(77),
            parent: "USB\\parent".into(),
            ump: Some(format!("ump-{name}")),
        },
    )
}
fn catalog() -> Vec<(Key, &'static str)> {
    vec![
        (usb(Input, "usb-in"), "USB Pad"),
        (key(Input, "manual-in", Proof::Manual), "Keyboard"),
        (usb(Output, "usb-out"), "USB Synth"),
    ]
}
fn settle(editor: &Editor) {
    editor.manager.edit(|s, now| {
        for src in SOURCES {
            let lane = s.inventory.get(src);
            if lane.recovery != Recovery::Available {
                continue;
            }
            if lane.epoch == 0 || lane.stopped {
                let epoch = s.restart(src);
                s.signal(src, epoch, Event::Complete);
            }
            let lane = s.inventory.get(src);
            let snap = match src {
                Midi(dir) => Snapshot::Ports(
                    catalog()
                        .into_iter()
                        .filter(|(k, _)| k.direction == dir)
                        .map(|(key, _)| Row {
                            usb: Observation::default(),
                            key,
                            container: None,
                        })
                        .collect(),
                ),
                Bluetooth => Snapshot::BluetoothDevices(vec![]),
            };
            s.publish(src, lane.epoch, lane.revision, Ok(snap))
        }
        for serial in s
            .leases
            .iter()
            .filter_map(|(&n, l)| l.invalid.then_some(n))
            .collect::<Vec<_>>()
        {
            s.retired(serial, Exit::Released, now)
        }
        for uid in s.regs.iter().map(|r| r.id).collect::<Vec<_>>() {
            if let Some(serial) = s.reserve(uid, now) {
                assert!(s.ready(serial, now))
            }
        }
    })
}
fn start(dir: &Path) -> Editor {
    let names = catalog()
        .into_iter()
        .map(|(k, n)| ((k.direction, k.id), n.to_owned()))
        .collect();
    let editor = Editor::start(dir.into(), Shared::new(), names).unwrap();
    settle(&editor);
    editor
}
fn base(v: &Value) -> Value {
    json!({"generation":v["generation"],"revision":v["revision"]})
}
fn change(e: &Editor) -> Value {
    let v = e.view().unwrap();
    json!({"format":FORMAT,"base":base(&v),"config":v["config"],"secret":{"action":"keep"}})
}
fn call(e: &mut Editor, path: &str, data: &Value, expected: u16) -> Value {
    let (code, reply) = e
        .request(path, &serde_json::to_vec(data).unwrap())
        .unwrap_or_else(Error::reply);
    assert_eq!(code, expected, "{path}: {}", reply["error"]);
    assert!(!reply.to_string().contains("password_dpapi"));
    reply
}
fn search(e: &mut Editor) -> Value {
    let q = json!({"format":FORMAT,"base":base(&e.view().unwrap()),"inputs":[id(1),id(2)],"outputs":[id(3)]});
    call(e, "midi/devices", &q, 200)
}
fn select(c: &mut Value, ports: &Value, n: usize) {
    let p = &ports[n];
    let d = &mut c["config"]["midi"][if n == 2 { "outputs" } else { "inputs" }]
        [if n == 2 { 0 } else { n }];
    d["binding"] =
        json!({"kind":p["binding"]["kind"],"token":p["tokens"][d["id"].as_str().unwrap()]});
}
fn bytes(e: &Editor) -> Vec<u8> {
    fs::read(e.folder.join("config.json")).unwrap()
}
fn backup(e: &Editor, original: &[u8]) -> PathBuf {
    e.folder.join(format!(
        "config.pre-4.1.{}.bak",
        startup::revision(original).unwrap()
    ))
}
#[test]
fn independent_queue_peaks_follow_input_connections() {
    use crate::midi::winrt::{Sink, short};
    let dir = folder(&example());
    let mut e = start(&dir);
    let ports = search(&mut e);
    let mut c = change(&e);
    for n in 0..3 {
        select(&mut c, &ports, n);
    }
    call(&mut e, "config/apply", &c, 200);
    settle(&e);
    let attach = |n| {
        let (mut sink, rx) = Sink::new();
        e.manager.edit(|s, _| {
            let stamp = e.active_stamp(s, id(n), Input).unwrap();
            s.leases
                .get_mut(&stamp.serial)
                .unwrap()
                .attach_input(&mut sink);
            (stamp, sink, rx)
        })
    };
    let (first, a, rx_a) = attach(1);
    let (_, b, rx_b) = attach(2);
    let peaks = || {
        let v = e.midi_status();
        [0, 1, 2].map(|i| v["devices"][i]["peak"].as_u64().unwrap())
    };
    assert_eq!(peaks(), [0, 0, 0]);
    for _ in 0..7 {
        a.capture(|| short(&[0xf8]));
    }
    for _ in 0..2 {
        b.capture(|| short(&[0xf8]));
    }
    e.manager.edit(|s, now| {
        let out = e.active_stamp(s, id(3), Output).unwrap();
        for n in 0..4 {
            s.action(out, n, short(&[0xc0, 1]).unwrap(), now).unwrap();
        }
        assert!(s.apply(s.regs.clone()));
    });
    drop((rx_a, rx_b));
    assert_eq!(peaks(), [7, 2, 4]);
    e.manager.edit(|s, now| {
        let retained = e.active_stamp(s, id(1), Input).unwrap();
        assert_ne!(retained.config, first.config);
        assert_eq!(retained.connection, first.connection);
        s.retired(first.serial, Exit::Released, now);
    });
    settle(&e);
    let (next, fresh, _rx) = attach(1);
    assert_ne!(next.connection, first.connection);
    a.capture(|| unreachable!("old connection"));
    assert_eq!(peaks(), [0, 2, 4]);
    fresh.capture(|| short(&[0xf8]));
    assert_eq!(peaks(), [1, 2, 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn staged_round_trip() {
    let dir = folder(&example());
    let mut e = start(&dir);
    let original = bytes(&e);
    let old = e.active.raw.clone();
    assert!(
        e.manager
            .edit(|s, _| s.regs.is_empty() && s.leases.is_empty())
    );
    let mut c = change(&e);
    call(&mut e, "config/validate", &c, 200);
    assert!(bytes(&e) == original && !backup(&e, &original).exists());
    let ports = search(&mut e);
    select(&mut c, &ports, 0);
    call(&mut e, "config/apply", &c, 200);
    assert!(fs::read(backup(&e, &original)).unwrap() == original);
    e = start(&dir);
    assert!(e.active.raw == old);
    assert!(
        e.manager
            .edit(|s, _| s.regs.len() == 1 && s.regs[0].id == id(1) && s.leases.len() == 1)
    );
    e.manager.edit(|s, now| {
        let input = e.active_stamp(s, id(1), Input).unwrap();
        assert!(e.active_stamp(s, id(2), Input).is_none());
        assert!(
            e.active_stamp(s, e.active.raw.midi.default_output_id.unwrap(), Output)
                .is_none()
        );
        assert!(
            e.active_stamp(
                s,
                e.active.raw.midi.inputs[0].destination().unwrap(),
                Output
            )
            .is_none()
        );
        // Also inject an invalid stamp into E's admission boundary.
        let unavailable = super::super::Stamp {
            serial: 0,
            connection: 0,
            config: s.config,
        };
        let msg = super::super::super::short(&[0xc0, 1]).unwrap();
        assert!(s.action(unavailable, 1, msg, now).is_none());
        s.route(unavailable, msg, vec![id(4)], Some(input));
        assert!(s.starts.is_empty());
        s.route(input, msg, vec![], Some(unavailable));
        s.route(input, msg, vec![id(4)], None);
        assert_eq!((s.drops.forward, s.drops.action, s.starts.len()), (1, 1, 1));
    });
    let mut c = change(&e);
    let ports = search(&mut e);
    select(&mut c, &ports, 1);
    select(&mut c, &ports, 2);
    call(&mut e, "config/apply", &c, 200);
    settle(&e);
    assert_eq!(e.manager.edit(|s, _| s.leases.len()), 3);
    e = start(&dir);
    assert!(e.active.raw == old);
    assert_eq!(e.manager.edit(|s, _| s.leases.len()), 2);
    e.manager.edit(|s, now| {
        let serial = s
            .leases
            .values()
            .find(|l| l.reg.id == id(3))
            .unwrap()
            .stamp
            .serial;
        s.signal(Midi(Output), 1, Event::Removed("usb-out".into()));
        s.retired(serial, Exit::Released, now);
        let l = s.inventory.lane(Output);
        s.publish(
            Midi(Output),
            l.epoch,
            l.revision,
            Ok(Snapshot::Ports(vec![])),
        );
    });
    let mut c = change(&e);
    c["config"]["midi"]["outputs"][0]["name"] = json!("offline");
    call(&mut e, "config/apply", &c, 200);
    assert_eq!(e.manager.edit(|s, _| s.leases.len()), 1);
    assert!(fs::read(backup(&e, &original)).unwrap() == original);
    assert_eq!(e.view().unwrap()["config"]["schema_version"], 1);
}
#[test]
fn strict_read_and_old_product_rejection() {
    let old = example();
    let mut v = old.clone();
    v.as_object_mut().unwrap().remove("midi");
    v["triggers"] = json!([]);
    v["chains"] = json!([]);
    assert!(!Model::disk(v.to_string().as_bytes()).unwrap().legacy);
    for legacy in [
        &old["midi"]["inputs"][0],
        &old["midi"]["inputs"][1],
        &old["midi"]["outputs"][0],
    ] {
        v["midi"] = json!({"enabled":false,"inputs":[],"outputs":[{"id":id(3),"name":"old","binding":legacy["binding"]}],"default_output_id":null});
        let dir = folder(&v);
        let e = start(&dir);
        assert!(e.active.legacy && e.active.bindings[&id(3)] == Binding::Reselect);
        assert!(e.manager.edit(|s, _| s.regs.is_empty()));
        assert!(bytes(&e) == format!("  {v}\r\n").as_bytes());
    }
    for b in [
        Binding::Reselect,
        Binding::Manual,
        Binding::Auto(usb(Output, "usb-out")),
        Binding::Auto(key(
            Output,
            "ble",
            Proof::Ble {
                aep: "paired".into(),
                container: id(9),
                address: 123,
            },
        )),
        Binding::Auto(key(
            Output,
            "loop",
            Proof::Loop {
                pair: id(9),
                a: true,
            },
        )),
        Binding::Auto(key(
            Output,
            "pci",
            Proof::Other {
                instance: "PCI\\device".into(),
                function: "out".into(),
            },
        )),
    ] {
        let mut m = Model::disk(v.to_string().as_bytes()).unwrap();
        m.bindings.insert(id(3), b.clone());
        let doc = m.document(None);
        let dir = folder(&doc);
        let disk = Disk::load(&dir).unwrap();
        assert!(disk.model.bindings[&id(3)] == b);
        assert!(startup::load(&dir).is_err());
        assert!(startup::read(&dir).is_err());
        assert!(startup::prepare_apply(&dir, &disk.revision, None, |_| Ok(())).is_err());
        let blank = json!(RawConfig::default()).to_string();
        assert!(
            startup::prepare_apply(
                &dir,
                &disk.revision,
                Some(startup::Edit {
                    config: blank.clone(),
                    secret: SecretEdit::Delete {}
                }),
                |_| Ok(())
            )
            .is_err()
        );
        assert!(startup::save(&dir, &blank).is_err());
        assert!(fs::read(dir.join("config.json")).unwrap() == disk.bytes);
        let mut mixed = old.clone();
        mixed["midi"]["outputs"] = doc["midi"]["outputs"].clone();
        let mixed = Model::disk(mixed.to_string().as_bytes()).unwrap();
        assert!(
            mixed.legacy
                && mixed.bindings[&id(1)] == Binding::Reselect
                && mixed.bindings[&id(3)] == b
        );
    }
    for invalid in [
        json!({"schema_version":2}),
        json!({"extra":true}),
        json!({"midi":null}),
        json!({"chains":[{"id":id(4),"name":"old","retrigger":"ignore","actions":[{"kind":"obs","operation":"set_input_mute","input_name":{"source":"input_argument","index":1},"muted":{"source":"fixed","value":{"type":"bool","value":true}}}]}]}),
    ] {
        let mut doc = old.clone();
        doc.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        assert!(Model::disk(doc.to_string().as_bytes()).is_err())
    }
    assert!(
        Model::disk(
            old.to_string()
                .replacen('{', "{\"schema_version\":1,", 1)
                .as_bytes()
        )
        .is_err()
    );
}
#[test]
fn backup_faults_and_delete_all() {
    for fault in [
        Inject::Short,
        Inject::Corrupt,
        Inject::Protection,
        Inject::Conflict,
        Inject::Replace,
        Inject::None,
    ] {
        let mut e = start(&folder(&example()));
        let old = bytes(&e);
        let bak = backup(&e, &old);
        let mut c = change(&e);
        c["config"]["midi"]["outputs"] = json!([]);
        call(&mut e, "config/apply", &c, 422);
        c["config"]["midi"] = json!(RawConfig::default().midi);
        call(&mut e, "config/apply", &c, 422);
        c["config"]["chains"] = json!([]);
        c["config"]["triggers"] = json!([]);
        assert!(!bak.exists());
        e.inject = fault;
        if fault != Inject::None {
            call(
                &mut e,
                "config/apply",
                &c,
                if fault == Inject::Conflict { 409 } else { 500 },
            );
            let mut expected = old.clone();
            if fault == Inject::Conflict {
                expected.push(b' ')
            }
            assert!(bytes(&e) == expected && e.generation == 1 && e.active.legacy);
            e.inject = Inject::None;
            if fault == Inject::Conflict {
                continue;
            }
            if fault != Inject::Replace {
                let before = fs::read(&bak).unwrap();
                call(&mut e, "config/apply", &c, 500);
                assert!(bytes(&e) == old && before == fs::read(&bak).unwrap());
                continue;
            }
        }
        call(&mut e, "config/apply", &c, 200);
        let mut e = start(&e.folder);
        assert!(e.active.bindings.is_empty());
        let p = search(&mut e);
        let mut c = change(&e);
        let uid = p[0]["newId"].as_str().unwrap();
        c["config"]["midi"]["inputs"] = json!([{"id":uid,"name":"new","route":{"mode":"off"},"binding":{"kind":"auto","token":p[0]["tokens"][uid]}}]);
        call(&mut e, "config/apply", &c, 200);
        assert!(fs::read(&bak).unwrap() == old);
    }
}
#[tokio::test]
async fn credential_protection_pending_restore() {
    let password = Uuid::new_v4().to_string();
    let protected = chainhub::obs::protect(RawConfig::default().obs.endpoint(), password.clone())
        .await
        .unwrap();
    let mut doc = example();
    doc["obs"]["password_dpapi"] = json!(protected);
    let mut e = start(&folder(&doc));
    let original = bytes(&e);
    let bak = backup(&e, &original);
    let acl = store::security(&fs::File::open(e.folder.join("config.json")).unwrap()).unwrap();
    let mut c = change(&e);
    assert!(!c.to_string().contains(&protected.0) && !c.to_string().contains(&password));
    c["config"]["obs"]["port"] = json!(4456);
    call(&mut e, "config/apply", &c, 422);
    assert!(!bak.exists());
    let c = change(&e);
    e.inject = Inject::Switch;
    let response = call(&mut e, "config/apply", &c, 409);
    assert_eq!(response["saved"], true);
    let view = e.view().unwrap();
    assert!(
        view["pending"] == true
            && view["generation"] == 1
            && view["revision"] == response["revision"]
    );
    assert!(
        !view.to_string().contains(&protected.0)
            && !bytes(&e)
                .windows(password.len())
                .any(|s| s == password.as_bytes())
    );
    assert!(Disk::load(&e.folder).unwrap().model.raw.obs.password_dpapi == Some(protected.clone()));
    assert!(store::security(&fs::File::open(&bak).unwrap()).unwrap() == acl);
    assert!(fs::read(&bak).unwrap() == original);
    println!(
        "V3 C-L01: original and backup byte-for-byte equal; owner/group/DACL descriptor equal; DPAPI ciphertext preserved, secret absent from DTO"
    );
    e.inject = Inject::None;
    call(
        &mut e,
        "config/reapply",
        &json!({"format":FORMAT,"base":base(&view)}),
        200,
    );
    assert_eq!(e.view().unwrap()["pending"], false);
    for secret in [
        json!({"action":"replace","password":Uuid::new_v4()}),
        json!({"action":"delete"}),
    ] {
        let mut c = change(&e);
        c["secret"] = secret.clone();
        call(&mut e, "config/apply", &c, 200);
        e = start(&e.folder);
        assert!(e.active.raw.obs.password_dpapi != Some(protected.clone()));
        assert_eq!(
            e.active.raw.obs.password_dpapi.is_none(),
            secret["action"] == "delete"
        );
        assert!(fs::read(&bak).unwrap() == original);
    }
    let copy = folder(&json!(RawConfig::default()));
    fs::copy(&bak, copy.join("config.json")).unwrap();
    assert!(startup::load(&copy).unwrap().config().obs.password_dpapi == Some(protected));
}
#[test]
fn versions_and_selection_fences() {
    let mut e = start(&folder(&example()));
    let original = bytes(&e);
    let c = change(&e);
    for version in [Some("midi_v5"), Some("midi_v7"), None] {
        for path in [
            "config/validate",
            "config/apply",
            "config/reapply",
            "midi/connect",
        ] {
            let mut bad = match path {
                "config/reapply" => json!({"base":c["base"]}),
                "midi/connect" => {
                    json!({"generation":1,"revision":c["base"]["revision"],"id":id(1)})
                }
                _ => c.clone(),
            };
            if let Some(v) = version {
                bad["format"] = json!(v);
            } else {
                bad.as_object_mut().unwrap().remove("format");
            }
            call(&mut e, path, &bad, 400);
        }
    }
    for name in ["inputs", "outputs", "enabled", "default_output_id"] {
        let mut bad = c.clone();
        bad["config"]["midi"].as_object_mut().unwrap().remove(name);
        call(&mut e, "config/apply", &bad, 400);
    }
    for (field, value) in [("generation", json!(0)), ("revision", json!("stale"))] {
        let mut bad = c.clone();
        bad["base"][field] = value;
        call(&mut e, "config/apply", &bad, 409);
    }
    for group in ["inputs", "outputs"] {
        let mut bad = c.clone();
        bad["config"]["midi"]["inputs"][1]["binding"] =
            c["config"]["midi"][group][0]["binding"].clone();
        call(&mut e, "config/apply", &bad, 409);
    }
    let ports = search(&mut e);
    let mut selected = c.clone();
    select(&mut selected, &ports, 0);
    for n in [0, 2] {
        let mut bad = selected.clone();
        bad["config"]["midi"]["inputs"][1]["binding"] =
            json!({"kind":"auto","token":ports[n]["tokens"][id(2).to_string()]});
        call(&mut e, "config/apply", &bad, if n == 0 { 422 } else { 409 });
    }
    let mut bad = c.clone();
    bad["config"]["midi"]["inputs"][1]["binding"] =
        selected["config"]["midi"]["inputs"][0]["binding"].clone();
    call(&mut e, "config/apply", &bad, 409);
    search(&mut e);
    call(&mut e, "config/apply", &selected, 409);
    select(&mut selected, &search(&mut e), 0);
    for (_, p) in e.search.tokens.values_mut() {
        p.expires = Instant::now();
    }
    call(&mut e, "config/apply", &selected, 409);
    select(&mut selected, &search(&mut e), 0);
    e.manager
        .edit(|s, _| s.signal(Midi(Input), 1, Event::Change));
    call(&mut e, "config/apply", &selected, 409);
    let mut restarted = start(&e.folder);
    let mut after = change(&restarted);
    after["config"]["midi"]["inputs"][0]["binding"] =
        selected["config"]["midi"]["inputs"][0]["binding"].clone();
    call(&mut restarted, "config/apply", &after, 409);
    assert!(bytes(&e) == original && !backup(&e, &original).exists());
}
#[test]
fn real_replace_denial_and_lost_response() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut e = start(&folder(&example()));
    let file = e.folder.join("config.json");
    let original = bytes(&e);
    let bak = backup(&e, &original);
    let c = change(&e);
    // Sharing without FILE_SHARE_DELETE allows validation but denies rename.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    call(&mut e, "config/apply", &c, 500);
    assert!(bytes(&e) == original && e.generation == 1);
    assert!(fs::read(&bak).unwrap() == original);
    drop(lock);
    let created = fs::metadata(&bak).unwrap().created().unwrap();
    drop(call(&mut e, "config/apply", &c, 200));
    let view = e.view().unwrap();
    assert!(
        view["generation"] == 2
            && view["pending"] == false
            && view["revision"] != c["base"]["revision"]
    );
    call(&mut e, "config/apply", &c, 409);
    assert!(
        fs::read(&bak).unwrap() == original
            && fs::metadata(bak).unwrap().created().unwrap() == created
    );
    println!(
        "V3 C-L01: Windows rename denied; unchanged generation and bytes; retry reused original; GET after lost reply; stale replay rejected"
    );
}
#[test]
fn cycle_and_identity_checks() {
    for mode in ["full", "filtered"] {
        let mut v = example();
        v["midi"]["inputs"][0]["route"]["mode"] = json!(mode);
        let mut m = Model::disk(v.to_string().as_bytes()).unwrap();
        for a in [true, false] {
            for b in [true, false] {
                m.bindings.insert(
                    id(1),
                    Binding::Auto(key(Input, "in", Proof::Loop { pair: id(9), a })),
                );
                m.bindings.insert(
                    id(3),
                    Binding::Auto(key(Output, "out", Proof::Loop { pair: id(9), a: b })),
                );
                let bytes = m.document(None).to_string();
                if a == b {
                    Model::disk(bytes.as_bytes()).unwrap();
                } else {
                    assert!(
                        matches!(Model::disk(bytes.as_bytes()),Err(Error::Config(e)) if e.path=="midi.inputs[0].route")
                    );
                }
            }
        }
        let mut doc = m.document(None);
        for identity in [
            json!({"kind":"ble","aep_id":"test","address":123,"address_type":"random","container":id(1)}),
            json!({"kind":"ble","aep_id":"test","address":123,"container":id(1)}),
            json!({"kind":"usb","instance":"test","container":id(1),"parent":""}),
            json!({"kind":"loopback","transport":id(10),"association":id(1),"side":"A"}),
            json!({"kind":"other","instance":"BLE","function":"x"}),
        ] {
            doc["midi"]["inputs"][0]["binding"]["identity"] = identity;
            assert!(Model::disk(doc.to_string().as_bytes()).is_err())
        }
    }
}
#[test]
fn ble_selection_recheck_and_diagnostics() {
    let mut e = start(&folder(&example()));
    let mut device = Aep {
        id: "paired".into(),
        container: id(8),
        address: 123,
        kind: AddressType::Public,
        paired: true,
        connected: true,
    };
    let publish = |s: &mut State, devices: Vec<Aep>| {
        let lane = s.inventory.get(Bluetooth);
        s.publish(
            Bluetooth,
            lane.epoch,
            lane.revision,
            Ok(Snapshot::BluetoothDevices(devices)),
        );
    };
    let rows = || {
        vec![Row {
            usb: Observation::default(),
            key: key(Input, "ble-input", Proof::Manual),
            container: Some(id(8)),
        }]
    };
    e.manager.edit(|s, _| {
        let lane = s.inventory.lane(Input);
        s.publish(
            Midi(Input),
            lane.epoch,
            lane.revision,
            Ok(Snapshot::Ports(rows())),
        );
        publish(s, vec![device.clone()])
    });
    let mut c = change(&e);
    let ports = search(&mut e);
    assert_eq!(ports[0]["binding"]["kind"], "auto");
    select(&mut c, &ports, 0);
    call(&mut e, "config/validate", &c, 200);
    device.connected = false;
    e.manager.edit(|s, _| publish(s, vec![device.clone()]));
    call(&mut e, "config/apply", &c, 409);
    assert!(
        !search(&mut e)
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["input"] == true)
    );
    device.connected = true;
    e.manager.edit(|s, _| publish(s, vec![device.clone()]));
    select(&mut c, &search(&mut e), 0);
    call(&mut e, "config/apply", &c, 200);
    device.connected = false;
    e.manager.edit(|s, _| {
        let lane = s.inventory.lane(Input);
        s.publish(
            Midi(Input),
            lane.epoch,
            lane.revision,
            Ok(Snapshot::Ports(rows())),
        );
        publish(s, vec![device.clone()])
    });
    assert_eq!(
        e.status()["midi"]["devices"][0]["state"],
        "Windows の接続復帰待ち"
    );
    e.manager
        .edit(|s, _| publish(s, vec![device.clone(), device.clone()]));
    assert_eq!(e.status()["midi"]["devices"][0]["state"], "候補が複数");
    device.kind = AddressType::Random;
    e.manager.edit(|s, _| publish(s, vec![device]));
    assert_eq!(e.status()["midi"]["devices"][0]["state"], "識別情報不足");
    assert!(!e.view().unwrap().to_string().contains("ble-input"));
}
#[test]
fn manual_once_and_watcher_recovery() {
    let mut e = start(&folder(&example()));
    let mut c = change(&e);
    let ports = search(&mut e);
    select(&mut c, &ports, 1);
    select(&mut c, &ports, 2);
    e.inject = Inject::Expired;
    call(&mut e, "config/apply", &c, 409);
    assert!(e.manager.edit(|s, _| s.regs.is_empty()));
    e.inject = Inject::None;
    let base = base(&e.view().unwrap());
    call(
        &mut e,
        "config/reapply",
        &json!({"format":FORMAT,"base":base}),
        200,
    );
    settle(&e);
    assert!(e.manager.edit(|s, _| s.leases.len() == 1));
    let ports = search(&mut e);
    let mut req = json!({"format":FORMAT,"revision":base["revision"],"generation":e.generation,"id":id(2),"token":ports[1]["tokens"][id(2).to_string()]});
    call(&mut e, "midi/connect", &req, 200);
    settle(&e);
    call(&mut e, "midi/connect", &req, 409);
    assert!(e.manager.edit(|s, _| s.leases.len() == 2));
    req["id"] = json!(id(3));
    req.as_object_mut().unwrap().remove("token");
    for (stage, expected) in [(Stage::Enumerate, 200), (Stage::Close, 409)] {
        e.manager.edit(|s, now| {
            let src = Midi(Output);
            let epoch = s.inventory.get(src).epoch;
            s.signal(src, epoch, Event::Stopped);
            let serial = s
                .leases
                .values()
                .find(|l| l.reg.id == id(3))
                .unwrap()
                .stamp
                .serial;
            s.retired(serial, Exit::Released, now);
            s.watch_finished(src, Err(stage.fault(Reason::Other)))
        });
        call(&mut e, "midi/connect", &req, expected);
        settle(&e);
        assert_eq!(
            e.manager.edit(|s, _| s.leases.len()),
            if expected == 200 { 2 } else { 1 }
        );
    }
}
#[tokio::test]
async fn isolated_http() {
    use hyper::service::Service;
    use hyper_util::{rt::TokioIo, service::TowerToHyperService};
    let dir = folder(&example());
    let (cold, rig) = revision::cold(&dir);
    rig.browser();
    let editor = Arc::new(Mutex::new(cold));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let token = Uuid::new_v4();
    let app = crate::webui::isolated_editor(host.clone(), token, routes(editor.clone()));
    let service = TowerToHyperService::new(app);
    let candidate = change(&editor.lock().unwrap());
    for (method, path, data, status) in [
        ("GET", "config", Value::Null, 200),
        (
            "POST",
            "config/apply",
            json!({"format":"midi_v5","base":{"generation":1,"revision":"x"},"secret":{"action":"keep"},"config":{}}),
            400,
        ),
        ("POST", "config/validate", candidate, 200),
    ] {
        let body = if data.is_null() {
            String::new()
        } else {
            data.to_string()
        };
        let request = hyper::Request::builder()
            .uri(format!("/api/{path}"))
            .method(method)
            .header("Host", &host)
            .header("Origin", format!("http://{host}"))
            .header("Authorization", format!("Bearer {token}"))
            .body(axum::body::Body::from(body))
            .unwrap();
        assert_eq!(service.call(request).await.unwrap().status(), status);
    }
    rig.idle();
    // Optional browser driver runs only against this disposable, authenticated
    // session. The URL never appears in output, command lines or screenshots.
    if std::env::var_os("CHAINHUB_V3_BROWSER").is_none() {
        return;
    }
    let driver = tokio::task::spawn_blocking(move || {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let mut child = Command::new("node")
            .arg("target/41f/revision1/browser.cjs")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "http://{host}/#{token}").unwrap();
        child.wait().unwrap()
    });
    let serve = async {
        let mut pending_test = false;
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let service = service.clone();
            let editor = editor.clone();
            {
                let mut e = editor.lock().unwrap();
                if !pending_test && e.generation == 3 {
                    e.inject = Inject::Switch;
                    pending_test = true;
                } else if e.pending.is_some() {
                    e.inject = Inject::None;
                }
            }
            tokio::spawn(async move {
                let _ = hyper::server::conn::http1::Builder::new()
                    .keep_alive(false)
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    };
    tokio::select! {
        _=serve=>unreachable!(),
        result=driver=>assert!(result.unwrap().success())
    }
}
