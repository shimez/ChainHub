use super::*;

#[test]
fn selection_is_bound_to_the_owner_subscription_and_recovery() {
    let status = crate::core::Status::new(|| {});
    let p = &status.inputs;
    let mut c = Control::default();
    let token = start(&mut c, p, Instant::now(), Mode::Learn);
    let history = p.admission.history();
    let push = || {
        history.osc(
            history.arrival().unwrap(),
            "127.0.0.1:9".parse().unwrap(),
            b"/x\0\0,i\0\0\0\0\0\x01",
        )
    };
    push();
    let choose = |number, subscription, id, generation| Request::Choose {
        token,
        session: 1,
        number,
        subscription,
        id,
        generation,
    };
    let run = |c: &mut Control, req| c.selection(&status, 7, req, Instant::now());
    assert_eq!(run(&mut c, choose(1, 1, 1, 6)).0, 422);
    assert_eq!(run(&mut c, choose(2, 1, 999, 7)).0, 422);
    history.change(Action::Retry);
    push();
    push();
    assert_eq!(run(&mut c, choose(3, 1, 2, 7)).0, 422);
    assert_eq!(run(&mut c, choose(4, 2, 1, 7)).0, 422);
    assert_eq!(run(&mut c, choose(4, 2, 2, 7)).0, 410);
    assert!(c.active());
    let (code, result) = run(&mut c, choose(5, 2, 2, 7));
    assert_eq!(code, 200);
    assert_eq!(
        result["condition"],
        json!({"kind":"osc","address":"/x","arguments":[{"type":"int32","value":1}]})
    );
    assert_eq!(result["inputs"]["osc"], "resync");
    assert!(!c.active() && history.arrival().is_none());
    assert_eq!(run(&mut c, choose(6, 2, 2, 7)).0, 410);
    let ready = || Request::Ready {
        generation: 7,
        base: 2,
        midi: None,
    };
    c.drain(p, || Err(std::io::ErrorKind::WouldBlock.into()));
    assert_eq!(run(&mut c, ready()).1["osc"], "ready");
    p.invalidate();
    assert_eq!(run(&mut c, ready()).0, 422);
}

#[test]
fn invalidate_after_precheck_cannot_adopt_new_boundary() {
    for mode in [Mode::Learn, Mode::Monitor] {
        let p = Port::new(Default::default());
        let mut c = Control::default();
        let old = p.boundary.load(SeqCst);
        assert!(p.valid(old));
        let req = Request::Start {
            direction: None,
            mode,
            generation: 7,
            base: 0,
            request_id: Uuid::new_v4(),
            keys: false,
            source: Source::All,
            port: None,
        };
        p.invalidate();
        let permit = p.exclusive.clone().try_acquire_owned().unwrap();
        assert_eq!(
            c.commit(&p, 7, req, Some(permit), Instant::now(), old).0,
            503
        );
        assert!(!c.active() && p.exclusive.try_acquire().is_ok());
        assert_eq!(p.snapshot()["mode"], "idle");
        assert_eq!(p.snapshot()["starts_paused"], false);
        p.barrier(1, true);
        p.barrier(4, true);
        p.barrier(2, true);
        for flag in [1, 2, 4] {
            assert!(!p.valid(p.boundary.load(SeqCst)));
            p.barrier(flag, false);
        }
        assert!(p.valid(p.boundary.load(SeqCst)));
        assert!(!p.valid(old));
    }
}
#[test]
fn public_status_contains_no_owner_data() {
    for mode in [Mode::Learn, Mode::Monitor] {
        let p = Port::new(Default::default());
        let mut c = Control::default();
        let token = start(&mut c, &p, Instant::now(), mode);
        let s = p.snapshot();
        assert_eq!(
            s["mode"],
            if mode == Mode::Learn {
                "learn"
            } else {
                "monitor"
            }
        );
        assert_eq!(s["starts_paused"], mode == Mode::Learn);
        assert!(!s.to_string().contains(&token.to_string()));
        assert_eq!(s.as_object().unwrap().len(), 5);
    }
}

#[tokio::test]
async fn cancelled_commands_and_busy_operations_cannot_take_ownership() {
    use futures_util::FutureExt;
    let status = crate::core::Status::new(|| {});
    let p = &status.inputs;
    let mut c = Control::default();
    let start = || {
        p.submit(Request::Start {
            direction: None,
            mode: Mode::Learn,
            generation: 0,
            base: 0,
            request_id: Uuid::new_v4(),
            keys: false,
            source: Source::All,
            port: None,
        })
    };
    let busy = p.exclusive.try_acquire().unwrap();
    assert_eq!(start().await.0, 409);
    drop(busy);
    assert!(start().now_or_never().is_none());
    assert!(c.service(&status, 0));
    assert!(!c.active());
    let mut pending = Box::pin(start());
    assert!(pending.as_mut().now_or_never().is_none());
    p.invalidate();
    assert!(c.service(&status, 0));
    assert_eq!(pending.await.0, 503);
    let mut pending = Box::pin(start());
    assert!(pending.as_mut().now_or_never().is_none());
    p.offline();
    assert_eq!(pending.await.0, 503);
    assert!(p.exclusive.try_acquire().is_ok());
    assert_eq!(p.admission.stamp(), 0);
}

fn start(c: &mut Control, p: &Port, now: Instant, mode: Mode) -> Uuid {
    let permit = p.exclusive.clone().try_acquire_owned().unwrap();
    let request = Request::Start {
        direction: None,
        mode,
        generation: 7,
        base: 0,
        request_id: Uuid::new_v4(),
        keys: true,
        source: Source::All,
        port: None,
    };
    let (code, v) = c.apply(p, 7, request, Some(permit), now);
    assert_eq!(code, 200);
    assert_eq!(v["keys_ms"], v["limit_ms"]);
    serde_json::from_value(v["token"].clone()).unwrap()
}
#[test]
fn hard_deadlines_and_keyboard_consent_do_not_slide() {
    for (mode, seconds) in [(Mode::Learn, 60), (Mode::Monitor, 600)] {
        let p = Port::new(Default::default());
        let mut c = Control::default();
        let t = Instant::now();
        let token = start(&mut c, &p, t, mode);
        let heartbeat = |number| Request::Update {
            action: Action::Heartbeat,
            token,
            session: 1,
            number,
        };
        for s in (2..seconds).step_by(2) {
            let (code, v) = c.apply(&p, 7, heartbeat(s), None, t + Duration::from_secs(s));
            assert_eq!(code, 200);
            assert_eq!(v["keys_ms"], 1000 * (seconds - s));
            assert_eq!(p.admission.accepts(0), mode == Mode::Monitor);
            assert!(p.exclusive.try_acquire().is_err());
        }
        let end = t + Duration::from_secs(seconds);
        assert_eq!(
            c.apply(
                &p,
                7,
                heartbeat(seconds),
                None,
                end - Duration::from_nanos(1)
            )
            .0,
            200
        );
        for delta in [0, 1] {
            assert_eq!(
                c.apply(
                    &p,
                    7,
                    heartbeat(seconds + 1),
                    None,
                    end + Duration::from_nanos(delta)
                )
                .0,
                410
            );
        }
        assert!(p.exclusive.try_acquire().is_ok());
        assert!(p.admission.history().arrival().is_none());
        assert!(c.deadline().is_none());
        assert_eq!(
            p.admission.stamp(),
            if mode == Mode::Monitor { 0 } else { 2 }
        );
    }
}
#[test]
fn monitor_updates_and_copy_do_not_move_the_absolute_deadline() {
    let p = Port::new(Default::default());
    let mut c = Control::default();
    let t = Instant::now();
    let token = start(&mut c, &p, t, Mode::Monitor);
    let hard = t + MINUTE * 10;
    let mut number = 0;
    for s in (1..600).step_by(3) {
        for action in [
            Action::Heartbeat,
            Action::Pause,
            Action::Clear,
            Action::Resume,
        ] {
            number += 1;
            let update = Request::Update {
                token,
                session: 1,
                number,
                action,
            };
            let (code, v) = c.apply(&p, 7, update, None, t + Duration::from_secs(s));
            assert_eq!(code, 200);
            let lease = c.lease.as_ref().unwrap();
            assert_eq!(lease.hard, hard);
            assert!(lease.until <= hard);
            if let Some(sub) = v["subscription"].as_u64() {
                let (_, page) = p.admission.history().page(1, sub, 0, true, None);
                assert_eq!(page["text"], "[]");
            }
        }
    }
    c.expire(&p, hard);
    assert!(!c.active());
    assert!(p.exclusive.try_acquire().is_ok());
    assert!(p.admission.history().arrival().is_none());
}
#[test]
fn stale_heartbeat_never_renews_and_lost_ack_cannot_reopen() {
    let p = Port::new(Default::default());
    let mut c = Control::default();
    let t = Instant::now();
    let token = start(&mut c, &p, t, Mode::Learn);
    for (session, number, code) in [(1, 2, 200), (1, 2, 410), (1, 1, 410), (3, 3, 410)] {
        let req = Request::Update {
            action: Action::Heartbeat,
            session,
            number,
            token,
        };
        assert_eq!(
            c.apply(
                &p,
                7,
                req,
                None,
                if code == 200 {
                    t
                } else {
                    t + TTL - Duration::from_nanos(1)
                }
            )
            .0,
            code
        );
    }
    assert!(c.active());
    c.expire(&p, t + TTL);
    assert!(!c.active());
    for base in [0, 2] {
        let request = Request::Start {
            direction: None,
            mode: Mode::Learn,
            generation: 7,
            base,
            request_id: c.last_start.unwrap(),
            keys: false,
            source: Source::All,
            port: None,
        };
        assert_eq!(c.apply(&p, 7, request, None, t + TTL).0, 409);
    }
}
#[test]
fn sustained_udp_budget_errors_and_recovery_are_osc_only() {
    let p = Port::new(Default::default());
    let mut c = Control::default();
    start(&mut c, &p, Instant::now(), Mode::Learn);
    p.invalidate();
    c.expire(&p, Instant::now());
    for _ in 0..500 {
        let mut reads = 0;
        c.drain(&p, || {
            reads += 1;
            Ok(())
        });
        assert_eq!(reads, 8);
        assert_eq!(p.snapshot()["osc"], "resync");
        assert!(p.admission.accepts(2));
        assert!(!p.admission.accepts(0) && !p.admission.accepts(1));
    }
    c.drain(&p, || Err(std::io::Error::other("fault")));
    assert_eq!(p.snapshot()["osc"], "error");
    assert!(c.draining);
    c.drain(&p, || Err(std::io::ErrorKind::WouldBlock.into()));
    assert_eq!(p.snapshot()["osc"], "ready");
    assert!(!c.draining);
}
