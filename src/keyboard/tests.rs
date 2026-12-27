use super::state::{Event, State};
use super::*;
use chainhub::config::RawConfig;
use std::fs;
mod live;

#[test]
fn panic_preserves_ledger_for_emergency_retry() {
    use chainhub::config::key_output::KeyAction::*;
    for failed in [false, true] {
        let k = Keyboard::new();
        k.release();
        assert_eq!(k.snapshot()["output"]["release"], "released");
        let m = k.fake_output(1);
        let root = output::Owner {
            generation: 1,
            serial: 1,
        };
        let run = |a| {
            k.send_key(root, a, None)
                .unwrap()
                .1
                .recv_timeout(Duration::from_secs(1))
        };
        run(Down(4, 1)).unwrap().unwrap();
        {
            let mut x = m.lock().unwrap();
            x.panic_next = true;
            x.fail_up = failed;
        }
        assert!(run(Down(5, 0)).is_err());
        let until = Instant::now() + Duration::from_secs(2);
        while !k.output_fault() || k.reset_deadline().is_some() {
            assert!(Instant::now() < until);
            std::thread::yield_now()
        }
        k.service_output();
        assert!(k.send_key(root, Down(6, 0), None).is_err());
        assert_eq!(m.lock().unwrap().held.is_empty(), !failed);
        assert_eq!(k.snapshot()["output"]["release"], "unconfirmed");
        m.lock().unwrap().fail_up = false;
        k.release();
        k.release();
        while k.reset_deadline().is_some() {
            assert!(Instant::now() < until);
            k.service_output()
        }
        assert_eq!(k.snapshot()["output"]["release"], "released");
        assert!(m.lock().unwrap().held.is_empty());
        assert!(k.retire_output(until));
    }
}

#[tokio::test]
async fn output_capture_reset_and_generation() {
    use chainhub::config::key_output::KeyAction::*;
    let k = Keyboard::new();
    let cfg = fixture(&[], json!([]));
    k.prepare(&cfg, 1).unwrap();
    k.publish(1);
    let m = k.fake_output(1);
    let root = output::Owner {
        generation: 1,
        serial: 1,
    };
    let send = |op| {
        k.send_key(root, op, None)
            .map(|(_, r)| r.recv_timeout(Duration::from_secs(1)).unwrap().unwrap())
    };
    send(Down(4, 1)).unwrap();
    assert!(k.begin(1).is_none());
    let reset = k.stop_keys().unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while k.reset_deadline().is_some() {
        assert!(Instant::now() < until);
        k.service_output()
    }
    reset.recv().unwrap().unwrap();
    assert!(m.lock().unwrap().held.is_empty());
    let mut rx = k.receiver();
    k.simulate_press(b'K');
    assert!(rx.try_recv().is_ok());
    let token = k.begin(1).unwrap();
    assert_eq!(send(Down(4, 0)), Err(output::Error::Closed));
    assert!(k.end(token));
    assert!(m.lock().unwrap().held.is_empty());
    send(Down(4, 1)).unwrap();
    assert!(k.gate.session(false));
    k.service_output();
    while k.reset_deadline().is_some() {
        assert!(Instant::now() < until);
        k.service_output()
    }
    assert!(send(Down(5, 1)).is_err());
    k.gate.session(true);
    k.service_output();
    while k.reset_deadline().is_some() {
        assert!(Instant::now() < until);
        k.service_output()
    }
    send(Down(5, 1)).unwrap();
    assert!(k.before_switch());
    assert!(m.lock().unwrap().held.is_empty());
    assert!(send(Down(4, 1)).is_err());
    assert!(k.retire_output(until));
    let m = k.fake_output(2);
    k.prepare(&cfg, 2).unwrap();
    k.publish(2);
    assert_eq!(send(Down(4, 1)), Err(output::Error::Stale));
    assert!(m.lock().unwrap().held.is_empty());
    assert!(k.shutdown(until).await)
}

impl Keyboard {
    pub(crate) fn simulate_press(&self, vk: u8) {
        let c = self.control.lock().unwrap();
        let table = c.active.as_ref().unwrap();
        let epoch = self.gate.epoch.load(SeqCst);
        let mut state = State::sync(table, |_| false);
        if let Some((index, id)) = state.step(table, event(vk, true), 7)
            && epoch & 1 != 0
        {
            self.gate.submit(Ticket {
                observed: None,
                stamp: self.gate.inputs.admission.stamp(),
                generation: table.generation,
                epoch,
                index,
                id,
            });
        }
    }
}

fn fixture(modifiers: &[&str], actions: Value) -> ValidatedConfig {
    let mut raw = json!(RawConfig::default());
    let root = Uuid::new_v4();
    // A legacy global Off must not inhibit an individually enabled trigger.
    raw["keyboard"] = json!({"enabled":false});
    raw["chains"] = json!([{"id":root,"name":"test","retrigger":"restart","actions":actions}]);
    raw["triggers"] = json!([{"id":Uuid::new_v4(),"name":"test","enabled":true,"chain_id":root,
        "match":{"mode":"keyboard","key":"K","modifiers":modifiers}}]);
    ValidatedConfig::from_json(&raw.to_string()).unwrap()
}
#[test]
fn only_published_rows_control_monitoring() {
    let keyboard = Keyboard::new();
    let cfg = fixture(&[], json!([]));
    let mut raw = json!(cfg.config());
    for (generation, global, row) in [
        (1, true, false),
        (2, false, true),
        (3, true, true),
        (4, false, false),
    ] {
        raw["keyboard"]["enabled"] = json!(global);
        raw["triggers"][0]["enabled"] = json!(row);
        let next = ValidatedConfig::from_json(&raw.to_string()).unwrap();
        let old = keyboard.snapshot();
        let epoch = keyboard.gate.epoch.load(SeqCst);
        keyboard.prepare(&next, generation).unwrap();
        assert_eq!(keyboard.snapshot(), old);
        keyboard.publish(generation);
        let state = keyboard.snapshot();
        assert_eq!(state["count"], u8::from(row));
        assert_eq!(state["state"], if row { "registered" } else { "empty" });
        let new_epoch = keyboard.gate.epoch.load(SeqCst);
        assert_eq!(new_epoch & 1, u64::from(row));
        if epoch & 1 == 1 {
            assert_ne!(epoch, new_epoch);
        }
    }
    keyboard.prepare(&cfg, 5).unwrap();
    keyboard.publish(5);
    raw["triggers"] = json!([]);
    let removed = ValidatedConfig::from_json(&raw.to_string()).unwrap();
    assert!(removed.config().keyboard.is_none());
    keyboard.prepare(&removed, 6).unwrap();
    assert_eq!(keyboard.snapshot()["count"], 1);
    keyboard.publish(6);
    assert_eq!(keyboard.snapshot()["state"], "empty");
    assert_eq!(keyboard.gate.epoch.load(SeqCst) & 1, 0);
}
fn event(vk: u8, down: bool) -> Event {
    Event {
        vk,
        scan: 0,
        down,
        injected: false,
        extra: 0,
    }
}
#[test]
fn learn_resume_requires_modifier_and_key_release() {
    let table = Table::build(&fixture(&["ctrl"], json!([])), 1).unwrap();
    let mut s = State::sync(&table, |_| false);
    s.boundary(1);
    s.step(&table, event(0xa2, true), 7);
    assert!(s.step(&table, event(b'K', true), 7).is_some());
    s.boundary(2);
    assert!(s.step(&table, event(b'K', true), 7).is_none());
    s.step(&table, event(b'K', false), 7);
    assert!(s.step(&table, event(b'K', true), 7).is_none());
    s.step(&table, event(b'K', false), 7);
    s.step(&table, event(0xa2, false), 7);
    s.step(&table, event(0xa2, true), 7);
    assert!(s.step(&table, event(b'K', true), 7).is_some());
}
#[test]
fn held_modifiers_repeats_sync_and_changed_vk() {
    let table = Table::build(&fixture(&["ctrl"], json!([])), 1).unwrap();
    let mut state = State::sync(&table, |k| matches!(k, 0xa2 | b'K'));
    let mut hit = |k, d| state.step(&table, event(k, d), 7).is_some();
    assert!(!hit(b'K', true));
    assert!(!hit(b'K', false));
    assert!(!hit(0xa2, true)); // initial modifier still waiting
    assert!(!hit(b'K', true));
    assert!(!hit(0xa2, false));
    for k in [0xa2, 0xa3] {
        assert!(!hit(k, true));
    }
    assert!(!hit(0xa2, false));
    for _ in 0..100 {
        assert!(!hit(b'K', true));
    }
    assert!(!hit(b'K', false));
    assert!(hit(b'K', true));
    for _ in 0..100 {
        assert!(!hit(b'K', true));
    }
    assert!(!hit(b'K', false));
    for extra in [0xa0, 0xa4, 0x5b, 0x5c] {
        assert!(!hit(extra, true));
        assert!(!hit(b'K', true));
        assert!(!hit(extra, false));
        assert!(!hit(b'K', true));
        assert!(!hit(b'K', false));
    }
    assert!(
        state
            .step(
                &table,
                Event {
                    scan: 27,
                    ..event(b'K', true)
                },
                7
            )
            .is_some()
    );
    assert!(
        state
            .step(
                &table,
                Event {
                    scan: 27,
                    ..event(b'L', false)
                },
                7
            )
            .is_none()
    );
    assert!(state.step(&table, event(b'K', true), 7).is_some());
}
#[test]
fn every_allowed_vk_and_modifier_set() {
    let mut raw = json!(fixture(&[], json!([])).config());
    let mut cases = 0;
    for vk in 0..=255u8 {
        let key = match vk {
            b'A'..=b'Z' => char::from(vk).to_string(),
            48..=57 => format!("Digit{}", vk - 48),
            96..=105 => format!("Num{}", vk - 96),
            112..=122 | 124..=135 => format!("F{}", vk - 111),
            33..=40 => [
                "PageUp", "PageDown", "End", "Home", "Left", "Up", "Right", "Down",
            ][(vk - 33) as usize]
                .into(),
            _ => match vk {
                8 => "Backspace",
                9 => "Tab",
                13 => "Enter",
                27 => "Escape",
                32 => "Space",
                45 => "Insert",
                46 => "Delete",
                106 => "NumMultiply",
                107 => "NumAdd",
                109 => "NumSubtract",
                110 => "NumDecimal",
                111 => "NumDivide",
                _ => continue,
            }
            .into(),
        };
        for mask in 0..8 {
            let modifiers: Vec<_> = ["ctrl", "alt", "shift"]
                .into_iter()
                .enumerate()
                .filter_map(|(i, m)| (mask & (1 << i) != 0).then_some(m))
                .collect();
            raw["triggers"][0]["match"] =
                json!({"mode":"keyboard","key":key,"modifiers":modifiers});
            let cfg = ValidatedConfig::from_json(&raw.to_string());
            if matches!((vk,mask),(9,2|3|6|7)|(27,1..=3|5..=7)|(46,3|7)) {
                assert!(cfg.is_err());
                continue;
            }
            cases += 1;
            let table = Table::build(&cfg.unwrap(), 1).unwrap();
            let mut state = State::sync(&table, |_| false);
            for (i, side) in [0xa3, 0xa4, 0xa1].into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    assert!(state.step(&table, event(side, true), 7).is_none());
                }
            }
            for _ in 0..2 {
                assert!(state.step(&table, event(vk, true), 7).is_some());
                for _ in 0..100 {
                    assert!(state.step(&table, event(vk, true), 7).is_none());
                }
                assert!(state.step(&table, event(vk, false), 7).is_none());
            }
        }
    }
    assert_eq!(cases, 700);
}
#[test]
fn modifier_permutations_and_applied_hold() {
    let table = Table::build(&fixture(&["ctrl", "alt", "shift"], json!([])), 1).unwrap();
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        for sides in 0..8 {
            let mut state = State::sync(&table, |_| false);
            for i in order {
                let vk = [0xa2, 0xa4, 0xa0][i] + ((sides >> i) & 1);
                assert!(state.step(&table, event(vk, true), 7).is_none());
            }
            assert!(state.step(&table, event(b'K', true), 7).is_some());
            let mut next = State::sync(&table, |_| false);
            next.retain_pressed(&state, &table);
            assert!(next.step(&table, event(b'K', true), 7).is_none());
        }
    }
}
#[tokio::test]
async fn capture_timeout_without_browser_end() {
    let k = Keyboard::new();
    let cfg = fixture(&[], json!([]));
    k.prepare(&cfg, 1).unwrap();
    k.publish(1);
    let token = k.begin(1).unwrap();
    assert_eq!(k.snapshot()["state"], "registering");
    k.control.lock().unwrap().lease = Some((token, Instant::now()));
    assert!(!k.end(token));
    assert_eq!(k.snapshot()["state"], "registered");
    let next = k.begin(1).unwrap();
    assert!(!k.end(token));
    assert!(k.end(next));
}
#[test]
fn own_and_other_input_interleave() {
    let table = Table::build(&fixture(&[], json!([])), 1).unwrap();
    let mut state = State::sync(&table, |_| false);
    let mut hit = |vk, down, extra, injected| {
        state
            .step(
                &table,
                Event {
                    extra,
                    injected,
                    ..event(vk, down)
                },
                7,
            )
            .is_some()
    };
    assert!(!hit(0xa2, true, 7, true));
    assert!(!hit(b'K', true, 7, true));
    assert!(hit(b'K', true, 7, false));
    assert!(!hit(b'K', false, 7, true));
    assert!(!hit(b'K', true, 0, false));
    assert!(!hit(b'K', false, 0, false));
    for other in [0, 8] {
        assert!(hit(b'K', true, other, true));
        assert!(!hit(b'K', false, other, true));
    }
}
#[tokio::test]
async fn queue_epoch_capture_and_engine_boundary() {
    let cfg = fixture(
        &[],
        json!([{"kind":"stop_all_chains"},{"kind":"osc","address":"/ok","arguments":[]}]),
    );
    let keyboard = Keyboard::new();
    let mut rx = keyboard.receiver();
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut log = Log::open(dir.clone(), |_| {}).unwrap();
    let mut engine = Engine::new(&cfg);
    engine.keyboard = Some(keyboard.clone());
    keyboard.prepare(&cfg, 1).unwrap();
    keyboard.publish(1);
    let submit = || {
        keyboard.gate.submit(Ticket {
            observed: None,
            stamp: keyboard.gate.inputs.admission.stamp(),
            generation: 1,
            epoch: keyboard.gate.epoch.load(SeqCst),
            index: 0,
            id: cfg.config().triggers[0].id(),
        })
    };
    for _ in 0..33 {
        submit();
    }
    assert_eq!(keyboard.snapshot()["saturated"], 1);
    assert_eq!(rx.len(), 32);
    let owner = keyboard.begin(1).unwrap();
    assert!(keyboard.begin(1).is_none());
    assert!(!keyboard.end(Uuid::new_v4()));
    assert!(keyboard.end(owner));
    assert!(!keyboard.end(owner));
    while let Ok(t) = rx.try_recv() {
        keyboard.accept(t, 1, &cfg, &mut engine, &mut log);
    }
    assert_eq!(engine.active_count(), 0);
    submit();
    keyboard.gate.inputs.admission.transition();
    submit();
    keyboard.gate.inputs.admission.transition();
    for _ in 0..2 {
        keyboard.accept(rx.try_recv().unwrap(), 1, &cfg, &mut engine, &mut log);
    }
    assert_eq!(engine.sequence().1, 0);
    submit();
    keyboard.accept(rx.try_recv().unwrap(), 2, &cfg, &mut engine, &mut log);
    assert_eq!(engine.active_count(), 0);
    #[cfg(feature = "trial")]
    crate::trial::boundary(-10_000);
    submit();
    keyboard.accept(rx.try_recv().unwrap(), 1, &cfg, &mut engine, &mut log);
    assert_eq!(engine.sequence().1, 1);
    for offset in [0, 1] {
        submit();
        #[cfg(feature = "trial")]
        crate::trial::boundary(offset * 10_000);
        keyboard.accept(rx.try_recv().unwrap(), 1, &cfg, &mut engine, &mut log);
        assert_eq!(
            engine.sequence().1,
            if cfg!(feature = "trial") {
                1
            } else {
                2 + offset as u64
            }
        );
        assert_eq!(engine.active_count(), 1);
    }
    submit();
    engine.step(Instant::now(), || false, |_, _| panic!(), &mut log);
    let before = engine.sequence();
    keyboard.accept(rx.try_recv().unwrap(), 1, &cfg, &mut engine, &mut log);
    assert_eq!(before, engine.sequence());
    let mut sent = false;
    engine.step(
        Instant::now(),
        || false,
        |_, _| {
            sent = true;
            Ok(())
        },
        &mut log,
    );
    assert!(sent);
    assert!(keyboard.shutdown(Instant::now()).await);
    assert!(log.finish(Duration::from_secs(2)));
    fs::remove_dir_all(dir).unwrap();
}
