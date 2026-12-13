use super::*;

pub(super) fn call(chain: &Chain) -> Action {
    Action::CallChain {
        chain_id: chain.id(),
    }
}

pub(super) fn chain(actions: Vec<Action>) -> Chain {
    let mut c = Chain::new("test".into());
    c.actions = actions;
    c
}

pub(super) fn validated(chains: Vec<Chain>) -> ValidatedConfig {
    RawConfig {
        chains,
        ..Default::default()
    }
    .validate()
    .unwrap()
}

pub(super) fn drain(e: &mut Engine<'_>, log: &mut Log) -> Vec<osc::Message> {
    let mut out = vec![];
    for _ in 0..100 {
        if !e.has_ready() {
            return out;
        }
        e.step(
            Instant::now(),
            || false,
            |bytes, _| {
                out.push(osc::decode(bytes).unwrap());
                Ok(())
            },
            log,
        );
    }
    panic!("ready queue did not drain")
}

#[test]
fn nested_calls_share_typed_input_and_return_in_order() {
    let empty = chain(vec![]);
    let leaf = chain(vec![Action::Osc {
        address: "/leaf".into(),
        arguments: (1..=4).map(arg).collect(),
        destination_override: None,
    }]);
    let mid = chain(vec![call(&leaf), call(&empty), Action::osc("/mid".into())]);
    let root = chain(vec![call(&mid), Action::osc("/root".into())]);
    let id = root.id();
    let cfg = validated(vec![root, mid, leaf, empty]);
    let args: Rc<[Value]> = Rc::from([
        Value::Int32(9),
        Value::Float32(chainhub::value::FiniteF32::new(1.25).unwrap()),
        Value::String("日本語".into()),
        Value::Bool(true),
    ]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        e.request(id, args.clone(), log);
        let out = drain(&mut e, log);
        assert_eq!(
            out.iter().map(|m| m.address.as_str()).collect::<Vec<_>>(),
            ["/leaf", "/mid", "/root"]
        );
        assert_eq!(out[0].arguments, &*args);
        assert_eq!(e.sequence().1, 1);
        assert_eq!(e.counts(), [0; 4]);
    });
}

#[test]
fn shared_child_and_direct_trigger_only_retrigger_their_own_root() {
    for mode in [Retrigger::Ignore, Retrigger::Restart] {
        let mut c = chain(vec![wait(), output()]);
        c.retrigger = mode;
        let a = chain(vec![call(&c)]);
        let mut b = chain(vec![call(&c)]);
        b.retrigger = Retrigger::Restart;
        let ids = [a.id(), b.id(), c.id()];
        let cfg = validated(vec![a, b, c]);
        with_log(|log| {
            let mut e = Engine::new(&cfg);
            for (i, id) in ids.into_iter().enumerate() {
                e.request(id, input(10 + i as i32), log);
            }
            assert!(drain(&mut e, log).is_empty());
            assert_eq!(e.counts(), [3, 0, 3, 0]);
            for (i, id) in ids.into_iter().enumerate() {
                e.request(id, input(20 + i as i32), log);
            }
            assert!(drain(&mut e, log).is_empty());
            assert_eq!(e.counts(), [3, 0, 3, 0]);
            let mut values = vec![];
            while let Some(t) = e.deadline() {
                e.expire(t, log);
                for m in drain(&mut e, log) {
                    let Value::Int32(v) = m.arguments[0] else {
                        panic!()
                    };
                    values.push(v);
                }
            }
            values.sort();
            assert_eq!(
                values,
                if mode == Retrigger::Ignore {
                    [10, 12, 21]
                } else {
                    [10, 21, 22]
                }
            );
            assert_eq!(e.counts(), [0; 4]);
        });
    }
}

#[test]
fn child_failure_aborts_only_its_root_and_identifies_the_call_site() {
    let child = chain(vec![wait(), output()]);
    let parent = chain(vec![call(&child), output()]);
    let other = chain(vec![output()]);
    let (a, b, c) = (parent.id(), other.id(), child.id());
    let cfg = validated(vec![parent, other, child]);
    let text = with_log(|log| {
        let mut e = Engine::new(&cfg);
        for args in [Rc::<[Value]>::from([]), Rc::from([Value::Bool(false)])] {
            e.request(a, args, log);
            e.request(b, input(99), log);
            let out = drain(&mut e, log);
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].arguments, [Value::Int32(99)]);
            assert_eq!(e.counts(), [0; 4]);
        }
        e.request(a, input(1), log);
        assert!(drain(&mut e, log).is_empty());
        e.expire(e.deadline().unwrap(), log);
        e.step(Instant::now(), || false, blocked, log);
        e.writable(|_, _| Err(io::ErrorKind::ConnectionReset.into()), log);
        assert_eq!(e.counts(), [0; 4]);
    });
    assert!(text.contains(&format!(
        "root={a:?} chain={c:?} action=1 caller={a:?}:1 argument 1 does not exist"
    )));
    assert!(text.contains("Wait requires int32"));
    assert!(text.contains(&format!("chain={c:?} action=2 caller={a:?}:1 send failed")));
}

#[test]
fn child_stop_preserves_its_caller_but_external_stops_remove_every_frame() {
    let stop = chain(vec![Action::StopAllChains, Action::osc("/child".into())]);
    let parent = chain(vec![call(&stop), Action::osc("/parent".into())]);
    let sleeper = chain(vec![wait(), output()]);
    let other = chain(vec![call(&sleeper)]);
    let (a, b) = (parent.id(), other.id());
    let cfg = validated(vec![parent, stop, other, sleeper]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        for reason in ["action", "tray", "exit"] {
            e.request(b, input(100), log);
            assert!(drain(&mut e, log).is_empty());
            let deadline = e.deadline().unwrap();
            match reason {
                "action" => {
                    e.request(a, input(1), log);
                    let out = drain(&mut e, log);
                    assert_eq!(
                        out.iter().map(|m| m.address.as_str()).collect::<Vec<_>>(),
                        ["/child", "/parent"]
                    );
                }
                "tray" => e.stop(reason, || false, log),
                _ => e.terminate(reason, log),
            }
            e.expire(deadline, log);
            assert_eq!(e.counts(), [0; 4]);
        }
    });
}

#[test]
fn repeated_call_rejects_stale_registration_at_identical_position() {
    let child = chain(vec![wait(), output()]);
    let mut root = chain(vec![call(&child), call(&child)]);
    root.retrigger = Retrigger::Restart;
    let id = root.id();
    let cfg = validated(vec![root, child]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        let now = Instant::now();
        e.request(id, input(10), log);
        e.step(now, || false, no_send, log);
        e.step(now, || false, no_send, log);
        let old_wait = e.deadlines.first_key_value().unwrap().1.clone();
        e.expire(e.deadline().unwrap(), log);
        e.step(now, || false, blocked, log);
        let old_write = e.writes[0].clone();
        e.writable(|_, _| Ok(()), log);
        // Return, re-enter, wait. Deliver the old identity with the current deadline.
        for _ in 0..3 {
            e.step(now, || false, no_send, log);
        }
        let deadline = e.deadline().unwrap();
        e.finish_wait(deadline, old_wait, log);
        assert_eq!(e.counts(), [1, 0, 1, 0]);
        e.expire(deadline, log);
        e.step(now, || false, blocked, log);
        e.writes.push_front(old_write);
        e.writable(no_send, log);
        e.writable(blocked, log);
        assert_eq!(e.counts(), [1, 0, 0, 1]);
        let stale = e.writes[0].clone();
        e.request(id, input(20), log);
        assert!(drain(&mut e, log).is_empty());
        e.expire(e.deadline().unwrap(), log);
        e.step(now, || false, blocked, log);
        e.writes.push_front(stale);
        e.writable(no_send, log);
        e.writable(
            |b, _| {
                assert_eq!(osc::decode(b).unwrap().arguments, [Value::Int32(20)]);
                Ok(())
            },
            log,
        );
        e.writable(no_send, log);
        assert_eq!(e.counts(), [1, 1, 0, 0]);
        e.stop("tray", || false, log);
        assert_eq!(e.counts(), [0; 4]);
    });
}

#[test]
fn consecutive_empty_calls_yield_to_other_roots_and_stop() {
    let empty = chain(vec![]);
    let long = chain(vec![call(&empty); 1000]);
    let short = chain(vec![output()]);
    let (a, b) = (long.id(), short.id());
    let cfg = validated(vec![long, short, empty]);
    with_log(|log| {
        let mut e = Engine::new(&cfg);
        e.request(a, input(1), log);
        e.request(b, input(2), log);
        e.step(Instant::now(), || false, no_send, log);
        e.step(Instant::now(), || false, |_, _| Ok(()), log);
        assert_eq!(e.counts(), [1, 1, 0, 0]);
        assert!(e.runs.contains_key(&a));
        e.stop("tray", || false, log);
        assert_eq!(e.counts(), [0; 4]);
    });
}
