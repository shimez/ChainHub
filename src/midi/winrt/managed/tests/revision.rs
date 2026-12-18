use super::*;

fn outputs() -> (State, Stamp, Stamp, Stamp) {
    let mut st = fixture(vec![usb(1, Input), usb(2, Output), usb(3, Output)]);
    let input = open(&mut st, 1);
    let a = open(&mut st, 2);
    let b = open(&mut st, 3);
    (st, input, a, b)
}
#[test]
fn r01_action_preparation_stall() {
    let (mut st, _, out, _) = outputs();
    let t = st.action(out, 1, msg(2), ZERO).unwrap();
    let p = st.prepare_head(out.serial, MS * 800).unwrap();
    st.tick(SECOND);
    assert_eq!(t.result.get(), Some(&Outcome::Unsent));
    assert_eq!(st.leases[&2].deadline(), Some(MS * 1800));
    st.tick(MS * 1799);
    assert!(st.current(out));
    assert!(!st.prepared(p, true, MS * 1800));
    assert_eq!(st.leases[&2].quarantine, Some(Stage::Send));
    assert!(st.reserve(id(2), LIMIT).is_none());
    assert!(st.action(out, 2, msg(2), LIMIT).is_none());
    assert_eq!(t.result.get(), Some(&Outcome::Unsent));
}
#[test]
fn r02_forward_preparation_stall() {
    let (mut st, input, out, _) = outputs();
    st.route(input, msg(6), vec![], Some(out));
    let p = st.prepare_head(2, ZERO).unwrap();
    assert_eq!(st.leases[&2].deadline(), Some(SECOND));
    st.tick(SECOND);
    assert_eq!(st.leases[&2].quarantine, Some(Stage::Send));
    assert!(!st.prepared(p, true, LIMIT));
    assert_eq!((st.drops.forward, st.drops.forward_unknown), (1, 0));
}
#[test]
fn r03_same_bytes_are_not_the_same_request() {
    for case in 0..4 {
        let (mut st, input, out, _) = outputs();
        if case == 3 {
            st.route(input, msg(5), vec![], Some(out))
        }
        let t = st.action(out, 1, msg(5), ZERO).unwrap();
        let req = st.prepare_head(2, MS * 800).unwrap();
        match case {
            0 => st.stop_origin(Some(1), MS * 900),
            1 => st.tick(SECOND),
            2 => assert!(st.apply(st.regs.clone())),
            _ => st.invalidate(input.serial),
        }
        let current = st.leases[&2].stamp;
        let next = st.action(current, 2, msg(5), SECOND).unwrap();
        assert!(!st.prepared(req, true, SECOND));
        assert!(st.leases[&2].running.is_none());
        assert_eq!(st.drops.forward, 0);
        assert!(next.result.get().is_none());
        assert_eq!(
            t.result.get(),
            Some(if case == 0 {
                &Outcome::Stopped
            } else {
                &Outcome::Unsent
            })
        );
        let req = st.prepare_head(2, SECOND).unwrap();
        assert!(st.prepared(req, true, SECOND));
        st.returned(current, Ok(()), SECOND + MS);
        assert!(next.continues(&st, Some(2)));
    }
}
#[test]
fn r04_blocked_worker_peer_and_exit() {
    let (mut st, input, out, peer) = outputs();
    st.route(input, msg(2), vec![], Some(out));
    let p = st.prepare_head(2, ZERO).unwrap();
    let h = Shared::new();
    *h.state.lock().unwrap() = st;
    let (tx, entered) = mpsc::channel();
    let (resume, rx) = mpsc::channel();
    let worker = h.clone();
    let stalled = thread::spawn(move || {
        owner::send_one(
            &worker,
            p,
            |_| {
                tx.send(()).unwrap();
                rx.recv().unwrap();
                Ok(())
            },
            |_| panic!("stale send"),
        )
    });
    entered.recv_timeout(SECOND).unwrap();
    let mut st = h.state.lock().unwrap();
    st.tick(SECOND);
    assert!(!st.current(out));
    let t = st.action(peer, 7, msg(1), SECOND).unwrap();
    let p = st.prepare_head(peer.serial, SECOND).unwrap();
    assert!(st.prepared(p, true, SECOND + MS));
    st.returned(peer, Ok(()), SECOND + MS * 2);
    assert!(t.continues(&st, Some(7)));
    assert_eq!(st.shutdown(LIMIT), LIMIT * 2);
    assert_eq!(st.shutdown(LIMIT + MS), LIMIT * 2);
    assert_eq!(st.leases.len(), 3);
    drop(st);
    resume.send(()).unwrap();
    stalled.join().unwrap().unwrap();
    assert_eq!(h.state.lock().unwrap().drops.forward, 1);
}
#[test]
fn r05_explicit_retry_after_thread_exit() {
    let h = Shared::new();
    h.edit(|s, _| assert!(s.apply(vec![usb(1, Input)])));
    let shared = h.clone();
    let manager = thread::spawn(move || {
        supervisor::drive(
            shared,
            |h, src, epoch| {
                if epoch == 1 {
                    return Err(Stage::Initialize.fault(Reason::Other));
                }
                assert_eq!(epoch, 2);
                h.edit(|s, _| s.signal(src, epoch, Event::Complete));
                drop(
                    h.wake
                        .wait_while(h.state.lock().unwrap(), |s| s.exit.is_none())
                        .unwrap(),
                );
                Ok(())
            },
            |_, _| unreachable!(),
        )
    });
    let src = Midi(Input);
    let wait = |pending: fn(&Lane) -> bool| {
        let (st, limit) = h
            .wake
            .wait_timeout_while(h.state.lock().unwrap(), LIMIT, |s| {
                pending(s.inventory.get(src))
            })
            .unwrap();
        assert!(!limit.timed_out());
        st.inventory.get(src).epoch
    };
    assert_eq!(wait(|l| l.recovery != Recovery::Retryable), 1);
    h.edit(|s, _| {
        assert!(s.retry_watch(src));
        assert!(!s.retry_watch(src));
    });
    assert_eq!(wait(|l| !l.complete), 2);
    h.edit(State::shutdown);
    assert!(manager.join().unwrap().watchers.is_empty());
}
#[test]
fn r06_unconfirmed_watcher_never_replaced() {
    for stage in [Stage::Close, Stage::Revoke] {
        let h = Shared::new();
        let (mut st, _, _, other) = outputs();
        let src = Midi(Input);
        st.signal(src, 1, Event::Stopped);
        assert!(!st.retry_watch(src));
        st.watch_finished(src, Err(stage.fault(Reason::Other)));
        for _ in 0..32 {
            assert!(!st.retry_watch(src))
        }
        assert!(st.current(other));
        assert_eq!(st.inventory.get(src).epoch, 1);
        st.shutdown(ZERO);
        *h.state.lock().unwrap() = st;
        let report = supervisor::drive(h, |_, _, _| unreachable!(), |_, _| unreachable!());
        assert_eq!(report.watchers, [src]);
    }
}
#[test]
fn r07_old_watcher_and_snapshot_are_fenced() {
    let (mut st, _, _, other) = outputs();
    let src = Midi(Input);
    st.signal(src, 1, Event::Stopped);
    st.watch_finished(src, Err(Stage::Enumerate.fault(Reason::Disconnected)));
    assert!(st.retry_watch(src));
    let epoch = st.restart(src);
    st.signal(src, epoch, Event::Complete);
    publish(&mut st, src, Snapshot::Ports(vec![row(&usb(1, Input))]));
    let rev = st.inventory.get(src).revision;
    st.signal(src, 1, Event::Stopped);
    st.publish(src, 1, rev, Ok(Snapshot::Ports(vec![])));
    assert_eq!(st.inventory.check(&usb(1, Input).key), Some(Available));
    assert!(st.current(other));
}
fn monitored() -> (State, Aep, Stamp, u64) {
    let (r, p, d) = ble();
    let mut st = fixture(vec![r]);
    publish(&mut st, Midi(Input), Snapshot::Ports(vec![p]));
    let token = st.reconcile_monitors(std::slice::from_ref(&d))[0].1;
    publish(
        &mut st,
        Bluetooth,
        Snapshot::BluetoothDevices(vec![d.clone()]),
    );
    let live = open(&mut st, 1);
    (st, d, live, token)
}
#[test]
fn r08_disconnect_during_refresh_cannot_be_erased() {
    let (mut st, d, old, token) = monitored();
    st.signal(Bluetooth, 1, Event::Change);
    let revision = st.inventory.get(Bluetooth).revision;
    assert_eq!(st.reconcile_monitors(std::slice::from_ref(&d))[0].1, token);
    st.signal(Bluetooth, 1, Event::Status(token, d.id.clone()));
    st.signal(Bluetooth, 1, Event::Change);
    st.publish(
        Bluetooth,
        1,
        revision,
        Ok(Snapshot::BluetoothDevices(vec![d.clone()])),
    );
    assert!(st.inventory.get(Bluetooth).dirty);
    let next = st.reconcile_monitors(std::slice::from_ref(&d))[0].1;
    assert_ne!(next, token);
    publish(
        &mut st,
        Bluetooth,
        Snapshot::BluetoothDevices(vec![d.clone()]),
    );
    assert!(!st.current(old));
    assert!(st.reserve(id(1), MS).is_none());
    st.retired(old.serial, Exit::Released, MS);
    let new = open(&mut st, 1);
    st.signal(Bluetooth, 1, Event::Status(token, d.id));
    assert!(st.current(new));
    assert_ne!(new.connection, old.connection);
}
#[test]
fn r09_refresh_reuses_one_monitor() {
    let (mut st, mut d, live, token) = monitored();
    let mut handles = HashMap::new();
    let (mut opened, mut closed) = (0, 0);
    let mut sync = |plan: &[(String, u64)]| {
        sync_monitors(
            &mut handles,
            plan,
            |_| {
                closed += 1;
                Ok(())
            },
            |_, _| {
                opened += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(handles.len(), plan.len());
    };
    for _ in 0..256 {
        st.signal(Bluetooth, 1, Event::Change);
        let plan = st.reconcile_monitors(std::slice::from_ref(&d));
        assert_eq!(plan, [(d.id.clone(), token)]);
        sync(&plan);
        publish(
            &mut st,
            Bluetooth,
            Snapshot::BluetoothDevices(vec![d.clone()]),
        );
        assert!(st.current(live));
        assert!(st.reserve(id(1), MS).is_none());
        assert_eq!(st.leases.len(), 1)
    }
    d.connected = false;
    let plan = st.reconcile_monitors(&[d]);
    assert!(plan.is_empty());
    sync(&plan);
    assert_eq!((opened, closed), (1, 1));
    assert!(!st.current(live));
}
#[test]
fn r10_forward_unknown_excludes_cancelled_and_filtered() {
    let (mut st, input, out, _) = outputs();
    st.route(input, msg(1), vec![], Some(out));
    assert!(st.begin(out, msg(1), ZERO));
    st.route(input, msg(2), vec![id(4)], None);
    for i in 0..7 {
        st.route(input, msg(i), vec![], Some(out))
    }
    st.tick(SECOND);
    st.tick(LIMIT);
    st.returned(out, Ok(()), LIMIT);
    assert_eq!((st.drops.forward, st.drops.forward_unknown), (7, 1));
    assert!(st.leases[&2].fifo.is_empty());
}
#[test]
fn r11_mixed_waiters_settle_once() {
    let (mut st, input, out, _) = outputs();
    let running = st.action(out, 1, msg(1), ZERO).unwrap();
    let p = st.prepare_head(2, ZERO).unwrap();
    assert!(st.prepared(p, true, MS * 500));
    let mut tickets = vec![];
    for i in 0..5 {
        st.route(input, msg(i), vec![], Some(out));
        tickets.push(st.action(out, 10 + i as u64, msg(i), MS * 800).unwrap());
    }
    st.stop_origin(Some(11), MS * 900);
    st.tick(MS * 1499);
    assert_eq!(st.drops.forward, 0);
    st.tick(MS * 1500);
    st.returned(out, Ok(()), LIMIT);
    assert_eq!(running.result.get(), Some(&Outcome::Unknown));
    assert_eq!((st.drops.forward, st.drops.forward_unknown), (5, 0));
    for (i, t) in tickets.iter().enumerate() {
        assert_eq!(
            t.result.get().copied(),
            Some(if i == 1 {
                Outcome::Stopped
            } else {
                Outcome::Unsent
            })
        );
    }
}
