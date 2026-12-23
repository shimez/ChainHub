use super::{calls::*, *};
use crate::keyboard::Keyboard;
use Action::Keyboard as K;
use KeyAction::*;

fn settle(e: &mut Engine<'_>, log: &mut Log) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(3);
    let mut sent = vec![];
    loop {
        assert!(Instant::now() < end);
        let k = e.keyboard.clone().unwrap();
        k.service_output();
        e.poll_keys(log);
        sent.extend(drain(e, log).into_iter().map(|m| m.address));
        if e.key_wait.is_empty() && k.reset_deadline().is_none() {
            break;
        }
        std::thread::yield_now();
    }
    sent
}
#[test]
fn call_loop_ownership_stop_other_and_tray() {
    let child = chain(vec![K(Down(4, 1)), K(Tap(5, 1, 1))]);
    let parent = chain(vec![Action::Loop {
        count: ValueSource::Fixed {
            value: Value::Int32(2),
        },
        actions: vec![call(&child)],
    }]);
    let sleeper = chain(vec![K(Down(6, 1)), wait()]);
    let stop = chain(vec![
        Action::StopAllChains,
        Action::osc("/continued".into()),
        K(Down(7, 0)),
    ]);
    let up = chain(vec![K(Up(4))]);
    let ids = [parent.id(), sleeper.id(), stop.id(), up.id()];
    let cfg = validated(vec![parent, child, sleeper, stop, up]);
    let encoded = cfg.to_json().unwrap();
    assert_eq!(
        ValidatedConfig::from_json(&encoded).unwrap().config(),
        cfg.config()
    );
    with_log(|log| {
        let k = Keyboard::new();
        let m = k.fake_output(0);
        let mut e = Engine::new(&cfg);
        e.keyboard = Some(k);
        e.request(ids[0], input(1), log);
        settle(&mut e, log);
        assert_eq!(m.lock().unwrap().held, [162, 30]);
        e.request(ids[3], input(1), log);
        settle(&mut e, log);
        assert!(m.lock().unwrap().held.is_empty());
        for id in &ids[..2] {
            e.request(*id, input(3000), log);
            settle(&mut e, log);
        }
        assert_eq!(e.active_count(), 1);
        e.request(ids[2], input(1), log);
        assert_eq!(settle(&mut e, log), ["/continued"]);
        assert_eq!(m.lock().unwrap().held, [32]);
        assert_eq!(e.active_count(), 0);
        e.stop("tray", || false, log);
        settle(&mut e, log);
        assert!(m.lock().unwrap().held.is_empty());
    });
}
#[test]
fn restart_waits_ignore_preserves_release_does_not_stop() {
    for mode in [Retrigger::Restart, Retrigger::Ignore] {
        let cfg = config(vec![
            (mode, vec![K(Down(4, 1)), wait(), K(Down(5, 0))]),
            (mode, vec![K(ReleaseAll), Action::osc("/ok".into())]),
        ]);
        let a = cfg.config().chains[0].id();
        let b = cfg.config().chains[1].id();
        with_log(|log| {
            let k = Keyboard::new();
            let m = k.fake_output(0);
            let mut e = Engine::new(&cfg);
            e.keyboard = Some(k);
            for _ in 0..2 {
                e.request(a, input(1000), log);
                settle(&mut e, log);
            }
            assert_eq!(
                m.lock().unwrap().events.len(),
                if mode == Retrigger::Restart { 6 } else { 2 }
            );
            e.request(b, input(1), log);
            assert_eq!(settle(&mut e, log), ["/ok"]);
            assert!(m.lock().unwrap().held.is_empty());
            e.expire(e.deadline().unwrap(), log);
            settle(&mut e, log);
            assert_eq!(m.lock().unwrap().held, [48]);
            e.stop("tray", || false, log);
            settle(&mut e, log);
        });
    }
}
#[test]
fn long_tap_does_not_block_osc_and_error_reclaims() {
    let cfg = config(vec![
        (Retrigger::Restart, vec![K(Tap(4, 0, 86400000))]),
        (Retrigger::Ignore, vec![Action::osc("/independent".into())]),
        (Retrigger::Ignore, vec![K(Down(5, 1)), wait()]),
    ]);
    let chains = &cfg.config().chains;
    with_log(|log| {
        let k = Keyboard::new();
        let m = k.fake_output(0);
        let mut e = Engine::new(&cfg);
        e.keyboard = Some(k.clone());
        for c in chains {
            e.request(c.id(), input(-1), log)
        }
        assert_eq!(drain(&mut e, log)[0].address, "/independent");
        let until = Instant::now() + Duration::from_secs(2);
        while e.active_count() > 1 || m.lock().unwrap().events.len() < 5 {
            assert!(Instant::now() < until);
            e.poll_keys(log);
            drain(&mut e, log);
            std::thread::yield_now()
        }
        assert_eq!(m.lock().unwrap().held, [30]);
        e.stop("tray", || false, log);
        settle(&mut e, log);
        assert!(m.lock().unwrap().held.is_empty());
    });
}
#[cfg(feature = "trial")]
#[test]
fn trial_boundary_preserves_accepted_work() {
    let cfg = config(vec![
        (Retrigger::Restart, vec![K(Down(4, 1))]),
        (
            Retrigger::Restart,
            vec![
                K(Down(5, 1)),
                K(Tap(6, 0, 20)),
                Action::osc("/after".into()),
            ],
        ),
    ]);
    let ids: Vec<_> = cfg.config().chains.iter().map(Chain::id).collect();
    with_log(|log| {
        crate::trial::boundary(-1);
        let k = Keyboard::new();
        let m = k.fake_output(0);
        let mut e = Engine::new(&cfg);
        e.keyboard = Some(k.clone());
        e.request(ids[0], input(1), log);
        settle(&mut e, log);
        e.request(ids[1], input(1), log);
        drain(&mut e, log);
        let until = Instant::now() + Duration::from_secs(2);
        while !m.lock().unwrap().held.contains(&46) {
            assert!(Instant::now() < until);
            e.poll_keys(log);
            drain(&mut e, log);
        }
        crate::trial::boundary(0);
        k.expire_output();
        e.request(ids[1], input(1), log);
        assert_eq!(e.next, 2);
        assert_eq!(settle(&mut e, log), ["/after"]);
        while !m.lock().unwrap().held.is_empty() {
            assert!(Instant::now() < until);
            std::thread::yield_now()
        }
        e.stop("tray", || false, log);
        settle(&mut e, log);
    });
}
