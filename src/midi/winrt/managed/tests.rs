use super::*;
use Match::*;
use Source::*;
use std::cell::Cell;
mod groups;
mod pair;
mod revision;
const ZERO: Duration = Duration::ZERO;
const MS: Duration = Duration::from_millis(1);
fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}
fn usb(n: u128, d: Direction) -> Registration {
    Registration {
        id: id(n),
        selection: None,
        key: Key {
            direction: d,
            id: format!("endpoint{n}"),
            proof: Proof::Usb {
                instance: format!("midi{n}"),
                parent: "usb\\shared".into(),
                container: id(77),
                ump: Some(format!("ump{n}")),
            },
        },
    }
}
fn row(r: &Registration) -> Row {
    Row {
        usb: Observation::default(),
        key: r.key.clone(),
        container: Some(id(77)),
    }
}
fn ble() -> (Registration, Row, Aep) {
    let mut reg = usb(1, Input);
    reg.key.proof = Proof::Ble {
        aep: "paired".into(),
        container: id(77),
        address: 123,
    };
    let mut port = row(&reg);
    port.key.proof = Proof::Manual;
    (
        reg,
        port,
        Aep {
            id: "paired".into(),
            container: id(77),
            address: 123,
            kind: AddressType::Public,
            paired: true,
            connected: true,
        },
    )
}
fn publish(st: &mut State, src: Source, value: Snapshot) {
    let lane = st.inventory.get(src);
    st.publish(src, lane.epoch, lane.revision, Ok(value))
}
fn fixture(regs: Vec<Registration>) -> State {
    let mut st = State::default();
    assert!(st.apply(regs));
    for src in SOURCES {
        let epoch = st.restart(src);
        st.signal(src, epoch, Event::Complete);
        let snapshot = match src {
            Midi(d) => Snapshot::Ports(
                st.regs
                    .iter()
                    .filter(|r| r.key.direction == d)
                    .map(row)
                    .collect(),
            ),
            Bluetooth => Snapshot::BluetoothDevices(vec![]),
        };
        publish(&mut st, src, snapshot)
    }
    st
}
fn open(st: &mut State, n: u128) -> Stamp {
    let s = st.reserve(id(n), ZERO).unwrap();
    assert!(st.ready(s, ZERO));
    st.leases[&s].stamp
}
fn msg(b: u8) -> Short {
    short(&[0xc0, b]).unwrap()
}

#[test]
fn usb_direction_function_alias_and_missing_proof() {
    let a = usb(1, Input);
    let b = usb(2, Input);
    let check = |rows: &[Row]| assess(&a.key, rows, &[]);
    assert_eq!(check(&[row(&b), row(&a)]), Available);
    assert_eq!(check(&[row(&a), row(&b)]), Available);
    assert_eq!(check(&[row(&b), row(&usb(1, Output))]), Missing);
    for i in 0..5 {
        let mut wrong = row(&a);
        let Proof::Usb {
            instance,
            parent,
            container,
            ump,
        } = &mut wrong.key.proof
        else {
            unreachable!()
        };
        match i {
            0 => instance.clear(),
            1 => parent.clear(),
            2 => *container = Uuid::nil(),
            3 => *ump = None,
            _ => wrong.key.proof = Proof::Manual,
        }
        assert_eq!(check(&[wrong]), Review);
    }
    let mut alias = a.clone();
    alias.key.id = "different".into();
    alias.id = id(3);
    assert_eq!(check(&[row(&alias), row(&a)]), Ambiguous);
    assert!(!State::default().apply(vec![a, alias]));
    let mut other = b;
    other.key.proof = Proof::Other {
        instance: "pci\\stable".into(),
        function: "fn1".into(),
    };
    assert_eq!(assess(&other.key, &[row(&other)], &[]), Available);
    let mut changed = row(&other);
    changed.key.proof = Proof::Manual;
    assert_eq!(assess(&other.key, &[changed], &[]), Review);
}

#[test]
fn public_ble_exact_join_only_no_probe_of_sleeping_or_unrelated_device() {
    let (r, p, d) = ble();
    let check = |p: Row, d: Aep| assess(&r.key, &[p], &[d]);
    assert_eq!(check(p.clone(), d.clone()), Available);
    for i in 0..10 {
        let (mut q, mut a) = (p.clone(), d.clone());
        match i {
            0 => a.id.push('x'),
            1 => a.container = id(101),
            2 => a.address += 1,
            3 => a.kind = AddressType::Unknown,
            4 => a.paired = false,
            5 => a.connected = false,
            6 => a.kind = AddressType::Random,
            7 => q.key.id.push('x'),
            8 => q.container = None,
            _ => q.key.direction = Output,
        }
        let result = check(q, a);
        assert_ne!(result, Available, "case {i}");
        if i == 5 {
            assert_eq!(result, Offline)
        }
    }
    let mut unrelated = d.clone();
    unrelated.container = id(88);
    unrelated.id = "other".into();
    unrelated.address += 1;
    assert_eq!(
        assess(&r.key, std::slice::from_ref(&p), &[d.clone(), unrelated]),
        Available
    );
    assert_eq!(
        assess(&r.key, std::slice::from_ref(&p), &[d.clone(), d.clone()]),
        Ambiguous
    );
    assert_eq!(assess(&r.key, &[p.clone(), p], &[d]), Ambiguous);
}

#[test]
fn cm_direct_only_on_missing_and_strict_association() {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    let path = "x#y#MIDIU_LOOP_B_1";
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let guid = Uuid::from_u128(0x942bf02d_93c0_4ea8_b03e_d51156ca75e1)
        .to_bytes_le()
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect::<Vec<_>>();
    let resolve = |link: std::result::Result<Vec<u16>, u32>, pair: Vec<u16>| {
        metadata(path, |p, pid, _| {
            assert_eq!(p, path);
            match pid {
                52 => link.clone(),
                1 => Ok(guid.clone()),
                905 => Ok(pair.clone()),
                _ => unreachable!(),
            }
        })
    };
    assert!(
        matches!(resolve(Err(CR_NO_SUCH_VALUE),wide(&id(10).to_string())),Ok((None,Some(Proof::Loop{pair,a:false}))) if pair==id(10))
    );
    for link in [
        Err(CR_INVALID_DATA),
        Ok(vec![0]),
        Ok(vec![65]),
        Ok(vec![0xd800, 0]),
        Ok(vec![1, 0, 1, 0]),
    ] {
        assert!(resolve(link, wide(&id(10).to_string())).is_err());
    }
    assert!(resolve(Err(CR_NO_SUCH_VALUE), wide("invalid")).is_err());
    let via = |ump: &str, transport: Vec<u16>, association: Option<Vec<u16>>| {
        metadata("endpoint", |p, pid, _| match pid {
            52 => {
                assert_eq!(p, "endpoint");
                Ok(wide(ump))
            }
            1 => {
                assert_eq!(p, ump);
                Ok(transport.clone())
            }
            905 => association.clone().ok_or(CR_NO_SUCH_VALUE),
            _ => unreachable!(),
        })
    };
    let association = Some(wide(&id(10).to_string()));
    assert!(
        matches!(via(path,guid.clone(),association.clone()),Ok((Some(link),Some(Proof::Loop{pair,a:false}))) if pair==id(10)&&link==path)
    );
    assert!(via("x#y#unknown", guid.clone(), association.clone()).is_err());
    assert!(via(path, guid.clone(), None).is_err());
    assert!(via(path, vec![0; 7], association.clone()).is_err());
    assert!(matches!(
        via(path, vec![0; 8], association),
        Ok((Some(_), None))
    ));
}

#[test]
fn product_route_matrix_fifo_and_retained_generation() {
    for classified in [false, true] {
        route_with_layout(classified);
    }
}
fn route_with_layout(classified: bool) {
    use chainhub::config::{RawConfig, ValidatedConfig};
    use serde_json::json;
    for mode in ["off", "filtered", "full"] {
        let mut doc = json!(RawConfig::default());
        let route = if mode == "off" {
            json!({"mode":mode})
        } else {
            json!({"mode":mode,"output_id":id(2)})
        };
        doc["midi"] = json!({"enabled":true,"default_output_id":null,
            "inputs":[{"id":id(1),"name":"same","binding":{"kind":"manual"},"route":route}],
            "outputs":[{"id":id(2),"name":"same","binding":{"kind":"manual"}}]});
        doc["chains"] = json!([{"id":id(3),"name":"root","retrigger":"ignore","actions":[]}]);
        doc["triggers"] = json!([]);
        for (n, note) in [(4, 60), (5, 60), (6, 61)] {
            let channel = if n == 5 {
                json!({"op":"exact","value":16})
            } else {
                json!({"op":"any"})
            };
            doc["triggers"].as_array_mut().unwrap().push(json!({"id":id(n),"name":"test","enabled":n!=6,"chain_id":id(3),
                "match":{"mode":"midi","input_id":id(1),"message":"note_off","channel":channel,"note":{"op":"exact","value":note},"release_velocity":{"op":"any"}}}));
        }
        if classified {
            doc["list_layout"] = json!({"chains":{"folders":[{"id":id(40),"name":"A","items":[id(3)]}],"unfiled":[]},"triggers":{"folders":[{"id":id(41),"name":"A","items":[id(6),id(5)]}],"unfiled":[id(4)]}});
        }
        let valid = ValidatedConfig::from_json(&doc.to_string()).unwrap();
        let mut st = fixture(vec![usb(1, Input), usb(2, Output)]);
        st.settings = valid.config().midi.clone();
        st.router = crate::midi::Router::prepare(&valid).unwrap();
        let input = open(&mut st, 1);
        let out = open(&mut st, 2);
        let hit = short(&[0x9f, 60, 0]).unwrap();
        st.receive(input, id(1), hit);
        let ticket = st.action(out, 7, msg(4), ZERO).unwrap();
        for n in [61, 62] {
            st.receive(input, id(1), short(&[0x8f, n, 1]).unwrap());
        }
        let r = st.router.as_mut().unwrap();
        let mut starts = 0;
        loop {
            match r.step(|_| true) {
                crate::midi::Step::Idle => break,
                crate::midi::Step::Continue => (),
                crate::midi::Step::Request(_, args, len) => {
                    assert_eq!((args, len), ([16, 60, 0], 3));
                    starts += 1
                }
            }
        }
        assert_eq!(starts, 1);
        let words = st.leases[&out.serial]
            .fifo
            .iter()
            .map(|j| j.msg.packed())
            .collect::<Vec<_>>();
        let expected = match mode {
            "off" => vec![0x4c0],
            "filtered" => vec![0x4c0, 0x13d8f, 0x13e8f],
            _ => vec![0x3c9f, 0x4c0, 0x13d8f, 0x13e8f],
        };
        assert_eq!(words, expected);
        // A delayed slot still participates in match/filter, even when it
        // arrives after both transitions. Exercise the same output FIFO.
        let mut during = fixture(vec![usb(1, Input), usb(2, Output)]);
        during.settings = valid.config().midi.clone();
        during.router = crate::midi::Router::prepare(&valid).unwrap();
        let admission = during.router.as_ref().unwrap().admission.clone();
        let source = open(&mut during, 1);
        let target = open(&mut during, 2);
        admission.transition();
        during.receive_at(source, id(1), hit, 1);
        during.action(target, 7, msg(4), ZERO).unwrap();
        admission.transition();
        for (note, epoch) in [(61, 0), (62, 1)] {
            during.receive_at(source, id(1), short(&[0x8f, note, 1]).unwrap(), epoch);
        }
        assert_eq!(
            during.leases[&target.serial]
                .fifo
                .iter()
                .map(|j| j.msg.packed())
                .collect::<Vec<_>>(),
            expected
        );
        let route = during.router.as_mut().unwrap();
        assert!(matches!(route.step(|_| true), crate::midi::Step::Idle));
        for epoch in [0, 1, 2, 2] {
            route.begin_at(id(1), source.serial as usize, hit, epoch);
            assert!(route.advance().unwrap().3);
            route.dispatch(&during.wake);
        }
        admission.transition();
        admission.transition();
        for _ in 0..2 {
            assert!(matches!(
                route.step(|_| panic!()),
                crate::midi::Step::Continue
            ))
        }
        assert!(matches!(route.step(|_| true), crate::midi::Step::Idle));
        // Do not consume starts: even failed admission cannot change filtering.
        for _ in 0..=CAP {
            st.receive(input, id(1), hit);
        }
        assert_eq!(st.drops.starts, 1);
        if mode == "full" {
            assert_eq!(st.leases[&out.serial].fifo.len(), CAP);
            assert_eq!(st.drops.forward, expected.len() + 1);
        } else {
            assert_eq!(st.leases[&out.serial].fifo.len(), expected.len());
            assert_eq!(st.drops.forward, 0);
        }
        assert_eq!(
            st.stats[&id(1)].suppressed,
            if mode == "filtered" { CAP + 2 } else { 0 }
        );
        assert!(st.apply(st.regs.clone()));
        st.router = crate::midi::Router::prepare(&valid).unwrap();
        st.receive(input, id(1), hit);
        assert_eq!(ticket.result.get(), Some(&Outcome::Unsent));
        assert_eq!(st.leases[&out.serial].stamp.connection, out.connection);
        assert!(st.leases[&out.serial].fifo.is_empty());
        assert!(matches!(
            st.router.as_mut().unwrap().step(|_| true),
            crate::midi::Step::Idle
        ));
    }
}

#[test]
fn product_late_multi_route_cycle_and_release() {
    use chainhub::config::midi::{Binding, Device, Route};
    let mut s = fixture(vec![
        usb(1, Input),
        usb(2, Output),
        usb(3, Input),
        usb(4, Output),
    ]);
    let device = |n, route| Device {
        id: id(n),
        name: "same".into(),
        binding: Binding::Manual {},
        route,
    };
    s.settings.inputs = vec![
        device(1, Some(Route::Full { output_id: id(2) })),
        device(3, Some(Route::Filtered { output_id: id(4) })),
    ];
    s.settings.outputs = vec![device(2, None), device(4, None)];
    s.settings.enabled = true;
    let input = open(&mut s, 1);
    let out = open(&mut s, 2);
    s.receive(input, id(1), msg(1));
    assert_eq!(s.leases[&out.serial].fifo.len(), 1);
    for (i, pair, a) in [(0, 10, true), (1, 11, true), (2, 11, false), (3, 12, false)] {
        let d = s.regs[i].key.direction;
        s.inventory.lanes[Midi(d).index()].rows[i / 2].key.proof =
            Proof::Loop { pair: id(pair), a };
    }
    s.refresh_cycles();
    assert!(s.cycles.is_empty());
    s.inventory.lanes[1].rows[1].key.proof = Proof::Loop {
        pair: id(10),
        a: false,
    };
    s.refresh_cycles();
    assert_eq!(s.cycles.len(), 2);
    s.receive(input, id(1), msg(2));
    assert!(s.leases[&out.serial].fifo.is_empty());
    s.inventory.lanes[1].rows[1].key.proof = Proof::Loop {
        pair: id(12),
        a: false,
    };
    s.refresh_cycles();
    s.receive(input, id(1), msg(3));
    assert_eq!(s.leases[&out.serial].fifo[0].msg.packed(), msg(3).packed());
}

#[test]
fn watcher_epochs_remove_add_recovery_and_ble_disconnect() {
    let (r, p, mut d) = ble();
    let mut st = State::default();
    assert!(st.apply(vec![r.clone()]));
    let src = Midi(Input);
    let epoch = st.restart(src);
    let bt = st.restart(Bluetooth);
    publish(&mut st, src, Snapshot::Ports(vec![p.clone()]));
    assert!(st.inventory.lane(Input).rows.is_empty());
    st.signal(src, epoch, Event::Complete);
    st.signal(Bluetooth, bt, Event::Complete);
    publish(&mut st, src, Snapshot::Ports(vec![p.clone()]));
    publish(
        &mut st,
        Bluetooth,
        Snapshot::BluetoothDevices(vec![d.clone()]),
    );
    let first = open(&mut st, 1);
    st.signal(src, epoch, Event::Removed(r.key.id.clone()));
    let stale = st.inventory.lane(Input).revision;
    for _ in 0..512 {
        st.signal(src, epoch, Event::Change)
    }
    st.publish(src, epoch, stale, Ok(Snapshot::Ports(vec![])));
    assert!(st.inventory.lane(Input).dirty);
    publish(&mut st, src, Snapshot::Ports(vec![p]));
    assert!(!st.current(first));
    assert!(st.reserve(r.id, ZERO).is_none());
    st.retired(first.serial, Exit::Released, ZERO);
    let second = open(&mut st, 1);
    assert_ne!(first.serial, second.serial);
    assert_ne!(first.connection, second.connection);
    st.retired(first.serial, Exit::Released, ZERO);
    assert!(st.current(second));
    st.signal(Bluetooth, bt, Event::Removed(d.id.clone()));
    st.signal(Bluetooth, bt, Event::Change);
    d.connected = false;
    publish(
        &mut st,
        Bluetooth,
        Snapshot::BluetoothDevices(vec![d.clone()]),
    );
    st.retired(second.serial, Exit::Released, ZERO);
    assert!(st.reserve(r.id, ZERO).is_none());
    d.connected = true;
    st.signal(Bluetooth, bt, Event::Change);
    publish(&mut st, Bluetooth, Snapshot::BluetoothDevices(vec![d]));
    let third = open(&mut st, 1);
    st.signal(Bluetooth, bt, Event::Status(999, "paired".into()));
    assert!(st.current(third));
    st.signal(src, epoch, Event::Stopped);
    assert!(!st.current(third));
    st.restart(src);
    st.signal(src, epoch, Event::Complete);
    assert!(!st.inventory.lane(Input).complete);
}

#[test]
fn opening_revalidates_generation_and_failures_do_not_imply_removal() {
    let r = usb(1, Input);
    let mut st = fixture(vec![r.clone()]);
    let s = st.reserve(r.id, ZERO).unwrap();
    st.signal(Midi(Input), 1, Event::Change);
    assert!(!st.valid_open(s));
    publish(
        &mut st,
        Midi(Input),
        Snapshot::Ports(vec![row(&usb(2, Input))]),
    );
    assert!(!st.ready(s, ZERO));
    st.retired(s, Exit::Released, ZERO);
    publish(&mut st, Midi(Input), Snapshot::Ports(vec![row(&r)]));
    let stamp = open(&mut st, 1);
    let lane = st.inventory.lane(Input);
    st.publish(
        Midi(Input),
        lane.epoch,
        lane.revision,
        Err(Stage::Enumerate.fault(Reason::Access)),
    );
    assert!(st.current(stamp));
    assert!(st.inventory.check(&r.key).is_none());
}

#[test]
fn retry_schedule_manual_one_shot_and_access_denial() {
    let mut st = fixture(vec![usb(1, Input)]);
    let mut now = ZERO;
    for delay in [1, 2, 4, 8, 16, 30, 30] {
        let s = st.reserve(id(1), now).unwrap();
        st.retired(s, Exit::Failed(Stage::Open.fault(Reason::Busy)), now);
        now += SECOND * delay;
        assert!(st.reserve(id(1), now - MS).is_none());
    }
    let s = st.reserve(id(1), now).unwrap();
    st.retired(s, Exit::Failed(Stage::Open.fault(Reason::Access)), now);
    assert!(st.reserve(id(1), now + SECOND * 60).is_none());
    let mut r = usb(2, Input);
    r.key.proof = Proof::Manual;
    let mut st = fixture(vec![r.clone()]);
    assert!(st.reserve(r.id, ZERO).is_none());
    r.selection = Some(st.inventory.lane(Input).selection);
    assert!(st.apply(vec![r.clone()]));
    publish(&mut st, Midi(Input), Snapshot::Ports(vec![row(&r)]));
    let serial = st.reserve(r.id, ZERO).unwrap();
    st.retired(serial, Exit::Released, ZERO);
    assert!(st.reserve(r.id, SECOND).is_none());
}

#[test]
fn both_ledgers_count_opening_quarantine_and_replacement() {
    let mut regs = (1..=32)
        .map(|n| usb(n, if n <= 16 { Input } else { Output }))
        .collect::<Vec<_>>();
    let mut st = fixture(regs.clone());
    for n in 1..=32 {
        assert!(st.reserve(id(n), ZERO).is_some())
    }
    for d in [Input, Output] {
        let mut too_many = regs.clone();
        too_many.push(usb(100, d));
        assert!(!st.apply(too_many));
    }
    st.tick(LIMIT);
    assert_eq!(st.leases.len(), 32);
    assert!(
        st.leases
            .values()
            .all(|l| l.quarantine == Some(Stage::Open))
    );
    assert!(st.apply(vec![]));
    regs[0] = usb(101, Input);
    regs[16] = usb(102, Output);
    assert!(st.apply(regs.clone()));
    for d in [Input, Output] {
        publish(
            &mut st,
            Midi(d),
            Snapshot::Ports(
                regs.iter()
                    .filter(|r| r.key.direction == d)
                    .map(row)
                    .collect(),
            ),
        );
    }
    for n in [101, 102, 2, 17] {
        assert!(st.reserve(id(n), LIMIT).is_none())
    }
    st.retired(1, Exit::Released, LIMIT);
    assert!(st.reserve(id(101), LIMIT).is_some());
    st.retired(1, Exit::Released, LIMIT);
    assert_eq!(st.leases.len(), 32);
}

#[test]
fn simultaneous_matches_unified_fifo_and_four_overflows() {
    let mut st = fixture(vec![usb(1, Input), usb(2, Output)]);
    let input = open(&mut st, 1);
    let out = open(&mut st, 2);
    let (mut sink, rx) = Sink::new();
    sink.gate = Some(st.leases[&1].gate.clone());
    st.leases.get_mut(&1).unwrap().lost = sink.lost.clone();
    for _ in 0..=CAP {
        sink.capture(|| Ok(msg(1)))
    }
    let ticket = st.action(out, 1, msg(99), ZERO).unwrap();
    assert!(st.begin(out, msg(99), ZERO));
    for n in 0..=CAP {
        st.route(input, msg((n % 128) as u8), vec![id(2), id(3)], Some(out))
    }
    assert!(st.action(out, 2, msg(12), ZERO).is_none());
    assert_eq!(st.starts.len(), CAP);
    assert!(st.starts.iter().all(|(_, ids)| ids == &[id(2), id(3)]));
    assert!(!st.begin(out, msg(0), ZERO));
    st.returned(out, Ok(()), MS);
    assert_eq!(ticket.result.get(), Some(&Outcome::Sent));
    for n in 0..CAP {
        assert!(st.begin(out, msg((n % 128) as u8), MS));
        st.returned(out, Ok(()), MS);
    }
    assert!(st.leases[&2].fifo.is_empty());
    drop(rx);
    st.retired(1, Exit::Released, MS);
    assert_eq!(
        (
            st.drops.input,
            st.drops.starts,
            st.drops.forward,
            st.drops.action
        ),
        (1, 1, 1, 1)
    );
}

#[test]
fn action_and_api_deadlines_result_delivery_stop_and_restart() {
    use Outcome::*;
    for (at, expected) in [(999, Sent), (1000, Unknown), (1001, Unknown)] {
        let mut st = fixture(vec![usb(1, Output)]);
        let out = open(&mut st, 1);
        let t = st.action(out, 1, msg(1), ZERO).unwrap();
        assert!(st.begin(out, msg(1), MS * 800));
        st.returned(out, Ok(()), MS * at);
        st.tick(SECOND * 3);
        assert_eq!(t.result.get(), Some(&expected));
        assert_eq!(t.continues(&st, Some(1)), expected == Sent);
        assert!(!t.continues(&st, Some(2)));
        assert!(!t.continues(&st, None));
        assert!(st.current(out));
    }
    let mut st = fixture(vec![usb(1, Output)]);
    let out = open(&mut st, 1);
    let t = st.action(out, 1, msg(1), ZERO).unwrap();
    assert!(!st.begin(out, msg(1), SECOND));
    assert_eq!(t.result.get(), Some(&Unsent));
    let old = st.action(out, 2, msg(2), SECOND).unwrap();
    let new = st.action(out, 3, msg(3), SECOND).unwrap();
    assert!(st.begin(out, msg(2), SECOND));
    st.stop_origin(Some(2), SECOND + MS);
    st.returned(out, Ok(()), SECOND + MS * 2);
    assert_eq!(old.result.get(), Some(&Stopped));
    assert!(st.begin(out, msg(3), SECOND + MS * 3));
    st.returned(out, Err(Stage::Send.fault(Reason::Other)), SECOND + MS * 4);
    assert_eq!(new.result.get(), Some(&Failed));
}

#[test]
fn api_stall_is_per_output_even_after_action_deadline() {
    for forward in [false, true] {
        let mut st = fixture(vec![usb(1, Output), usb(2, Output), usb(3, Input)]);
        let out = open(&mut st, 1);
        let live = open(&mut st, 2);
        let src = open(&mut st, 3);
        let ticket = if forward {
            st.route(src, msg(1), vec![], Some(out));
            None
        } else {
            st.action(out, 1, msg(1), ZERO)
        };
        assert!(st.begin(out, msg(1), MS * 800));
        st.tick(SECOND);
        if let Some(t) = ticket {
            assert_eq!(t.result.get(), Some(&Outcome::Unknown))
        }
        let queued = st.action(out, 2, msg(2), SECOND).unwrap();
        st.tick(MS * 1799);
        assert!(st.current(out));
        st.tick(MS * 1800);
        assert!(!st.current(out));
        assert_eq!(st.leases[&1].quarantine, Some(Stage::Send));
        assert_eq!(queued.result.get(), Some(&Outcome::Unsent));
        let ok = st.action(live, 3, msg(3), LIMIT).unwrap();
        assert!(st.begin(live, msg(3), LIMIT));
        st.returned(live, Ok(()), LIMIT);
        assert_eq!(ok.result.get(), Some(&Outcome::Sent));
        st.returned(out, Ok(()), LIMIT);
        assert!(!st.current(out));
    }
}

#[test]
fn monitor_forward_terminal_on_return_invalidation_and_late_api() {
    use crate::inputs::{Admission, history::Direction as Capture};
    for mode in 0..4 {
        let a = Admission::default();
        let h = a.history();
        h.monitor_for_test(Capture::Both, false);
        let mut st = fixture(vec![usb(1, Input), usb(2, Output)]);
        let input = open(&mut st, 1);
        let out = open(&mut st, 2);
        let source = h.arrival().unwrap();
        let trace = queue::ForwardTrace::new(&a, source, input.config, id(1), id(2), msg(5));
        st.route_traced(input, msg(5), vec![], Some(out), trace);
        if mode == 0 {
            st.invalidate(1)
        } else {
            assert!(st.begin(out, msg(5), ZERO));
            if mode == 1 {
                st.invalidate(2)
            }
            st.returned(
                out,
                if mode == 2 {
                    Err(Stage::Send.fault(Reason::Other))
                } else {
                    Ok(())
                },
                MS,
            );
            st.returned(out, Ok(()), MS * 2);
        }
        let p = h.read_test(false);
        let rows = p["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["input"], source.id);
        assert_eq!(
            rows[0]["result"],
            ["cancel_unsent", "unknown", "transport", "api_ok"][mode]
        )
    }
}
#[test]
fn retained_connection_rejects_old_settings_input_forward_and_result() {
    let regs = vec![usb(1, Input), usb(2, Output)];
    let mut st = fixture(regs.clone());
    let src = open(&mut st, 1);
    let out = open(&mut st, 2);
    let ticket = st.action(out, 3, msg(1), ZERO).unwrap();
    assert!(st.begin(out, msg(1), ZERO));
    st.route(src, msg(2), vec![id(3)], Some(out));
    assert!(st.apply(regs));
    st.returned(out, Ok(()), MS);
    assert_eq!(ticket.result.get(), Some(&Outcome::Unknown));
    st.route(src, msg(2), vec![id(3)], Some(out));
    assert!(st.starts.is_empty() && st.leases[&2].fifo.is_empty());
    let new = st.leases[&1].stamp;
    assert_eq!(src.connection, new.connection);
    assert_ne!(src.config, new.config);
    let current = st.leases[&2].stamp;
    let new_ticket = st.action(current, 42, msg(4), MS).unwrap();
    assert!(st.begin(current, msg(4), MS));
    st.returned(out, Ok(()), MS);
    assert!(new_ticket.result.get().is_none());
    st.returned(current, Ok(()), MS);
    assert!(new_ticket.continues(&st, Some(42)));
    st.route(new, msg(2), vec![id(3)], Some(st.leases[&2].stamp));
    st.invalidate(1);
    assert!(st.starts.is_empty() && st.leases[&2].fifo.is_empty());
}

struct Controlled<'a> {
    counts: &'a Cell<(usize, usize, usize)>,
    registration: Option<Fault>,
    outcome: Result<u32>,
}
impl owner::Operation for Controlled<'_> {
    type Value = u32;
    fn registration(&self) -> Option<Fault> {
        self.registration
    }
    fn cancel(&self) {
        let (c, w, t) = self.counts.get();
        self.counts.set((c + 1, w, t))
    }
    fn terminal(&self) -> bool {
        self.counts.get().1 >= 2
    }
    fn wait(&self) {
        let (c, w, t) = self.counts.get();
        self.counts.set((c, w + 1, t))
    }
    fn take(self) -> Result<u32> {
        let (c, w, t) = self.counts.get();
        self.counts.set((c, w, t + 1));
        self.outcome
    }
}
#[test]
fn d_l10_registration_failure_and_cancel_late_results_taken_once() {
    for registration in [None, Some(Stage::Open.fault(Reason::Access))] {
        for outcome in [
            Ok(42),
            Err(Stage::Open.fault(Reason::Other)),
            Err(Stage::Open.fault(Reason::Cancelled)),
        ] {
            let counts = Cell::default();
            let (actual, reject) = owner::recover(
                Controlled {
                    counts: &counts,
                    registration,
                    outcome,
                },
                || registration.is_none(),
            );
            assert_eq!(actual, outcome);
            assert_eq!(
                reject,
                registration.or(Some(Stage::Open.fault(Reason::Cancelled)))
            );
            assert_eq!(counts.get(), (1, 2, 1));
            if actual.is_ok() {
                let (tx, rx) = mpsc::channel();
                assert_eq!(
                    owner::release(Probe(tx, None), None, &Gate::default(), |_| {}),
                    Exit::Released
                );
                assert_eq!(rx.iter().collect::<Vec<_>>(), [Stage::Close]);
            }
        }
    }
    let ready = register(Stage::Open, |tx| {
        tx.try_send(()).unwrap();
        assert!(tx.try_send(()).is_err());
        Ok(())
    })
    .unwrap();
    assert_eq!(completed(Stage::Open, ready, || Ok(1)).unwrap(), 1);
}

struct Probe(mpsc::Sender<Stage>, Option<Stage>);
impl Probe {
    fn op(&self, s: Stage) -> Result<()> {
        self.0.send(s).unwrap();
        if self.1 == Some(s) {
            Err(s.fault(Reason::Other))
        } else {
            Ok(())
        }
    }
}
impl PortOps for Probe {
    fn identity(&self) -> Result<(Direction, HSTRING)> {
        unreachable!()
    }
    fn subscribe(&self, _: Sink) -> Result<i64> {
        unreachable!()
    }
    fn revoke(&self, t: i64) -> Result<()> {
        assert_eq!(t, 5);
        self.op(Stage::Revoke)
    }
    fn send(&self, _: &[u8]) -> Result<()> {
        unreachable!()
    }
    fn close(&self) -> Result<()> {
        self.op(Stage::Close)
    }
}
#[test]
fn d_l11_revoke_or_close_failure_retains_ownership_after_worker_exit() {
    for failure in [Stage::Close, Stage::Revoke] {
        let r = usb(1, Input);
        let mut st = fixture(vec![r.clone()]);
        let stamp = open(&mut st, 1);
        let (tx, rx) = mpsc::channel();
        let exit = owner::release(
            Probe(tx, Some(failure)),
            Some(5),
            &st.leases[&1].gate,
            |_| {},
        );
        assert_eq!(exit, Exit::Unconfirmed(failure));
        assert_eq!(rx.iter().collect::<Vec<_>>(), [Stage::Revoke, Stage::Close]);
        st.retired(stamp.serial, exit, ZERO);
        assert!(st.apply(vec![]));
        let mut alias = r;
        alias.id = id(77);
        alias.key.id = "alias".into();
        assert!(st.apply(vec![alias.clone()]));
        publish(&mut st, Midi(Input), Snapshot::Ports(vec![row(&alias)]));
        assert!(st.reserve(alias.id, ZERO).is_none());
        assert_eq!(st.leases.len(), 1);
    }
}
#[test]
fn d_l12_preparing_and_processing_callbacks_revoke_drain_and_late_arrival() {
    let mut st = fixture(vec![usb(1, Input)]);
    let s = st.reserve(id(1), ZERO).unwrap();
    let gate = st.leases[&s].gate.clone();
    let (mut sink, rx) = Sink::new();
    sink.gate = Some(gate.clone());
    sink.capture(|| unreachable!());
    assert!(rx.try_recv().is_err());
    assert!(st.ready(s, ZERO));
    let stamp = st.leases[&s].stamp;
    let (tx, log) = mpsc::channel();
    let mut worker = None;
    sink.capture(|| {
        st.invalidate(s);
        let gate = gate.clone();
        worker = Some(thread::spawn(move || {
            owner::release(Probe(tx, None), Some(5), &gate, |_| {})
        }));
        assert_eq!(log.recv_timeout(SECOND).unwrap(), Stage::Revoke);
        sink.capture(|| unreachable!());
        assert!(log.try_recv().is_err());
        Ok(msg(1))
    });
    assert_eq!(worker.unwrap().join().unwrap(), Exit::Released);
    assert_eq!(log.recv().unwrap(), Stage::Close);
    let data = rx.try_recv().unwrap().finish(ZERO).unwrap();
    st.route(stamp, data, vec![id(8)], None);
    assert!(st.starts.is_empty());
    assert_eq!(sink.capacity.available_permits(), CAP);
    assert_eq!(gate.state.lock().unwrap().1, 0);
    assert!(rx.try_recv().is_err());
}
#[test]
fn open_cancel_stop_close_stalls_and_parallel_exit_budget() {
    let mut st = fixture((1..=5).map(|n| usb(n, Output)).collect());
    for n in 1..=4 {
        st.reserve(id(n), ZERO).unwrap();
    }
    st.invalidate(2); // Cancel is in progress; not terminal
    st.leases.get_mut(&3).unwrap().transition(Phase::Stop, ZERO);
    st.leases
        .get_mut(&4)
        .unwrap()
        .transition(Phase::Close, ZERO);
    let live = open(&mut st, 5);
    st.tick(LIMIT - MS);
    assert!(st.leases.values().all(|l| l.quarantine.is_none()));
    st.tick(LIMIT);
    for (n, stage) in [
        (1, Stage::Open),
        (2, Stage::Open),
        (3, Stage::Revoke),
        (4, Stage::Close),
    ] {
        assert_eq!(st.leases[&n].quarantine, Some(stage));
        assert!(!st.ready(n, LIMIT))
    }
    assert!(st.current(live));
    assert_eq!(st.shutdown(LIMIT), LIMIT * 2);
    assert_eq!(st.shutdown(LIMIT + SECOND), LIMIT * 2);
    assert!(st.action(live, 1, msg(1), LIMIT).is_none());
    st.retired(live.serial, Exit::Released, LIMIT);
    assert_eq!(st.leases.len(), 4);
    let h = Shared::new();
    st.exit = Some(ZERO);
    *h.state.lock().unwrap() = st;
    let report = supervisor::supervise(h, |_, _| unreachable!());
    assert_eq!(report.ports.len(), 4);
    assert!(report.watchers.is_empty());
}
#[test]
fn clean_exit_reaps_all_and_idle_supervisor_never_initializes_devices() {
    let h = Shared::new();
    let mut st = fixture(vec![usb(1, Input), usb(2, Output)]);
    open(&mut st, 1);
    open(&mut st, 2);
    st.shutdown(ZERO);
    for s in 1..=2 {
        st.retired(s, Exit::Released, MS)
    }
    assert!(st.leases.is_empty());
    *h.state.lock().unwrap() = st;
    let report = supervisor::supervise(h, |_, _| unreachable!());
    assert!(report.watchers.is_empty() && report.ports.is_empty());
}

#[test]
fn independent_supervisor_reaps_real_workers_and_reopens_with_new_serial() {
    fn fake_watch(h: Arc<Shared>, src: Source, epoch: u64) -> Result<()> {
        let Midi(d) = src else { unreachable!() };
        h.edit(|st, _| {
            st.signal(src, epoch, Event::Complete);
            let rows = st
                .regs
                .iter()
                .filter(|r| r.key.direction == d)
                .map(row)
                .collect();
            publish(st, src, Snapshot::Ports(rows))
        });
        drop(
            h.wake
                .wait_while(h.state.lock().unwrap(), |st| st.exit.is_none())
                .unwrap(),
        );
        Ok(())
    }
    fn fake_owner(h: Arc<Shared>, s: Serial) -> Exit {
        h.edit(|st, t| assert!(st.ready(s, t)));
        drop(
            h.wake
                .wait_while(h.state.lock().unwrap(), |st| !st.leases[&s].invalid)
                .unwrap(),
        );
        let (tx, log) = mpsc::channel();
        let gate = h.state.lock().unwrap().leases[&s].gate.clone();
        let result = owner::release(Probe(tx, None), Some(5), &gate, |phase| {
            h.edit(|st, t| st.leases.get_mut(&s).unwrap().transition(phase, t))
        });
        assert_eq!(
            log.iter().collect::<Vec<_>>(),
            [Stage::Revoke, Stage::Close]
        );
        result
    }
    let h = Shared::new();
    assert!(h.edit(|st, _| st.apply(vec![usb(1, Input), usb(2, Output)])));
    let run = h.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        tx.send(supervisor::drive(run, fake_watch, fake_owner))
            .unwrap()
    });
    let ready = |old| {
        let (st, timeout) = h
            .wake
            .wait_timeout_while(h.state.lock().unwrap(), LIMIT, |st| {
                st.leases
                    .values()
                    .filter(|l| !l.invalid && l.phase == Phase::Ready && l.stamp.serial != old)
                    .count()
                    != 2
            })
            .unwrap();
        assert!(!timeout.timed_out());
        st.leases
            .values()
            .find(|l| l.reg.key.direction == Input)
            .unwrap()
            .stamp
    };
    let old = ready(0);
    h.edit(|st, _| {
        st.signal(Midi(Input), 1, Event::Removed(usb(1, Input).key.id));
        st.signal(Midi(Input), 1, Event::Change);
        publish(st, Midi(Input), Snapshot::Ports(vec![row(&usb(1, Input))]))
    });
    assert_ne!(ready(old.serial).connection, old.connection);
    h.edit(State::shutdown);
    let report = rx.recv_timeout(LIMIT + SECOND).unwrap();
    assert!(report.watchers.is_empty() && report.ports.is_empty());
    assert!(h.state.lock().unwrap().leases.is_empty());
}

#[test]
fn managed_input_drops_previous_config_and_wakes_for_valid_read_and_stop() {
    let h = Shared::new();
    let regs = vec![usb(1, Input)];
    let mut st = fixture(regs.clone());
    open(&mut st, 1);
    let (mut sink, rx) = Sink::new();
    sink.gate = Some(st.leases[&1].gate.clone());
    sink.capture(|| Ok(msg(5)));
    assert!(st.apply(regs));
    *h.state.lock().unwrap() = st;
    let shared = h.clone();
    let (done, answer) = mpsc::channel();
    thread::spawn(move || {
        done.send(owner::input(&shared, 1, rx, |_, m| {
            (vec![id(m.data[0].into())], None)
        }))
        .unwrap()
    });
    sink.capture(|| Err(Stage::Receive.fault(Reason::Length)));
    sink.capture(|| Ok(msg(6)));
    let (guard, timeout) = h
        .wake
        .wait_timeout_while(h.state.lock().unwrap(), LIMIT, |s| s.starts.is_empty())
        .unwrap();
    assert!(!timeout.timed_out());
    assert_eq!(guard.starts[0].1, [id(6)]);
    drop(guard);
    h.edit(|st, _| st.invalidate(1));
    answer.recv_timeout(SECOND).unwrap().unwrap();
    assert_eq!(sink.capacity.available_permits(), CAP);
}

#[test]
fn cancel_call_blocked_while_clock_and_other_output_progress() {
    struct Held {
        entered: mpsc::Sender<()>,
        resume: Receiver<()>,
        done: Cell<bool>,
    }
    impl owner::Operation for Held {
        type Value = ();
        fn registration(&self) -> Option<Fault> {
            None
        }
        fn cancel(&self) {
            self.entered.send(()).unwrap();
            self.resume.recv().unwrap();
            self.done.set(true)
        }
        fn terminal(&self) -> bool {
            self.done.get()
        }
        fn wait(&self) {
            unreachable!()
        }
        fn take(self) -> Result<()> {
            Ok(())
        }
    }
    let mut st = fixture(vec![usb(1, Input), usb(2, Output)]);
    let s = st.reserve(id(1), ZERO).unwrap();
    let live = open(&mut st, 2);
    st.invalidate(s);
    let (entered, wait) = mpsc::channel();
    let (resume, rx) = mpsc::channel();
    let gate = st.leases[&s].gate.clone();
    let worker = thread::spawn(move || {
        let (got, reason) = owner::recover(
            Held {
                entered,
                resume: rx,
                done: Cell::default(),
            },
            || true,
        );
        assert_eq!(reason.unwrap().reason, Reason::Cancelled);
        got.unwrap();
        let (tx, log) = mpsc::channel();
        let result = owner::release(Probe(tx, None), None, &gate, |_| {});
        assert_eq!(log.iter().collect::<Vec<_>>(), [Stage::Close]);
        result
    });
    wait.recv_timeout(SECOND).unwrap();
    st.tick(LIMIT);
    assert_eq!(st.leases[&s].quarantine, Some(Stage::Open));
    assert!(st.reserve(id(1), LIMIT).is_none());
    let ticket = st.action(live, 4, msg(1), LIMIT).unwrap();
    assert!(st.begin(live, msg(1), LIMIT));
    st.returned(live, Ok(()), LIMIT + MS);
    assert!(ticket.continues(&st, Some(4)));
    // Exercise real local OSC / simulated OBS while the fake Cancel call
    // still owns its slot. No product backend switch or physical MIDI.
    crate::core::obs_tests::all_choices_over_osc_with_independent_success_markers();
    resume.send(()).unwrap();
    st.retired(s, worker.join().unwrap(), LIMIT + MS);
    assert!(!st.leases.contains_key(&s));
    assert!(st.reserve(id(1), LIMIT + MS).is_none());
}
