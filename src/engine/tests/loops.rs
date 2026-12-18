use super::{calls::*, *};

#[cfg(feature = "trial")]
#[test]
fn c02_c03_accepted_frames_and_explicit_stops() {
    use crate::trial::boundary;
    for mode in [Retrigger::Restart, Retrigger::Ignore] {
        let child = chain(vec![wait(), output()]);
        let mut root = chain(vec![repeat(2, vec![call(&child)]), output()]);
        root.retrigger = mode;
        let id = root.id();
        let cfg = validated(vec![root, child]);
        with_log(|log| {
            // Cross T while the first child's Wait is already suspended.
            let mut e = Engine::new(&cfg);
            boundary(-1);
            e.request(id, input(17), log);
            assert!(drain(&mut e, log).is_empty());
            let first = e.deadline().unwrap();
            boundary(0);
            e.request(id, input(99), log);
            e.expire(first, log);
            assert_eq!(indices(&mut e, log), [17]);
            e.expire(e.deadline().unwrap(), log);
            assert_eq!(indices(&mut e, log), [17, 17]);
            assert_eq!(e.counts(), [0; 4]);
            println!("C03 T inside Loop/Call/Wait: original arguments 17,17,17");
            for stop in ["none", "stop", "reload", "exit"] {
                let mut e = Engine::new(&cfg);
                boundary(-1);
                e.request(id, input(25), log);
                let serial = e.sequence();
                boundary(0);
                e.request(id, input(99), log);
                assert_eq!(e.sequence(), serial);
                assert_eq!(e.counts(), [1, 1, 0, 0]);
                assert!(drain(&mut e, log).is_empty());
                let deadline = e.deadline().unwrap();
                let reg = e.deadlines.values().next().unwrap().clone();
                e.request(id, input(99), log);
                assert_eq!(e.deadline(), Some(deadline));
                assert!(Rc::ptr_eq(&reg, e.deadlines.values().next().unwrap()));
                if stop == "stop" {
                    e.stop(stop, || false, log)
                }
                if matches!(stop, "reload" | "exit") {
                    e.terminate(stop, log)
                }
                e.expire(deadline, log);
                if stop == "none" {
                    e.step(deadline, || false, blocked, log);
                    let send = e.writes.front().unwrap().clone();
                    e.request(id, input(99), log);
                    assert!(Rc::ptr_eq(&send, e.writes.front().unwrap()));
                    e.writable(
                        |data, _| {
                            assert_eq!(osc::decode(data).unwrap().arguments, [Value::Int32(25)]);
                            Ok(())
                        },
                        log,
                    );
                    assert!(drain(&mut e, log).is_empty());
                    e.expire(e.deadline().unwrap(), log);
                    assert_eq!(indices(&mut e, log), [25, 25]);
                }
                assert_eq!(e.sequence(), serial);
                assert_eq!(e.counts(), [0; 4]);
                println!(
                    "C02/C03 {:?} {stop}: original Ready, Wait, Loop/Call; no replacement",
                    cfg.config().chains[0].retrigger
                );
            }
        });
    }
}

fn repeat(n: i32, actions: Vec<Action>) -> Action {
    Action::Loop {
        count: ValueSource::Fixed {
            value: Value::Int32(n),
        },
        actions,
    }
}

fn index() -> Action {
    Action::Osc {
        address: "/index".into(),
        arguments: vec![ValueSource::LoopIndex],
        destination_override: None,
    }
}

fn indices(e: &mut Engine<'_>, log: &mut Log) -> Vec<i32> {
    drain(e, log)
        .into_iter()
        .map(|m| {
            let [Value::Int32(n)] = m.arguments.as_slice() else {
                panic!("{m:?}")
            };
            *n
        })
        .collect()
}

#[test]
fn converted_count_and_wait_are_checked_at_entry() {
    use serde_json::json;
    let mut raw = json!(config(vec![(Retrigger::Ignore, vec![repeat(1, vec![wait()])])]).config());
    let cast = |index: usize| {
        json!({"source":"input_argument","index":index,
        "convert":{"kind":"cast","from":"float32","to":"int32"}})
    };
    let action = &mut raw["chains"][0]["actions"][0];
    action["count"] = cast(1);
    action["actions"][0]["duration_ms"] = cast(2);
    let cfg = ValidatedConfig::from_json(&raw.to_string()).unwrap();
    let id = cfg.config().chains[0].id();
    let float = |n: i32| Value::Float32(chainhub::value::FiniteF32::new(n as f32).unwrap());
    with_log(|log| {
        let now = Instant::now();
        for (n, ms) in [
            (1, 1),
            (10000, 3600000),
            (0, 1),
            (10001, 1),
            (2, 0),
            (2, 3600001),
        ] {
            let mut e = Engine::new(&cfg);
            e.request(id, Rc::from([float(n), float(ms)]), log);
            e.step(now, || false, no_send, log);
            if (1..=10000).contains(&n) {
                assert_eq!(e.runs[&id].current.iteration.as_ref().unwrap().count, n);
                e.step(now, || false, no_send, log);
                if (1..=3600000).contains(&ms) {
                    assert_eq!(e.deadline(), Some(now + Duration::from_millis(ms as u64)));
                    continue;
                }
            }
            assert_eq!(e.counts(), [0; 4]);
        }
    });
}

#[test]
fn fixed_and_dynamic_count_boundaries_send_once_per_index() {
    for n in [1, 10_000] {
        for action in [
            repeat(n, vec![index()]),
            Action::Loop {
                count: arg(1),
                actions: vec![index()],
            },
        ] {
            let cfg = config(vec![(Retrigger::Ignore, vec![action])]);
            with_log(|log| {
                let mut e = Engine::new(&cfg);
                e.request(cfg.config().chains[0].id(), input(n), log);
                let mut sent = 0;
                for _ in 0..=2 * n {
                    e.step(
                        Instant::now(),
                        || false,
                        |b, _| {
                            sent += 1;
                            assert_eq!(osc::decode(b).unwrap().arguments, [Value::Int32(sent)]);
                            Ok(())
                        },
                        log,
                    );
                }
                assert_eq!(sent, n);
                assert_eq!(e.counts(), [0; 4]);
            });
        }
    }
}

#[test]
fn nested_indices_restore_across_blocks_and_calls() {
    let child = chain(vec![repeat(2, vec![index()])]);
    let body = |inner| repeat(2, vec![index(), inner, index()]);
    let a = chain(vec![body(repeat(2, vec![index()]))]);
    let b = chain(vec![body(call(&child))]);
    let ids = [a.id(), b.id()];
    let cfg = validated(vec![a, b, child]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        for id in ids {
            e.request(id, input(55), log);
            assert_eq!(indices(&mut e, log), [1, 1, 2, 1, 2, 1, 2, 2]);
            assert_eq!(e.counts(), [0; 4]);
        }
    });
}

#[test]
fn eight_levels_per_chain_are_independent() {
    let nest = |a| (0..8).fold(a, |inner, _| repeat(1, vec![inner]));
    let child = chain(vec![nest(index())]);
    let parent = chain(vec![nest(call(&child))]);
    let id = parent.id();
    let cfg = validated(vec![parent, child]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        e.request(id, input(99), log);
        assert_eq!(indices(&mut e, log), [1]);
        assert_eq!(e.counts(), [0; 4]);
    });
}

#[test]
fn index_wait_and_blocked_send_ignore_stale_notifications() {
    let cfg = config(vec![(
        Retrigger::Ignore,
        vec![repeat(
            2,
            vec![
                Action::Wait {
                    duration_ms: ValueSource::LoopIndex,
                },
                index(),
            ],
        )],
    )]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        let now = Instant::now();
        e.request(cfg.config().chains[0].id(), input(77), log);
        let mut stale = None;
        let mut sent = vec![];
        for ms in [1, 2] {
            e.step(now, || false, no_send, log);
            e.step(now, || false, no_send, log);
            let deadline = now + Duration::from_millis(ms);
            assert_eq!(e.deadline(), Some(deadline));
            let timer = e.deadlines.first_key_value().unwrap().1.clone();
            if let Some((old, _)) = &stale {
                e.finish_wait(deadline, Rc::clone(old), log);
                assert_eq!(e.counts(), [1, 0, 1, 0]);
            }
            e.expire(deadline, log);
            e.step(deadline, || false, blocked, log);
            let write = e.writes[0].clone();
            if let Some((_, old)) = stale {
                e.writes.push_front(old);
                e.writable(no_send, log);
            }
            e.writable(blocked, log);
            e.writable(
                |b, _| {
                    sent.extend(osc::decode(b).unwrap().arguments);
                    Ok(())
                },
                log,
            );
            e.writable(no_send, log);
            stale = Some((timer, write));
        }
        assert_eq!(sent, [Value::Int32(1), Value::Int32(2)]);
        assert!(drain(&mut e, log).is_empty());
        assert_eq!(e.counts(), [0; 4]);
    });
}

#[test]
fn child_failure_drops_all_iterations_and_keeps_other_roots() {
    let child = chain(vec![Action::Loop {
        count: arg(1),
        actions: vec![index()],
    }]);
    let root = chain(vec![repeat(2, vec![call(&child)]), output()]);
    let other = chain(vec![output()]);
    let (a, b, c) = (root.id(), other.id(), child.id());
    let cfg = validated(vec![root, other, child]);
    let text = with_log(|log| {
        let mut e = Engine::new(&cfg);
        for bad in [
            input(-1),
            input(0),
            input(10001),
            Rc::from([]),
            Rc::from([Value::Bool(true)]),
            Rc::from([Value::Float32(
                chainhub::value::FiniteF32::new(2.0).unwrap(),
            )]),
        ] {
            e.request(a, bad, log);
            e.request(b, input(42), log);
            assert_eq!(indices(&mut e, log), [42]);
            assert_eq!(e.counts(), [0; 4]);
        }
        e.request(a, input(2), log);
        for _ in 0..3 {
            e.step(Instant::now(), || false, no_send, log);
        }
        e.step(Instant::now(), || false, blocked, log);
        e.request(b, input(33), log);
        e.writable(|_, _| Err(io::ErrorKind::ConnectionReset.into()), log);
        assert_eq!(indices(&mut e, log), [33]);
        assert_eq!(e.counts(), [0; 4]);
    });
    for reason in [
        "Loop count requires int32",
        "Loop count requires 1..=10000",
        "argument 1 does not exist",
    ] {
        assert!(text.contains(reason));
    }
    assert!(text.contains(&format!(
        "root={a:?} chain={c:?} action=1.1 iteration=1 caller={a:?}:1.1 iteration=1 send failed"
    )));
}

#[test]
fn retrigger_during_second_child_wait_keeps_or_restarts_whole_loop() {
    for mode in [Retrigger::Ignore, Retrigger::Restart] {
        let child = chain(vec![wait(), output()]);
        let mut root = chain(vec![repeat(2, vec![call(&child), index()])]);
        root.retrigger = mode;
        let id = root.id();
        let cfg = validated(vec![root, child]);
        with_log(|log| {
            let mut e = Engine::new(&cfg);
            e.request(id, input(10), log);
            assert!(drain(&mut e, log).is_empty());
            e.expire(e.deadline().unwrap(), log);
            assert_eq!(indices(&mut e, log), [10, 1]);
            let old = e.deadlines.first_key_value().unwrap().1.clone();
            e.request(id, input(20), log);
            assert!(drain(&mut e, log).is_empty());
            if mode == Retrigger::Restart {
                e.finish_wait(e.deadline().unwrap(), old, log);
                assert_eq!(e.counts(), [1, 0, 1, 0]);
                e.expire(e.deadline().unwrap(), log);
                assert_eq!(indices(&mut e, log), [20, 1]);
            }
            e.expire(e.deadline().unwrap(), log);
            assert_eq!(
                indices(&mut e, log),
                [if mode == Retrigger::Restart { 20 } else { 10 }, 2]
            );
            assert_eq!(e.counts(), [0; 4]);
        });
    }
}

#[test]
fn wait_free_loop_yields_and_stops_clear_all_queues() {
    let long = chain(vec![repeat(10000, vec![repeat(10000, vec![index()])])]);
    let short = chain(vec![output()]);
    let sleeper = chain(vec![repeat(2, vec![wait()])]);
    let child = chain(vec![Action::StopAllChains]);
    let root = chain(vec![repeat(2, vec![call(&child), index()])]);
    let (a, b, c, d) = (long.id(), short.id(), sleeper.id(), root.id());
    let cfg = validated(vec![long, short, sleeper, root, child]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        for reason in ["tray", "action", "exit"] {
            e.request(c, input(99), log);
            assert!(drain(&mut e, log).is_empty());
            e.request(a, input(1), log);
            let now = Instant::now();
            for _ in 0..3 {
                e.step(now, || false, |_, _| Ok(()), log);
            }
            e.request(b, input(42), log);
            e.step(now, || false, no_send, log);
            e.step(
                now,
                || false,
                |bytes, _| {
                    assert_eq!(osc::decode(bytes).unwrap().arguments, [Value::Int32(42)]);
                    Ok(())
                },
                log,
            );
            assert_eq!(e.counts(), [2, 1, 1, 0]);
            if reason != "tray" {
                e.step(now, || false, blocked, log);
                assert_eq!(e.counts(), [2, 0, 1, 1]);
            }
            match reason {
                "action" => {
                    e.request(d, input(3), log);
                    assert_eq!(indices(&mut e, log), [1, 2]);
                }
                "tray" => e.stop(reason, || false, log),
                _ => e.terminate(reason, log),
            }
            assert_eq!(e.counts(), [0; 4]);
        }
    });
}
