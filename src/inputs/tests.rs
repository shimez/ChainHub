use super::*;

#[tokio::test]
async fn cancelled_commands_and_busy_operations_cannot_take_ownership() {
    use futures_util::FutureExt;
    let status = crate::core::Status::new(|| {});
    let p = &status.inputs;
    let mut c = Control::default();
    let start = || {
        p.submit(Request::Start {
            mode: Mode::Learn,
            generation: 0,
            base: 0,
            request_id: Uuid::new_v4(),
            keys: false,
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
        mode,
        generation: 7,
        base: 0,
        request_id: Uuid::new_v4(),
        keys: true,
    };
    let (code, v) = c.apply(p, 7, request, Some(permit), now);
    assert_eq!(code, 200);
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
            assert_eq!(v["keys_ms"], 60_000u64.saturating_sub(1000 * s));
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
        assert_eq!(
            p.admission.stamp(),
            if mode == Mode::Monitor { 0 } else { 2 }
        );
    }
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
            mode: Mode::Learn,
            generation: 7,
            base,
            request_id: c.last_start.unwrap(),
            keys: false,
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
