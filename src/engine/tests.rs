use super::*;
use chainhub::{config::RawConfig, value::ValueSource};
use std::{fs, num::NonZeroUsize};

mod calls;
mod keyboard;
mod loops;
#[test]
fn monitor_exact_origin_restart_ignore_and_one_terminal() {
    use crate::inputs::history::Direction;
    let cfg = config(vec![
        (Retrigger::Ignore, vec![output()]),
        (Retrigger::Restart, vec![output()]),
    ]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        let adm = e.admission.clone();
        let h = adm.history();
        h.monitor_for_test(Direction::Out, false);
        let a = h.arrival().unwrap();
        let b = h.arrival().unwrap();
        let roots = &cfg.config().chains;
        for c in roots {
            e.request_from(c.id(), input(3), log, None, Some(a))
        }
        for _ in 0..2 {
            e.step(Instant::now(), || false, blocked, log)
        }
        for c in roots {
            e.request_from(c.id(), input(3), log, None, Some(b))
        }
        calls::drain(&mut e, log);
        e.stop("test", || false, log);
        let p = h.read_test(false);
        let rows = p["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().filter(|r| r["input"] == a.id).count(), 2);
        assert_eq!(
            rows.iter()
                .filter(|r| r["input"] == b.id && r["result"] == "api_ok")
                .count(),
            1
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r["result"] == "cancel_unsent")
                .count(),
            2
        );
        assert_eq!(
            rows.iter()
                .map(|r| r["op"].as_u64().unwrap())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3
        );
    });
}

fn arg(n: usize) -> ValueSource {
    ValueSource::InputArgument {
        index: NonZeroUsize::new(n).unwrap(),
        convert: None,
    }
}
fn input(i: i32) -> Rc<[Value]> {
    Rc::from([Value::Int32(i)])
}
fn wait() -> Action {
    Action::Wait {
        duration_ms: arg(1),
    }
}
fn output() -> Action {
    Action::Osc {
        address: "/seq".into(),
        arguments: vec![arg(1)],
        destination_override: None,
    }
}
fn config(chains: Vec<(Retrigger, Vec<Action>)>) -> ValidatedConfig {
    let chains = chains
        .into_iter()
        .map(|(mode, actions)| {
            let mut c = Chain::new("test".into());
            c.actions = actions;
            c.retrigger = mode;
            c
        })
        .collect();
    RawConfig {
        chains,
        ..Default::default()
    }
    .validate()
    .unwrap()
}
fn with_log(test: impl FnOnce(&mut Log)) -> String {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut log = Log::open(dir.clone(), |error| {
        if let Some(e) = error {
            panic!("{e}");
        }
    })
    .unwrap();
    test(&mut log);
    assert!(log.finish(Duration::from_secs(2)));
    let file = dir.join("chainhub.log");
    let text = fs::read_to_string(&file).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
    text
}
fn blocked(_: &[u8], _: &Endpoint) -> io::Result<()> {
    Err(io::ErrorKind::WouldBlock.into())
}
fn no_send(_: &[u8], _: &Endpoint) -> io::Result<()> {
    panic!("unexpected send")
}

#[test]
fn resolved_sources_produce_expected_typed_datagram() {
    use chainhub::value::FiniteF32;
    let sources = vec![
        arg(4),
        arg(2),
        ValueSource::Fixed {
            value: Value::String("fix".into()),
        },
        arg(1),
        arg(2),
        ValueSource::Fixed {
            value: Value::Bool(false),
        },
    ];
    let cfg = config(vec![(
        Retrigger::Ignore,
        vec![Action::Osc {
            address: "/x".into(),
            arguments: sources,
            destination_override: None,
        }],
    )]);
    let args = Rc::from([
        Value::Int32(-2),
        Value::Float32(FiniteF32::new(1.25).unwrap()),
        Value::String("unused".into()),
        Value::Bool(true),
    ]);
    with_log(|log| {
        let mut engine = Engine::new(&cfg);
        engine.request(cfg.config().chains[0].id(), args, log);
        let mut sends = 0;
        engine.step(
            Instant::now(),
            || false,
            |bytes, _| {
                assert_eq!(
                    bytes,
                    b"/x\0\0,TfsifF\0\x3f\xa0\0\0fix\0\xff\xff\xff\xfe\x3f\xa0\0\0"
                );
                sends += 1;
                Ok(())
            },
            log,
        );
        assert_eq!(sends, 1);
        assert_eq!(engine.counts(), [0; 4]);
    });
}

#[test]
fn mixed_registrations_are_removed_at_stop_or_termination() {
    let cfg = config(vec![
        (Retrigger::Ignore, vec![wait(), output()]),
        (Retrigger::Ignore, vec![output(), output()]),
        (Retrigger::Ignore, vec![output()]),
    ]);
    for reason in ["tray", "exit", "receiver failure", "reload"] {
        let text = with_log(|log| {
            let mut engine = Engine::new(&cfg);
            let now = Instant::now();
            for chain in &cfg.config().chains {
                engine.request(chain.id(), input(1000), log)
            }
            engine.step(now, || false, no_send, log);
            engine.step(now, || false, blocked, log);
            assert_eq!(engine.counts(), [3, 1, 1, 1]);
            if reason == "tray" {
                engine.stop(reason, || false, log)
            } else {
                engine.terminate(reason, log)
            }
            assert_eq!(engine.counts(), [0; 4]);
            if reason == "reload" {
                let (session, next) = engine.sequence();
                let mut new = Engine::resume(&cfg, session, next);
                new.writable(no_send, log);
                new.expire(now + Duration::from_secs(10), log);
                new.request(cfg.config().chains[2].id(), input(234), log);
                new.step(now, || false, blocked, log);
                let current = new.sequence();
                assert_eq!(current, (session, next + 1));
                new.writable(
                    |b, _| {
                        assert_eq!(osc::decode(b).unwrap().arguments, [Value::Int32(234)]);
                        Ok(())
                    },
                    log,
                );
                assert_eq!(new.counts(), [0; 4]);
            }
            engine.expire(now + Duration::from_secs(2), log);
            engine.writable(no_send, log);
            engine.step(now, || false, no_send, log);
            engine.request(cfg.config().chains[2].id(), input(2), log);
            if reason == "tray" {
                let mut sent = false;
                engine.step(
                    now,
                    || false,
                    |b, _| {
                        assert_eq!(osc::decode(b).unwrap().arguments, [Value::Int32(2)]);
                        sent = true;
                        Ok(())
                    },
                    log,
                );
                assert!(sent);
            }
            assert_eq!(engine.counts(), [0; 4]);
        });
        assert_eq!(text.matches(&format!("stopped: {reason}")).count(), 3);
        if reason != "exit" {
            assert!(!text.contains("stopped: exit"))
        }
    }
}

#[test]
fn restart_removes_deadline_before_new_context() {
    let cfg = config(vec![(Retrigger::Restart, vec![wait(), output()])]);
    let id = cfg.config().chains[0].id();
    let now = Instant::now();
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        for i in 1..=2000 {
            e.request(id, input(3_600_000), log);
            e.step(now + Duration::from_millis(i), || false, no_send, log);
            assert_eq!(e.runs[&id].key.serial, i);
            assert_eq!(e.counts(), [1, 0, 1, 0]);
        }
        e.expire(now + Duration::from_millis(3_600_001), log);
        assert_eq!(e.runs[&id].current.pc, 0);
        e.expire(e.deadline().unwrap(), log);
        assert_eq!(e.runs[&id].current.pc, 1);
        e.stop("tray", || false, log);
        assert_eq!(e.counts(), [0; 4]);
    });
}
#[test]
fn stale_write_hint_retries_only_current_bytes_and_success_advances_once() {
    let cfg = config(vec![(Retrigger::Restart, vec![output(), wait()])]);
    let id = cfg.config().chains[0].id();
    let now = Instant::now();
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        e.request(id, input(1), log);
        e.step(now, || false, blocked, log);
        e.request(id, input(2), log);
        e.writable(no_send, log);
        e.step(now, || false, blocked, log);
        let check = |b: &[u8]| assert_eq!(osc::decode(b).unwrap().arguments, [Value::Int32(2)]);
        e.writable(
            |b, t| {
                check(b);
                blocked(b, t)
            },
            log,
        );
        assert_eq!(e.counts(), [1, 0, 0, 1]);
        assert_eq!((e.runs[&id].key.serial, e.runs[&id].current.pc), (2, 0));
        e.writable(
            |b, _| {
                check(b);
                Ok(())
            },
            log,
        );
        e.writable(no_send, log);
        assert_eq!(e.runs[&id].current.pc, 1);
        assert_eq!(e.counts(), [1, 1, 0, 0]);
    });
}
#[test]
fn both_orders_of_wakeup_and_stop() {
    for stop_first in [true, false] {
        for action in [wait(), output()] {
            let timer = matches!(action, Action::Wait { .. });
            let cfg = config(vec![(Retrigger::Ignore, vec![action, output()])]);
            let id = cfg.config().chains[0].id();
            let now = Instant::now();
            with_log(|log| {
                let mut e = Engine::new(&cfg);
                e.request(id, input(1), log);
                e.step(now, || false, blocked, log);
                if stop_first {
                    e.stop("tray", || false, log)
                }
                let mut sent = 0;
                e.expire(now + Duration::from_millis(1), log);
                e.writable(
                    |_, _| {
                        sent += 1;
                        Ok(())
                    },
                    log,
                );
                assert_eq!(sent, usize::from(!timer && !stop_first));
                if !stop_first {
                    assert_eq!(e.runs[&id].current.pc, 1);
                    e.stop("tray", || false, log)
                }
                e.step(now, || false, no_send, log);
                assert_eq!(e.counts(), [0; 4]);
            });
        }
    }
}
#[test]
fn stop_action_winner_follows_ready_order_and_exit_never_restarts() {
    let cfg = config(vec![
        (
            Retrigger::Restart,
            vec![Action::StopAllChains, output()]
        );
        2
    ]);
    for first in [0, 1] {
        let a = cfg.config().chains[first].id();
        let b = cfg.config().chains[1 - first].id();
        with_log(|log| {
            let mut e = Engine::new(&cfg);
            let now = Instant::now();
            e.request(a, input(31), log);
            e.request(b, input(32), log);
            e.step(now, || false, no_send, log);
            assert_eq!(e.counts(), [1, 1, 0, 0]);
            assert_eq!(e.runs[&a].current.pc, 1);
            e.step(
                now,
                || false,
                |bytes, _| {
                    assert_eq!(osc::decode(bytes).unwrap().arguments, [Value::Int32(31)]);
                    Ok(())
                },
                log,
            );
            e.request(b, input(33), log);
            e.stop("tray", || false, log);
            e.request(a, input(34), log);
            assert_eq!(e.runs[&a].key.serial, 4);
            e.terminate("exit", log);
            e.stop("tray", || false, log);
            e.request(b, input(35), log);
            assert_eq!(e.counts(), [0; 4]);
        });
    }
}
#[test]
fn terminal_boundary_ignore_restart_empty_chain_and_send_failure() {
    for mode in [Retrigger::Ignore, Retrigger::Restart] {
        let cfg = config(vec![
            (mode, vec![output()]),
            (mode, vec![]),
            (mode, vec![output(), output()]),
        ]);
        let [a, empty, b] = cfg
            .config()
            .chains
            .iter()
            .map(Chain::id)
            .collect::<Vec<_>>()[..]
        else {
            unreachable!()
        };
        let text = with_log(|log| {
            let mut e = Engine::new(&cfg);
            let now = Instant::now();
            e.request(a, input(1), log);
            e.request(a, input(2), log);
            let serial = e.runs[&a].key.serial;
            assert_eq!(serial, if mode == Retrigger::Ignore { 1 } else { 2 });
            e.step(
                now,
                || false,
                |bytes, _| {
                    assert_eq!(
                        osc::decode(bytes).unwrap().arguments,
                        [Value::Int32(serial as i32)]
                    );
                    Ok(())
                },
                log,
            );
            e.request(a, input(3), log);
            assert_eq!(e.runs[&a].key.serial, serial + 1);
            e.request(empty, input(4), log);
            assert!(!e.runs.contains_key(&empty));
            e.request(b, input(5), log);
            e.step(now, || false, blocked, log);
            e.step(
                now,
                || false,
                |_, _| Err(io::ErrorKind::PermissionDenied.into()),
                log,
            );
            assert!(!e.runs.contains_key(&b));
            assert_eq!(e.counts(), [1, 0, 0, 1]);
            e.terminate("exit", log);
        });
        assert!(text.contains("send failed") && text.contains("completed"));
    }
}

#[test]
fn dynamic_errors_and_log_modes_keep_other_contexts_intact() {
    use chainhub::value::FiniteF32;
    for mode in [LogMode::Normal, LogMode::Debug] {
        let mut raw = config(vec![
            (Retrigger::Ignore, vec![output(), wait(), output()]);
            2
        ])
        .config()
        .clone();
        raw.log_mode = mode;
        let cfg = raw.validate().unwrap();
        let a = cfg.config().chains[0].id();
        let b = cfg.config().chains[1].id();
        let text = with_log(|log| {
            let mut e = Engine::new(&cfg);
            let now = Instant::now();
            e.request(a, input(500), log);
            e.step(now, || false, |_, _| Ok(()), log);
            e.step(now, || false, no_send, log);
            let original = e.runs[&a].key;
            for value in [
                Value::Int32(0),
                Value::Int32(3600001),
                Value::Float32(FiniteF32::new(500.0).unwrap()),
            ] {
                e.request(b, Rc::from([value.clone()]), log);
                e.step(
                    now,
                    || false,
                    |bytes, _| {
                        assert_eq!(osc::decode(bytes).unwrap().arguments, [value]);
                        Ok(())
                    },
                    log,
                );
                e.step(now, || false, no_send, log);
                assert_eq!(e.counts(), [1, 0, 1, 0]);
                assert_eq!(e.runs[&a].key, original);
            }
            e.request(b, Rc::from([]), log);
            e.step(now, || false, no_send, log);
            e.request(a, input(123), log);
            e.expire(now + Duration::from_millis(499), log);
            assert_eq!(e.counts(), [1, 0, 1, 0]);
            e.expire(now + Duration::from_millis(500), log);
            e.step(
                now,
                || false,
                |bytes, _| {
                    assert_eq!(osc::decode(bytes).unwrap().arguments, [Value::Int32(500)]);
                    Ok(())
                },
                log,
            );
            assert_eq!(e.counts(), [0; 4]);
        });
        for detail in [
            "ignore",
            "action started",
            "action completed",
            "resolved",
            "wait started",
            "wait ended",
            "; send ",
        ] {
            assert_eq!(
                text.contains(detail),
                mode == LogMode::Debug,
                "{detail}: {text}"
            );
        }
        assert!(text.contains("argument 1 does not exist (0 arguments)"));
        assert!(text.contains("Wait requires int32") && text.contains("Wait requires 1..=3600000"));
        assert!(
            text.lines()
                .all(|s| s.contains("exec=") && s.contains("chain=") && s.contains("action="))
        );
        assert_eq!(
            text.matches(" completed\"").count(),
            if mode == LogMode::Normal { 1 } else { 7 }
        );
    }
}
