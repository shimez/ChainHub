use super::*;
use crate::midi::winrt::tests::MATRIX;
use std::time::Duration;

#[tokio::test]
async fn pair_pending_secret_and_grant() {
    for classified in [false, true] {
        pending_secret(classified).await;
    }
}
async fn pending_secret(classified: bool) {
    let (m, dir) = cold();
    let path = dir.join("config.json");
    let profile = Uuid::new_v4();
    let output = Uuid::new_v4();
    let mut seed = json!(RawConfig::default());
    seed["midi"]["outputs"] =
        json!([{"id":output,"name":"test","binding":{"kind":"winrt_manual"}}]);
    fs::write(&path, seed.to_string()).unwrap();
    let cap = Capability::Http {
        keyboard_confirmed: false,
        pair: true,
        layout: classified,
    };
    let old = Capability::Http {
        keyboard_confirmed: false,
        pair: false,
        layout: false,
    };
    let view = || m.inspect_for("config", &[], Instant::now(), cap).1;
    let mut doc = view()["config"].clone();
    doc["http"] = json!({"enabled":true,"approvals":[],"profiles":[{"id":profile,"name":"local","origin":"http://127.0.0.1:8080","auth":{"kind":"none"}}]});
    doc["chains"] = json!([{"id":Uuid::new_v4(),"name":"network","retrigger":"ignore","actions":[{"kind":"http_request","profile_id":profile,"method":"GET","path":"/","body":null,"query":[],"headers":[],"timeout_ms":500}]}]);
    let edit = |document: &Value, confirm: bool, secret| {
        Edit{
        config:json!({"document":document,"edits":{"enable":confirm,"profiles":[{"id":profile,"credential":{"action":if confirm{"delete"}else{"keep"}},"allow":true,"confirm":confirm}]}}).to_string(),secret
    }
    };
    let rev = view()["revision"].as_str().unwrap().to_owned();
    let (_, base) = m
        .prepare_for(
            &dir,
            Some(&rev),
            Some(edit(&doc, true, SecretEdit::Keep {})),
            cap,
        )
        .unwrap();
    assert!(m.activate(None));
    let saved = fs::read(&path).unwrap();
    doc["midi"] = view()["config"]["midi"].clone();
    let n = json!({"source":"fixed","value":{"type":"int32","value":1}});
    doc["chains"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"pair","retrigger":"ignore","actions":[{"kind":"midi","message":"note_on_off","channel":n,"note":n,"velocity":n,"hold_ms":250,"output":{"mode":"device","output_id":output}}]}));
    if classified {
        doc["list_layout"] = json!({"chains":{"folders":[],"unfiled":[doc["chains"][1]["id"],doc["chains"][0]["id"]]}});
        for pair in [true, false] {
            let partial = Capability::Http {
                pair,
                layout: !pair,
                keyboard_confirmed: false,
            };
            assert!(
                m.prepare_for(
                    &dir,
                    Some(&base),
                    Some(edit(&doc, false, SecretEdit::Delete {})),
                    partial
                )
                .is_err()
            );
            assert_eq!(fs::read(&path).unwrap(), saved);
        }
        let mut invalid = doc.clone();
        invalid["list_layout"]["chains"]["unfiled"] = json!([]);
        assert!(
            m.prepare_for(
                &dir,
                Some(&base),
                Some(edit(&invalid, false, SecretEdit::Delete {})),
                cap
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
    for (c, r, invalid) in [(old, &base, false), (cap, &rev, false), (cap, &base, true)] {
        let mut v = doc.clone();
        if invalid {
            v["chains"][1]["actions"][0]["hold_ms"] = json!(-1);
        }
        assert!(
            m.prepare_for(
                &dir,
                Some(r),
                Some(edit(&v, false, SecretEdit::Delete {})),
                c
            )
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
    let synthetic = Uuid::new_v4().to_string();
    let secret = serde_json::from_value(json!({"action":"replace","password":synthetic})).unwrap();
    let (_, next) = m
        .prepare_for(&dir, Some(&base), Some(edit(&doc, false, secret)), cap)
        .unwrap();
    m.discard();
    let pending = view();
    assert_eq!(pending["config"]["list_layout"], doc["list_layout"]);
    assert!(pending["applied"].get("list_layout").is_none());
    assert_eq!(pending["pending"], true);
    assert_eq!(pending["credential"], "set");
    assert_eq!(pending["applied_credential"], "unset");
    assert_eq!(pending["config"]["chains"].as_array().unwrap().len(), 2);
    assert_eq!(pending["applied"]["chains"].as_array().unwrap().len(), 1);
    for k in ["config", "applied"] {
        assert_eq!(pending[k]["http"]["profiles"][0]["allowed"], true);
    }
    assert!(!pending.to_string().contains(&synthetic));
    assert!(!pending.to_string().contains("password_dpapi"));
    assert!(!fs::read_to_string(&path).unwrap().contains(&synthetic));
    assert!(m.prepare_for(&dir, Some(&next), None, old).is_err());
    assert_eq!(Disk::load(&dir).unwrap().revision, next);
    m.prepare_for(&dir, Some(&next), None, cap).unwrap();
    assert!(m.activate(None));
    let active = view();
    assert_eq!(active["pending"], false);
    assert_eq!(active["applied_credential"], "set");
    assert_eq!(active["applied"]["http"]["profiles"][0]["allowed"], true);
    println!(
        "K1 old/invalid/conflict original intact={base}; pending pair and protected OBS replace, HTTP allowed kept; reapply={next}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn pair_capability_union() {
    let (m, dir) = cold();
    let old = Capability::Http {
        keyboard_confirmed: false,
        pair: false,
        layout: false,
    };
    let new = Capability::Http {
        keyboard_confirmed: false,
        pair: true,
        layout: false,
    };
    let path = dir.join("config.json");
    let original = fs::read(&path).unwrap();
    let mut raw = json!(RawConfig::default());
    let id = Uuid::new_v4();
    raw["midi"]["outputs"] = json!([{"id":id,"name":"test","binding":{"kind":"manual"}}]);
    let n = json!({"source":"fixed","value":{"type":"int32","value":1}});
    raw["chains"] = json!([{"id":Uuid::new_v4(),"name":"pair","retrigger":"ignore","actions":[{"kind":"midi","message":"note_on_off","channel":n,"note":n,"velocity":n,"hold_ms":0,"output":{"mode":"device","output_id":id}}]}]);
    raw["keyboard"] = json!({"enabled":false});
    raw["keyboard_output"] = json!({"enabled":false});
    let doc = serde_json::value::to_raw_value(&raw).unwrap();
    let check = |cap| {
        let e = m.editor.lock().unwrap();
        let disk = Disk::load(&dir).unwrap();
        e.check_capability(&disk, Some(&doc), cap)
    };
    assert!(check(old).is_err());
    check(new).unwrap();
    let view = |cap| m.inspect_for("config", &[], Instant::now(), cap);
    assert_eq!(view(old).0, 200);
    fs::write(&path, raw.to_string()).unwrap();
    for active in [false, true] {
        if active {
            m.prepare(&dir, None, None).unwrap();
            assert!(m.activate(None));
            fs::write(&path, &original).unwrap();
        }
        let before = fs::read(&path).unwrap();
        let (code, body) = view(old);
        assert_ne!(code, 200);
        assert!(body.get("config").is_none());
        assert_eq!(view(new).0, 200);
        let e = m.editor.lock().unwrap();
        let disk = Disk::load(&dir).unwrap();
        assert!(e.check_capability(&disk, None, old).is_err());
        assert!(
            e.check_capability(
                &disk,
                Some(
                    &serde_json::value::to_raw_value(
                        &json!({"keyboard":{},"keyboard_output":{},"chains":[]})
                    )
                    .unwrap()
                ),
                old
            )
            .is_err()
        );
        assert_eq!(before, fs::read(&path).unwrap());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn layout_capability_union() {
    let (m, dir) = cold();
    let path = dir.join("config.json");
    let before = fs::read(&path).unwrap();
    let mut raw = json!(RawConfig::default());
    raw["keyboard"] = json!({"enabled":false});
    raw["keyboard_output"] = json!({"enabled":false});
    let removed = serde_json::value::to_raw_value(&raw).unwrap();
    raw["list_layout"] =
        json!({"chains":{"folders":[{"id":Uuid::new_v4(),"name":"Test","items":[]}],"unfiled":[]}});
    let candidate = serde_json::value::to_raw_value(&raw).unwrap();
    let cap = |pair, layout| Capability::Http {
        pair,
        layout,
        keyboard_confirmed: false,
    };
    for phase in 0..3 {
        if phase == 1 {
            fs::write(&path, raw.to_string()).unwrap();
        }
        if phase == 2 {
            m.prepare(&dir, None, None).unwrap();
            assert!(m.activate(None));
            fs::write(&path, &before).unwrap();
        }
        let disk = Disk::load(&dir).unwrap();
        for pair in [false, true] {
            for layout in [false, true] {
                let c = cap(pair, layout);
                let (status, body) = m.inspect_for("config", &[], Instant::now(), c);
                assert_eq!(status == 200, phase == 0 || layout);
                if status != 200 {
                    assert!(body.get("config").is_none());
                }
                let e = m.editor.lock().unwrap();
                for request in [None, Some(&removed), Some(&candidate)] {
                    let needs =
                        phase > 0 || request.is_some_and(|v| v.get().contains("list_layout"));
                    assert_eq!(
                        e.check_capability(&disk, request.map(|v| v.as_ref()), c)
                            .is_ok(),
                        !needs || layout
                    );
                }
            }
        }
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn pair_switch_boundary() {
    let (m, _, device, g) = simulated_io();
    let output = device.id;
    let dir = std::env::temp_dir().join(format!("pair-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let mut raw = RawConfig::default();
    raw.midi.enabled = true;
    raw.midi.outputs.push(device);
    fs::write(dir.join("config.json"), serde_json::to_vec(&raw).unwrap()).unwrap();
    m.prepare(&dir, None, None).unwrap();
    assert!(m.activate(None));
    let (stamp, pick) = {
        let (s, _) =
            m.h.wake
                .wait_timeout_while(m.h.state.lock().unwrap(), Duration::from_secs(2), |s| {
                    s.output(output).is_none()
                })
                .unwrap();
        let stamp = s.output(output).unwrap();
        let pick = ports::Pick {
            key: s.regs[0].key.clone(),
            epoch: s.inventory.lane(Output).discovery,
            ble_epoch: 0,
            expires: Instant::now(),
        };
        (stamp, pick)
    };
    m.prepare(&dir, None, None).unwrap();
    m.next
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .picks
        .insert(output, pick);
    assert!(!m.activate(None));
    assert_eq!(m.h.edit(|s, _| s.output(output)), Some(stamp));
    m.prepare(&dir, None, None).unwrap();
    {
        let editor = m.editor.lock().unwrap();
        let plan = m.next.lock().unwrap().take().unwrap();
        m.h.edit(|s, _| {
            editor.verify(s, &plan.picks).unwrap();
            assert!(m.h.ensure(s));
        });
        assert!(m.editor.try_lock().is_err());
        let start = Instant::now();
        let limit = |remaining| (start + remaining).min(start + Duration::from_millis(100));
        for ms in [0, 12, 500, 1000, 2000] {
            assert_eq!(
                limit(Duration::from_millis(ms)) - start,
                Duration::from_millis(ms.min(100))
            );
        }
        let receipt = m
            .submit(
                Request {
                    root: output,
                    execution: 1,
                    id: 1,
                    generation: stamp.config,
                    output,
                },
                0x3c80,
            )
            .unwrap();
        let (s, _) =
            m.h.wake
                .wait_timeout_while(
                    m.h.state.lock().unwrap(),
                    limit(Duration::from_millis(500)).saturating_duration_since(Instant::now()),
                    |_| receipt.ticket.result.get().is_none(),
                )
                .unwrap();
        assert_eq!(s.output(output), Some(stamp));
        drop(s);
        assert_eq!(receipt.result(), Some(Outcome::Success));
        assert_eq!(*g.sent.lock().unwrap(), [(0, 0x3c80)]);
        *m.next.lock().unwrap() = Some(plan);
    }
    assert!(m.activate(None));
    assert_eq!(m.h.edit(|s, _| s.config), stamp.config + 1);
    assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    fs::remove_dir_all(dir).unwrap();
}

impl Midi {
    pub(in crate::midi::winrt::managed) fn pair_test_state(&self) -> &Shared {
        &self.h
    }
    // Drive the production reservation and snapshot paths with simulated I/O.
    pub(crate) fn fill_test_input(&self) -> impl FnOnce() + use<> {
        use crate::midi::winrt::{Sink, short};
        let (mut sink, rx) = Sink::new();
        self.h.edit(|s, _| {
            assert!(s.fake.is_some());
            let input = s
                .leases
                .values_mut()
                .find(|l| l.reg.key.direction == Input)
                .unwrap();
            input.attach_input(&mut sink);
        });
        for _ in 0..=crate::midi::CAP {
            sink.capture(|| short(&[0xf8]));
        }
        move || drop(rx)
    }

    pub(crate) fn hold_test_editor(&self) -> impl Drop + '_ {
        self.editor.lock().unwrap()
    }
}

fn cold() -> (Arc<Midi>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("chainhub-v4-{}", Uuid::new_v4()));
    startup::load(&dir).unwrap();
    let m = Midi::new();
    let (cfg, _) = m.prepare(&dir, None, None).unwrap();
    assert!(m.activate(Router::prepare(&cfg).unwrap()));
    assert!(m.h.edit(|s, _| !s.supervised
        && s.leases.is_empty()
        && s.inventory.lanes.iter().all(|l| !l.running && l.epoch == 0)));
    (m, dir)
}
#[test]
fn unused_does_not_start_supervisor() {
    let (_m, dir) = cold();
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[ignore = "real Windows MIDI discovery; no open"]
fn cold_search_restart() {
    let (m, dir) = cold();
    let (_, view) = m.inspect("config", &[], Instant::now());
    let req = json!({"base":{"generation":1,"revision":view["revision"]},"format":FORMAT,"inputs":[],"outputs":[]});
    for i in 1..=3 {
        println!("search {i}");
        let (code, list) = m.inspect("midi/devices", req.to_string().as_bytes(), Instant::now());
        assert_eq!(code, 200, "{list}");
        assert!(
            m.h.edit(|s, _| s.leases.is_empty() && s.inventory.lanes.iter().all(|l| !l.running))
        );
        println!(
            "released {i}: {} candidates",
            list.as_array().unwrap().len()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "requires consent for the exclusive A side and independent B peer"]
async fn product_wire() {
    let pair = std::env::var("CH41G_PAIR")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    assert!(!pair.is_nil());
    let (m, dir) = cold();
    let (code, view) = m.inspect("config", &[], Instant::now());
    assert_eq!(code, 200);
    let base = json!({"generation":1,"revision":view["revision"]});
    let req = json!({"base":base,"format":FORMAT,"inputs":[],"outputs":[]});
    let (code, list) = m.inspect("midi/devices", req.to_string().as_bytes(), Instant::now());
    assert_eq!(code, 200, "{list}");
    let mut config = view["config"].clone();
    config["midi"]["enabled"] = json!(true);
    for (dir, key) in [(Input, "inputs"), (Output, "outputs")] {
        let e = m.editor.lock().unwrap();
        let mut choices = list.as_array().unwrap().iter().filter(|p| {
            let token: Uuid =
                serde_json::from_value(p["tokens"][p["newId"].as_str().unwrap()].clone()).unwrap();
            let k = &e.search.tokens[&token].1.key;
            k.direction == dir && k.proof == Proof::Loop { pair, a: true }
        });
        let port = choices.next().expect("dedicated A missing");
        assert!(choices.next().is_none());
        assert_ne!(port["name"], "名称未取得");
        assert_eq!(port["usedBy"], Value::Null);
        println!(
            "{dir:?} verified A name={} count={}",
            port["name"],
            list.as_array().unwrap().len()
        );
        let id = &port["newId"];
        let mut device = json!({"id":id,"name":"A","binding":{"kind":"auto","token":port["tokens"][id.as_str().unwrap()]}});
        if dir == Input {
            device["route"] = json!({"mode":"off"})
        }
        config["midi"][key] = json!([device]);
    }
    let change = json!({"format":FORMAT,"base":base,"config":config,"secret":{"action":"keep"}});
    let (code, result) = m.inspect(
        "config/validate",
        change.to_string().as_bytes(),
        Instant::now(),
    );
    assert_eq!(code, 200, "{result}");
    let edit = Edit {
        config: config.to_string(),
        secret: SecretEdit::Keep {},
    };
    let (valid, _) = m
        .prepare(&dir, base["revision"].as_str(), Some(edit))
        .unwrap();
    let output = valid.config().midi.outputs[0].id;
    let (tx, rx) = std::sync::mpsc::channel();
    m.h.edit(|s, _| s.observation = Some(tx));
    assert!(m.activate(Router::prepare(&valid).unwrap()));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (guard, wait) =
            m.h.wake
                .wait_timeout_while(m.h.state.lock().unwrap(), Duration::from_secs(5), |s| {
                    s.leases.values().filter(|l| s.current(l.stamp)).count() != 2
                })
                .unwrap();
        drop(guard);
        assert!(!wait.timed_out(), "{}", m.snapshot());
        println!("READY A IN+OUT product");
        for bytes in MATRIX {
            let msg = rx.recv_timeout(Duration::from_secs(4)).unwrap();
            println!("RX {} {}", msg.packed(), msg.len());
            assert_eq!(&msg.packed().to_le_bytes()[..msg.len()], *bytes);
        }
        for (i, bytes) in MATRIX.iter().rev().enumerate() {
            let msg = Short::from_bytes(bytes).unwrap();
            let receipt = m
                .submit(
                    Request {
                        root: output,
                        execution: 1,
                        id: i as u64 + 1,
                        generation: 2,
                        output,
                    },
                    msg.packed(),
                )
                .unwrap();
            let (guard, _) =
                m.h.wake
                    .wait_timeout_while(m.h.state.lock().unwrap(), Duration::from_secs(1), |_| {
                        receipt.ticket.result.get().is_none()
                    })
                    .unwrap();
            drop(guard);
            assert_eq!(receipt.result(), Some(Outcome::Success));
            println!("TX {} {}", msg.packed(), msg.len());
        }
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(m.snapshot()["devices"][0]["lost"], 0);
    }));
    assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    println!("CLOSED A owners and watchers released");
    fs::remove_dir_all(dir).unwrap();
    result.unwrap();
}
