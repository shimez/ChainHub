use super::*;
fn observed(n: u128, group: u8, dir: Direction) -> Row {
    let mut r = row(&usb(n, dir));
    let Proof::Usb { parent, ump, .. } = &mut r.key.proof else {
        unreachable!()
    };
    *ump = Some("shared".into());
    r.usb = Observation {
        parent: Some(parent.clone()),
        ump: ump.clone(),
        transport: Some(id(88)),
        group: Some(group),
    };
    r
}
fn inputs() -> Vec<Row> {
    vec![observed(1, 0, Input), observed(2, 15, Input)]
}
fn selected(rows: &[Row], i: usize) -> Key {
    rows[i].usb_candidate(rows).unwrap()
}
fn reg(n: u128, key: Key) -> Registration {
    Registration {
        id: id(n),
        key,
        selection: None,
    }
}
#[test]
fn group_outputs_and_unproven_ownership() {
    let rows = vec![observed(1, 0, Output), observed(2, 1, Output)];
    let a = selected(&rows, 0);
    let b = selected(&rows, 1);
    assert!(!a.overlaps(&b));
    assert_eq!(assess(&a, &rows, &[]), Available);
    let mut s = fixture(vec![reg(1, a.clone())]);
    publish(&mut s, Midi(Output), Snapshot::Ports(rows));
    let serial = s.reserve(id(1), ZERO).unwrap();
    let mut manual = b.clone();
    manual.proof = Proof::Manual;
    assert!(s.lease_conflicts(&s.leases[&serial], &manual));
    assert!(!s.lease_conflicts(&s.leases[&serial], &b));
    s.leases.get_mut(&serial).unwrap().reg.key = manual;
    assert!(s.lease_conflicts(&s.leases[&serial], &a));
}
#[test]
fn group_direction_order_alias_and_old_keys() {
    let mut rows = inputs();
    rows.push(observed(1, 0, Output));
    let a = selected(&rows, 0);
    let b = selected(&rows, 1);
    assert!(!a.overlaps(&b));
    assert!(a.overlaps(&rows[1].key) && rows[1].key.overlaps(&a));
    assert!(!a.registered_as(&rows[0].key));
    assert_eq!(assess(&rows[0].key, &rows, &[]), Ambiguous);
    assert!(selected(&rows, 2) == rows[2].key);
    assert_eq!(assess(&a, &rows, &[]), Available);
    rows.swap(0, 1);
    assert!(selected(&rows, 1) == a);
    assert_eq!(assess(&a, &rows[..1], &[]), Missing);
    assert_eq!(assess(&a, &rows[1..], &[]), Available);
    assert!(selected(&rows[1..], 0) == rows[1].key);
    for mut bad in [
        observed(3, 15, Input),
        observed(1, 7, Input),
        observed(3, 7, Input),
    ] {
        if bad.usb.group == Some(7) {
            bad.key.id = "ENDPOINT1".into();
        }
        let mut more = rows.clone();
        more.push(bad);
        assert_ne!(assess(&a, &more, &[]), Available);
        assert!(more[0].usb_candidate(&more).is_none());
    }
    rows[1].usb.group = Some(4);
    assert_eq!(assess(&a, &rows, &[]), Review);
}
#[test]
fn group_partial_evidence_blocks_only_related_ports() {
    let rows = inputs();
    let a = selected(&rows, 0);
    let mut partial = observed(3, 9, Input);
    partial.key.proof = Proof::Manual;
    for case in 0..8 {
        let mut v = rows.clone();
        let mut p = partial.clone();
        match case {
            0 => p.usb.ump = None,
            1 => {
                p.usb.parent = None;
                p.usb.ump = None
            }
            2 => {
                p.container = None;
                p.usb.ump = None
            }
            3 => {
                p.container = None;
                p.usb.parent = None
            }
            4 => p.usb.transport = None,
            5 => p.usb.group = None,
            6 => {
                p.usb.parent = Some("USB\\other".into());
                p.container = Some(id(80))
            }
            _ => p.usb.ump = Some("contradiction".into()),
        }
        v.push(p);
        let singleton = [v[0].clone(), v[2].clone()];
        if case < 3 {
            assert_ne!(assess(&singleton[0].key, &singleton, &[]), Available);
        }
        assert_ne!(assess(&a, &v, &[]), Available);
        assert!(v[0].usb_candidate(&v).is_none());
    }
    partial.usb.parent = None;
    partial.usb.ump = None;
    partial.container = Some(id(222));
    let mut v = rows.clone();
    v.push(partial);
    assert_eq!(assess(&a, &v, &[]), Available);
    let mut other = observed(3, 0, Input);
    let Proof::Usb {
        parent,
        container,
        ump,
        ..
    } = &mut other.key.proof
    else {
        unreachable!()
    };
    *parent = "USB\\second".into();
    *container = id(222);
    *ump = Some("ump2".into());
    other.usb.parent = Some(parent.clone());
    other.usb.ump = ump.clone();
    other.container = Some(*container);
    v = rows.clone();
    v.push(other);
    assert_eq!(assess(&a, &v, &[]), Available);
    for i in 0..4 {
        let mut bad = rows.clone();
        let p = &mut bad[1];
        match i {
            0 => p.usb.group = None,
            1 => p.usb.transport = Some(id(22)),
            2 => p.usb.parent = None,
            _ => p.container = None,
        }
        assert_ne!(assess(&a, &bad, &[]), Available)
    }
}
#[test]
fn group_admission_quarantine_and_stale_stamps() {
    let rows = inputs();
    let regs = vec![reg(1, selected(&rows, 0)), reg(2, selected(&rows, 1))];
    let mut s = fixture(regs.clone());
    publish(&mut s, Midi(Input), Snapshot::Ports(rows.clone()));
    let first = s.reserve(id(1), ZERO).unwrap();
    assert!(s.ready(first, ZERO));
    let stamp = s.leases[&first].stamp;
    assert!(s.current(stamp));
    for bad in [
        Stamp {
            serial: first + 1,
            ..stamp
        },
        Stamp {
            config: stamp.config + 1,
            ..stamp
        },
        Stamp {
            connection: stamp.connection + 1,
            ..stamp
        },
    ] {
        assert!(!s.current(bad));
    }
    assert!(s.reserve(id(1), ZERO).is_none());
    let second = s.reserve(id(2), ZERO).unwrap();
    assert!(s.ready(second, ZERO));
    s.retired(second, Exit::Released, ZERO);
    s.leases.get_mut(&first).unwrap().isolate(Stage::Close);
    assert!(!s.current(stamp));
    assert!(s.reserve(id(2), ZERO).is_none());
    s.inventory.lanes[Midi(Input).index()].request();
    assert!(s.inventory.check(&regs[1].key).is_none());
    assert!(!s.apply(vec![regs[0].clone(), reg(2, rows[1].key.clone())]));
}

#[test]
fn mp_c2_partial_return_property_change_and_generation() {
    let rows = inputs();
    let regs = vec![reg(1, selected(&rows, 0)), reg(2, selected(&rows, 1))];
    let mut s = fixture(regs.clone());
    let src = Midi(Input);
    let epoch = s.inventory.get(src).epoch;
    let snapshot = |s: &mut State, v: Vec<Row>| publish(s, src, Snapshot::Ports(v));
    snapshot(&mut s, rows.clone());
    let a = open(&mut s, 1);
    let b = open(&mut s, 2);
    let previous = s.inventory.get(src).revision;
    s.signal(src, epoch, Event::Removed("endpoint2".into()));
    assert!(!s.current(a) && !s.current(b));
    s.publish(src, epoch, previous, Ok(Snapshot::Ports(rows.clone())));
    assert!(s.inventory.check(&regs[1].key).is_none());
    snapshot(&mut s, rows[..1].to_vec());
    assert!(s.current(a) && !s.current(b));
    assert_eq!(s.inventory.check(&regs[1].key), Some(Missing));
    snapshot(&mut s, rows.clone());
    assert!(s.reserve(id(2), ZERO).is_none());
    s.retired(b.serial, Exit::Released, ZERO);
    let next = open(&mut s, 2);
    assert!(next.connection > b.connection && !s.current(b));
    let discovery = s.inventory.get(src).discovery;
    let mut changed = rows.clone();
    changed[1].usb.group = Some(12);
    snapshot(&mut s, changed);
    assert!(s.inventory.get(src).discovery > discovery);
    assert!(!s.current(next) && s.current(a));
    assert_eq!(s.inventory.check(&regs[1].key), Some(Review));
    s.retired(next.serial, Exit::Released, ZERO);
    snapshot(&mut s, rows.clone());
    let opening = s.reserve(id(2), ZERO).unwrap();
    assert!(s.apply(regs.clone()));
    snapshot(&mut s, rows.clone());
    assert!(!s.ready(opening, ZERO) && !s.current(a));
    s.retired(opening, Exit::Released, ZERO);
    let b = open(&mut s, 2);
    s.signal(src, epoch, Event::Identity("SHARED".into()));
    snapshot(&mut s, rows.clone());
    assert!(!s.current(b) && s.leases[&a.serial].invalid);
    s.retired(b.serial, Exit::Released, ZERO);
    s.retired(a.serial, Exit::Released, ZERO);
    let a = open(&mut s, 1);
    let lane = s.inventory.get(src);
    s.publish(
        src,
        epoch,
        lane.revision,
        Err(Stage::Enumerate.fault(Reason::Data)),
    );
    assert!(!s.current(a) && s.inventory.check(&regs[0].key).is_none());
}

#[test]
fn mp_c2_independent_trigger_forward_fifo_and_stale_completion() {
    use serde_json::json;
    let ins = inputs();
    let outs = vec![observed(3, 0, Output), observed(4, 15, Output)];
    for mode in ["off", "filtered", "full"] {
        let mut doc = json!(chainhub::config::RawConfig::default());
        let route = if mode == "off" {
            json!({"mode":"off"})
        } else {
            json!({"mode":mode,"output_id":id(3)})
        };
        doc["midi"] = json!({"enabled":true,"default_output_id":id(3),
            "inputs":[{"id":id(1),"name":"a","binding":{"kind":"manual"},"route":route},
                {"id":id(2),"name":"b","binding":{"kind":"manual"},"route":{"mode":"filtered","output_id":id(3)}}],
            "outputs":[{"id":id(3),"name":"o","binding":{"kind":"manual"}},{"id":id(4),"name":"p","binding":{"kind":"manual"}}]});
        doc["chains"] = json!([{"id":id(5),"name":"cc","retrigger":"ignore","actions":[]}]);
        doc["triggers"] = json!([{"id":id(6),"name":"cc","enabled":true,"chain_id":id(5),
            "match":{"mode":"midi","input_id":id(1),"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}}}]);
        let valid = chainhub::config::ValidatedConfig::from_json(&doc.to_string()).unwrap();
        let mut s = fixture(vec![
            reg(1, selected(&ins, 0)),
            reg(2, selected(&ins, 1)),
            reg(3, selected(&outs, 0)),
            reg(4, selected(&outs, 1)),
        ]);
        publish(&mut s, Midi(Input), Snapshot::Ports(ins.clone()));
        publish(&mut s, Midi(Output), Snapshot::Ports(outs.clone()));
        s.settings = valid.config().midi.clone();
        s.router = crate::midi::Router::prepare(&valid).unwrap();
        let [a, b, o, p] = [1, 2, 3, 4].map(|n| open(&mut s, n));
        s.receive(b, id(1), msg(8));
        s.receive(a, id(1), msg(7));
        s.receive(b, id(2), msg(7));
        s.action(o, 1, msg(9), ZERO).unwrap();
        s.action(p, 2, msg(11), ZERO).unwrap();
        let r = s.router.as_mut().unwrap();
        assert!(matches!(
            r.step(|n| n == a.serial as usize),
            crate::midi::Step::Request(_, [1, 7, _], 2)
        ));
        assert!(matches!(r.step(|_| true), crate::midi::Step::Idle));
        assert_eq!(s.stats[&id(1)].suppressed, usize::from(mode == "filtered"));
        assert_eq!(s.stats[&id(2)].suppressed, 0);
        assert_eq!(
            s.leases[&o.serial].fifo.len(),
            2 + usize::from(mode == "full")
        );
        s.invalidate(b.serial);
        assert_eq!(
            s.leases[&o.serial].fifo.len(),
            1 + usize::from(mode == "full")
        );
        assert!(s.begin(p, msg(11), ZERO));
        s.invalidate(p.serial);
        s.returned(p, Ok(()), MS);
        assert_eq!(s.stats[&id(4)].ok, 0);
        s.stop_origin(Some(1), MS);
        assert_eq!(s.leases[&o.serial].fifo.len(), usize::from(mode == "full"));
    }
}
