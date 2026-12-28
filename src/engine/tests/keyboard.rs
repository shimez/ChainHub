use super::{calls::*, *};
use crate::keyboard::Keyboard;
use Action::Keyboard as K;
use KeyAction::*;
#[test]
fn monitor_fake_keys_and_consent() {
    use crate::inputs::history::Direction;
    let c = chain(vec![
        K(Down(4, 0)),
        K(Up(4)),
        K(Tap(5, 0, 10)),
        K(ReleaseAll),
    ]);
    let root = c.id();
    let cfg = validated(vec![c]);
    for consent in [false, true] {
        with_log(|log| {
            let k = Keyboard::new();
            let device = k.fake_output(0);
            let mut e = Engine::new(&cfg);
            e.keyboard = Some(k);
            let admission = e.admission.clone();
            let h = admission.history();
            h.monitor_for_test(Direction::Both, consent);
            e.request_from(root, input(1), log, None, h.arrival());
            settle(&mut e, log);
            let p = h.read_test(false);
            let rows = p["rows"].as_array().unwrap();
            assert_eq!(rows.len(), if consent { 4 } else { 0 });
            if consent {
                assert_eq!(
                    rows.iter()
                        .map(|r| r["operation"].as_str().unwrap())
                        .collect::<Vec<_>>(),
                    ["release_all", "tap", "up", "down"]
                );
                assert!(
                    rows.iter()
                        .all(|r| r["result"] == "api_ok" && r.get("key").is_none())
                );
            }
            let copied: serde_json::Value =
                serde_json::from_str(h.read_test(true)["text"].as_str().unwrap()).unwrap();
            let copied = copied.as_array().unwrap();
            assert_eq!(copied.len(), rows.len());
            for (item, row) in copied.iter().zip(rows) {
                assert_eq!(item["operation"], row["operation"]);
                assert!(item.get("key").is_none());
            }
            assert!(device.lock().unwrap().held.is_empty());
        });
    }
}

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
fn http_terminal_matrix() {
    use http::Failure::*;
    let id = Uuid::new_v4();
    for stop in [false, true] {
        let mut r = http::Request::new(id);
        r.stop_on_failure = chainhub::config::FailurePolicy(stop);
        let root = chain(vec![
            Action::HttpRequest(Box::new(r)),
            Action::osc("/after".into()),
        ]);
        let key = root.id();
        let mut raw = RawConfig {
            chains: vec![root],
            ..Default::default()
        };
        raw.http=serde_json::from_value(serde_json::json!({"enabled":true,"approvals":[],"profiles":[{"id":id,"name":"test","origin":"http://127.0.0.1:8080","auth":{"kind":"none"}}]})).unwrap();
        raw.confirm_http(id).unwrap();
        let cfg = raw.validate().unwrap();
        let text = with_log(|log| {
            let mut e = Engine::new(&cfg);
            for (result, advance) in [
                (Ok(299), true),
                (Err(Busy), !stop),
                (Err(Timeout), !stop),
                (Err(Connect), !stop),
                (Err(Transport), !stop),
                (Err(Status(429)), !stop),
                (Err(Status(500)), !stop),
                (Err(Invalid), false),
                (Err(Permission), false),
                (Err(Tls), false),
                (Err(Size), false),
                (Err(Internal), false),
                (Err(Cancelled), false),
                (Err(Status(200)), false),
            ] {
                e.request(key, input(1), log);
                e.ready.pop_front().unwrap();
                let run = e.runs.remove(&key).unwrap();
                e.http_result(
                    run,
                    log,
                    1,
                    http::Outcome {
                        result,
                        started: !matches!(result, Err(Busy | Permission | Invalid)),
                        elapsed: Duration::from_millis(10),
                    },
                );
                assert_eq!(drain(&mut e, log).len(), usize::from(advance), "{result:?}");
                assert_eq!(e.active_count(), 0);
            }
        });
        assert_eq!(
            text.matches("decision=continued").count(),
            if stop { 0 } else { 6 }
        );
        assert_eq!(
            text.matches("decision=stopped").count(),
            if stop { 13 } else { 7 }
        );
    }
}
#[test]
fn http_failure_key_ownership_and_expiry() {
    use serde_json::json;
    use std::io::{Read, Write};
    for (stop, expired) in [
        (true, false),
        (false, false),
        #[cfg(feature = "trial")]
        (false, true),
    ] {
        #[cfg(feature = "trial")]
        crate::trial::boundary(-1);
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let id = Uuid::new_v4();
        let mut r = http::Request::new(id);
        r.stop_on_failure = chainhub::config::FailurePolicy(stop);
        let mut root = chain(vec![K(Down(4, 0)), Action::HttpRequest(Box::new(r))]);
        root.retrigger = Retrigger::Restart;
        let release = chain(vec![K(ReleaseAll)]);
        let ids = [root.id(), release.id()];
        let mut raw = RawConfig {
            chains: vec![root, release],
            ..Default::default()
        };
        raw.http=serde_json::from_value(json!({"enabled":true,"approvals":[],"profiles":[{"id":id,"name":"P","origin":format!("http://{}",l.local_addr().unwrap()),"auth":{"kind":"none"}}]})).unwrap();
        raw.confirm_http(id).unwrap();
        let cfg = raw.validate().unwrap();
        with_log(|log| {
            let k = Keyboard::new();
            let m = k.fake_output(0);
            let mut e = Engine::new(&cfg);
            e.http = Some(Arc::default());
            e.keyboard = Some(k.clone());
            e.request(ids[0], input(1), log);
            settle(&mut e, log);
            assert_eq!(m.lock().unwrap().held, [30]);
            let end = Instant::now() + Duration::from_secs(4);
            l.set_nonblocking(true).unwrap();
            let mut s = loop {
                if let Ok((s, _)) = l.accept() {
                    break s;
                }
                assert!(Instant::now() < end);
                std::thread::yield_now();
            };
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            assert!(s.read(&mut [0; 512]).unwrap() > 0);
            #[cfg(feature = "trial")]
            if expired {
                crate::trial::boundary(0);
                k.expire_output();
                e.request(ids[0], input(1), log);
                assert_eq!(e.next, 1);
            }
            s.write_all(b"HTTP/1.1 503 Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            while !e.poll_http(log) {
                assert!(Instant::now() < end);
                std::thread::yield_now();
            }
            assert_eq!(e.active_count(), 0);
            assert!(!e.poll_http(log));
            if !stop && !expired {
                assert_eq!(m.lock().unwrap().held, [30]);
                e.request(ids[1], input(1), log);
                settle(&mut e, log);
            }
            while !m.lock().unwrap().held.is_empty() {
                assert!(Instant::now() < end);
                k.service_output();
                std::thread::yield_now()
            }
            e.terminate("exit", log);
        });
    }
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
fn learn_keeps_hold_and_allows_the_original_run_to_release() {
    for mode in [Retrigger::Ignore, Retrigger::Restart] {
        let cfg = config(vec![(mode, vec![K(Down(4, 1)), wait(), K(Up(4))])]);
        with_log(|log| {
            let k = Keyboard::new();
            let m = k.fake_output(0);
            let mut e = Engine::new(&cfg);
            e.keyboard = Some(k);
            let id = cfg.config().chains[0].id();
            e.request(id, input(3000), log);
            settle(&mut e, log);
            e.admission.transition();
            e.request(id, input(1), log);
            assert_eq!(e.next, 1);
            assert_eq!(m.lock().unwrap().held, [162, 30]);
            e.expire(e.deadline().unwrap(), log);
            settle(&mut e, log);
            assert!(m.lock().unwrap().held.is_empty());
            assert_eq!(e.active_count(), 0);
        });
    }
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
