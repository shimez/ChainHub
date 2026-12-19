use super::*;
use crate::midi::winrt::tests::MATRIX;
use std::time::Duration;

impl Midi {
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
