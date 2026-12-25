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
    let serial = s.reserve_checked(id(1), ZERO).unwrap();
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
    assert!(s.reserve(id(1), ZERO).is_none()); // C1 live fence
    let first = s.reserve_checked(id(1), ZERO).unwrap();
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
    assert!(s.reserve_checked(id(1), ZERO).is_none());
    let second = s.reserve_checked(id(2), ZERO).unwrap();
    assert!(s.ready(second, ZERO));
    s.retired(second, Exit::Released, ZERO);
    s.leases.get_mut(&first).unwrap().isolate(Stage::Close);
    assert!(!s.current(stamp));
    assert!(s.reserve_checked(id(2), ZERO).is_none());
    s.inventory.lanes[Midi(Input).index()].request();
    assert!(s.inventory.check(&regs[1].key).is_none());
    assert!(!s.apply(vec![regs[0].clone(), reg(2, rows[1].key.clone())]));
}
