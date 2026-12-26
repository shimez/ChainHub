use super::*;
use crate::midi::CAP;
use std::{cell::RefCell, thread, time::Duration};
use uuid::Uuid;

// Independent wire expectations for the external WinMM peer's "matrix".
pub(super) const MATRIX: &[&[u8]] = &[
    &[0x90, 48, 127],
    &[0x90, 48, 0],
    &[0x8f, 48, 64],
    &[0xa1, 49, 83],
    &[0xb2, 19, 74],
    &[0xc3, 71],
    &[0xd4, 75],
    &[0xe5, 0, 0],
    &[0xe5, 0, 64],
    &[0xef, 127, 127],
    &[0xb0, 120, 0],
    &[0xb0, 121, 0],
    &[0xb0, 122, 127],
    &[0xb0, 123, 0],
    &[0xb0, 124, 0],
    &[0xb0, 125, 0],
    &[0xb0, 126, 0],
    &[0xb0, 127, 0],
    &[0xf1, 21],
    &[0xf2, 52, 18],
    &[0xf3, 9],
    &[0xf6],
    &[0xf8],
    &[0xfa],
    &[0xfb],
    &[0xfc],
    &[0xfe],
    &[0xff],
];

fn bytes(message: Short) -> Vec<u8> {
    message.packed().to_le_bytes()[..message.len()].to_vec()
}

#[test]
fn wire_boundaries() {
    for channel in [0, 15] {
        for status in [0x80, 0x90, 0xa0, 0xb0, 0xc0, 0xd0, 0xe0] {
            for value in [0, 127] {
                let mut wire = vec![status | channel, value];
                if !matches!(status, 0xc0 | 0xd0) {
                    wire.push(value);
                }
                assert_eq!(bytes(short(&wire).unwrap()), wire);
            }
        }
    }
    for &wire in MATRIX {
        assert_eq!(bytes(short(wire).unwrap()), wire);
    }
}

#[test]
fn malformed_raw_does_not_synthesize_velocity_or_poison_next_event() {
    let invalid: &[(&[u8], Reason)] = &[
        (&[], Reason::Length),
        (&[0x90, 48], Reason::Length),
        (&[0xc0], Reason::Length),
        (&[0xc0, 1, 0], Reason::Length),
        (&[0x90, 1, 2, 3], Reason::Length),
        (&[0xf8, 0], Reason::Length),
        (&[0x90, 128, 0], Reason::Data),
        (&[0x90, 1, 255], Reason::Data),
        (&[0x30, 64], Reason::Undefined),
        (&[0xf4], Reason::Undefined),
        (&[0xf5], Reason::Undefined),
        (&[0xf9], Reason::Undefined),
        (&[0xfd], Reason::Undefined),
        (&[0xf0, 1, 2, 0xf7], Reason::SysEx),
        (&[0xf0], Reason::SysEx),
        (&[0xf7], Reason::SysEx),
    ];
    for &(wire, expected) in invalid {
        let load = |w: &[u8]| {
            read_raw(w.len() as u32, 1024, |b| {
                b.copy_from_slice(&w[..b.len()]);
                Ok(())
            })
        };
        assert_eq!(load(wire).unwrap_err().reason, expected);
        assert_eq!(bytes(load(&[0x90, 48, 127]).unwrap()), [0x90, 48, 127]);
    }
    assert!(read_raw(3, 2, |_| unreachable!()).is_err());
    assert_eq!(
        read_raw(2, 2, |_| Err(Error::empty())).unwrap_err().stage,
        Stage::Receive
    );
    assert_eq!(
        receive(Err(Error::empty())).unwrap_err().reason,
        Reason::Null
    );
    assert_eq!(bytes(short(&[0xf8]).unwrap()), [0xf8]);
}

#[test]
fn apartment_balance_and_changed_mode() {
    thread::spawn(|| {
        let a = Apartment::enter().unwrap();
        assert_eq!(a.state, Initialization::New);
        let nested = Apartment::enter().unwrap();
        assert_eq!(nested.state, Initialization::AlreadyInitialized);
        drop(nested);
        drop(a);
        // SAFETY: this private thread is now uninitialized. Enter STA to
        // exercise the actual OS failure, then balance just this success.
        assert_eq!(unsafe { RoInitialize(0) }, 0);
        assert_eq!(Apartment::enter().err().unwrap().code, Some(0x80010106));
        assert_eq!(Apartment::enter().err().unwrap().stage, Stage::Initialize);
        unsafe { RoUninitialize() };
        assert_eq!(Apartment::enter().unwrap().state, Initialization::New);
    })
    .join()
    .unwrap();
}

fn denied() -> Error {
    Error::from_hresult(windows::core::HRESULT(0x80070005u32 as i32))
}

#[test]
fn inline_completion_and_projection_errors() {
    let inline = |stage| {
        register(stage, |notify| {
            notify.try_send(()).unwrap();
            Ok(())
        })
        .unwrap()
    };
    assert_eq!(
        completed(Stage::Open, inline(Stage::Open), || Ok(17)).unwrap(),
        17
    );
    let abnormal = completed::<MidiInPort>(Stage::Open, inline(Stage::Open), || Err(denied()));
    assert_eq!(abnormal.err().unwrap().reason, Reason::Access);
    let fail = register(Stage::Open, |_| Err(denied())).unwrap_err();
    assert_eq!((fail.stage, fail.reason), (Stage::Open, Reason::Access));
    assert_eq!(
        completed::<MidiInPort>(Stage::Open, inline(Stage::Open), || Err(Error::empty()))
            .err()
            .unwrap()
            .reason,
        Reason::Null
    );
    assert_eq!(
        completed::<Vec<Endpoint>>(Stage::Enumerate, inline(Stage::Enumerate), || Err(denied()))
            .err()
            .unwrap()
            .stage,
        Stage::Enumerate
    );
    assert!(
        completed(Stage::Enumerate, inline(Stage::Enumerate), || Ok(Vec::<
            Endpoint,
        >::new(
        )))
        .unwrap()
        .is_empty()
    );
    assert!(guarded(|| panic!("injected callback panic")).is_err());
}

#[test]
fn concurrent_input_peak_includes_readers_before_publication() {
    use std::sync::Barrier;
    let (sink, rx) = Sink::new();
    assert_eq!(sink.capacity.peak(), 0);
    sink.capture(|| short(&[0xf8]));
    assert_eq!(sink.capacity.peak(), 1);
    rx.try_recv().unwrap().finish(Duration::ZERO).unwrap();
    // Readers may only finish once all callbacks have reserved their slots.
    let entered = Barrier::new(9);
    let release = Barrier::new(9);
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                sink.capture(|| {
                    entered.wait();
                    release.wait();
                    short(&[0xf8])
                })
            });
        }
        entered.wait();
        let observed = sink.capacity.peak();
        release.wait();
        assert_eq!(observed, 8);
    });
    drop(rx);
    assert_eq!(sink.capacity.available_permits(), CAP);
    assert_eq!(sink.capacity.peak(), 8);
}

#[test]
fn reserved_slots_keep_entry_epoch_across_both_edges() {
    let (sink, rx) = Sink::new();
    sink.capture(|| {
        sink.admission.transition();
        sink.capture(|| {
            sink.admission.transition();
            short(&[0x80, 60, 0])
        });
        short(&[0x90, 60, 100])
    });
    sink.capture(|| short(&[0xf8]));
    for stamp in 0..3 {
        let slot = rx.try_recv().unwrap();
        assert_eq!(slot.2, stamp);
        assert!(slot.finish(Duration::ZERO).is_ok());
    }
}
#[test]
fn overlapping_callbacks_and_read_failure_keep_wire_order() {
    let (sink, rx) = Sink::new();
    sink.capture(|| {
        sink.capture(|| receive(Err(denied())));
        sink.capture(|| short(&[0x80, 48, 0]));
        short(&[0x90, 48, 127])
    });
    let next = || rx.try_recv().unwrap().finish(Duration::ZERO);
    assert_eq!(bytes(next().unwrap()), [0x90, 48, 127]);
    assert_eq!(next().unwrap_err().stage, Stage::Receive);
    assert_eq!(bytes(next().unwrap()), [0x80, 48, 0]);
    for _ in 0..CAP {
        sink.capture(|| short(&[0xf8]));
    }
    sink.capture(|| unreachable!());
    assert_eq!(sink.lost.load(Ordering::Relaxed), 1);
    drop(rx);
    assert_eq!(sink.capacity.available_permits(), CAP);
}

#[test]
fn dequeued_pending_read_still_counts_against_input_limit() {
    let (sink, rx) = Sink::new();
    let mut held = None;
    // Interleave dequeue and arrivals inside the first read, without relying
    // on scheduling or sleeps. The channel itself now has all 256 slots free.
    sink.capture(|| {
        held = Some(rx.try_recv().unwrap());
        assert_eq!(sink.capacity.available_permits(), 255);
        assert_eq!(sink.capacity.peak(), 1);
        for i in 0..255 {
            sink.capture(|| short(&[0xb0, (i >> 7) as u8, (i & 127) as u8]));
        }
        assert_eq!(sink.capacity.available_permits(), 0);
        assert_eq!(sink.capacity.peak(), CAP);
        sink.capture(|| unreachable!("full input must not start a read"));
        assert_eq!(sink.capacity.peak(), CAP);
        assert_eq!(sink.lost.load(Ordering::Relaxed), 1);
        short(&[0xfa])
    });
    assert_eq!(sink.capacity.available_permits(), 0);
    assert_eq!(bytes(held.unwrap().finish(Duration::ZERO).unwrap()), [0xfa]);
    assert_eq!(sink.capacity.available_permits(), 1);
    sink.capture(|| short(&[0xfc]));
    for i in 0..255 {
        let msg = rx.try_recv().unwrap().finish(Duration::ZERO).unwrap();
        assert_eq!(bytes(msg), [0xb0, (i >> 7) as u8, (i & 127) as u8]);
    }
    assert_eq!(
        bytes(rx.try_recv().unwrap().finish(Duration::ZERO).unwrap()),
        [0xfc]
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(sink.capacity.available_permits(), CAP);
    assert_eq!(sink.capacity.peak(), CAP);
    assert_eq!(sink.lost.load(Ordering::Relaxed), 1);
}

#[test]
fn abandoned_slots_and_disconnected_queue_return_permits_once() {
    let (sink, rx) = Sink::new();
    sink.capture(|| {
        drop(rx.try_recv().unwrap());
        assert_eq!(sink.capacity.available_permits(), CAP - 1);
        short(&[0xf8])
    });
    assert_eq!(sink.capacity.available_permits(), CAP);
    sink.capture(|| short(&[0xf8]));
    drop(rx.try_recv().unwrap());
    assert_eq!(sink.capacity.available_permits(), CAP);
    drop(rx);
    sink.capture(|| unreachable!("queue disconnected"));
    assert_eq!(sink.capacity.available_permits(), CAP);
    assert_eq!(sink.capacity.peak(), 1);
    assert_eq!(sink.lost.load(Ordering::Relaxed), 1);
}

#[test]
fn rejected_reads_and_panic_are_counted_in_order_and_recover() {
    use Reason::*;
    let (sink, rx) = Sink::new();
    let next = || rx.try_recv().unwrap().finish(Duration::ZERO);
    sink.capture(|| short(&[0x90, 48, 127]));
    sink.capture(|| short(&[0x90, 48]));
    sink.capture(|| short(&[0x90, 128, 0]));
    sink.capture(|| short(&[0xfd]));
    sink.capture(|| short(&[0xf0, 0xf7]));
    sink.capture(|| read_raw(2, 2, |_| Err(denied())));
    sink.capture(|| short(&[0xc0, 1]));
    guarded(|| {
        sink.capture(|| {
            // A later callback has completed before this one unwinds.
            sink.capture(|| short(&[0xf8]));
            panic!("injected after reservation");
        });
    })
    .unwrap();
    sink.capture(|| short(&[0x80, 48, 0]));
    assert_eq!(sink.capacity.available_permits(), CAP - 10);
    assert_eq!(sink.capacity.peak(), 10);
    assert_eq!(bytes(next().unwrap()), [0x90, 48, 127]);
    for reason in [Length, Data, Undefined, SysEx, Access] {
        let fault = next().unwrap_err();
        assert_eq!((fault.stage, fault.reason), (Stage::Receive, reason));
    }
    assert_eq!(bytes(next().unwrap()), [0xc0, 1]);
    assert_eq!(next().unwrap_err(), Stage::Receive.fault(Callback));
    assert_eq!(bytes(next().unwrap()), [0xf8]);
    assert_eq!(bytes(next().unwrap()), [0x80, 48, 0]);
    assert_eq!(sink.capacity.available_permits(), CAP);
    assert_eq!(sink.capacity.peak(), 10);
    assert_eq!(sink.lost.load(Ordering::Relaxed), 0);
    let counts = sink.rejected.each_ref().map(|c| c.load(Ordering::Relaxed));
    for reason in [Length, Data, Undefined, SysEx, Access, Callback] {
        assert_eq!(counts[reason as usize], 1, "{reason:?}");
    }
    assert_eq!(counts.iter().sum::<usize>(), 6);
    assert!(rx.try_recv().is_err());
    println!(
        "Length=1 Data=1 Undefined=1 SysEx=1 RawData(Access)=1 Callback=1 normal=4 lost=0 free={CAP}"
    );
}

struct Fake {
    log: Rc<RefCell<Vec<Stage>>>,
    direction: Direction,
    failure: Option<Stage>,
}
impl Fake {
    fn step(&self, stage: Stage) -> Result<()> {
        self.log.borrow_mut().push(stage);
        if self.failure == Some(stage) {
            stage.api(Err(denied()))
        } else {
            Ok(())
        }
    }
}
impl PortOps for Fake {
    fn identity(&self) -> Result<(Direction, HSTRING)> {
        self.step(Stage::Verify)?;
        Ok((self.direction, HSTRING::from("device")))
    }
    fn subscribe(&self, _: Sink) -> Result<i64> {
        self.step(Stage::Subscribe)?;
        Ok(0)
    }
    fn revoke(&self, token: i64) -> Result<()> {
        assert_eq!(token, 0);
        self.step(Stage::Revoke)
    }
    fn send(&self, data: &[u8]) -> Result<()> {
        assert_eq!(data, [0xc0, 0]);
        self.step(Stage::Send)
    }
    fn close(&self) -> Result<()> {
        self.step(Stage::Close)
    }
}

#[test]
fn failed_setup_and_io_release_once() {
    use Stage::*;
    let owner = Apartment::enter().unwrap();
    for failure in [Verify, Subscribe, Send, Revoke, Close] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let direction = if failure == Send {
            Direction::Output
        } else {
            Direction::Input
        };
        let ep = Endpoint {
            direction,
            id: "device".into(),
            name: String::new(),
        };
        let port = Fake {
            log: log.clone(),
            direction,
            failure: Some(failure),
        };
        let sink = (direction == Direction::Input).then(|| Sink::new().0);
        let outcome = Handle::attach(&owner, port, &ep, sink).and_then(|handle| {
            if direction == Direction::Output {
                handle.send(short(&[0xc0, 0])?)?;
            }
            handle.close()
        });
        assert_eq!(outcome.unwrap_err().stage, failure);
        let expected: &[Stage] = match failure {
            Verify => &[Verify, Close],
            Subscribe => &[Verify, Subscribe, Close],
            Send => &[Verify, Send, Close],
            _ => &[Verify, Subscribe, Revoke, Close],
        };
        assert_eq!(&*log.borrow(), expected);
        assert_eq!(Rc::strong_count(&owner), 1);
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    let port = Fake {
        log: log.clone(),
        direction: Direction::Output,
        failure: None,
    };
    let ep = Endpoint {
        direction: Direction::Output,
        id: "different".into(),
        name: String::new(),
    };
    assert_eq!(
        Handle::attach(&owner, port, &ep, None)
            .err()
            .unwrap()
            .reason,
        Reason::Mismatch
    );
    assert_eq!(&*log.borrow(), &[Verify, Close]);
}

// No embedded machine identifiers. Only one authorized standard pair's A
// side may be opened; the independent process owns B. Never forward input.
fn dedicated(driver: &Driver, direction: Direction, pair: Uuid) -> Endpoint {
    let list = driver.list(direction).unwrap();
    println!(
        "enumerated {direction:?} count={} named={}",
        list.len(),
        list.iter().filter(|e| !e.name.is_empty()).count()
    );
    let mut matches = list
        .into_iter()
        .filter(|ep| managed::dedicated_a(&ep.id, pair));
    let ep = matches.next().expect("dedicated A missing");
    assert!(matches.next().is_none(), "ambiguous endpoint");
    ep
}

#[test]
#[ignore = "needs permission, CH41D_PAIR and an independent WinMM peer on B"]
fn isolated_wire() {
    let pair = std::env::var("CH41D_PAIR")
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    assert!(!pair.is_nil());
    thread::spawn(move || {
        let driver = Driver(Apartment::enter().unwrap());
        let input = dedicated(&driver, Direction::Input, pair);
        let output = dedicated(&driver, Direction::Output, pair);
        let (sink, received) = Sink::new();
        let lost = sink.lost.clone();
        let rx = driver
            .open(&input)
            .unwrap()
            .finish(&input, Some(sink))
            .unwrap();
        let tx = driver.open(&output).unwrap().finish(&output, None).unwrap();
        println!("READY A IN+OUT verified subscribed");
        for &expected in MATRIX {
            let msg = received
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .finish(Duration::from_secs(5))
                .unwrap();
            println!("RX {} {}", msg.packed(), msg.len());
            assert_eq!(bytes(msg), expected);
        }
        // Separate test vector, in reverse order to detect accidental echo.
        for &wire in MATRIX.iter().rev() {
            let msg = short(wire).unwrap();
            tx.send(msg).unwrap();
            println!("TX {} {}", msg.packed(), msg.len());
        }
        assert!(matches!(
            received.recv_timeout(Duration::from_millis(300)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        tx.close().unwrap();
        rx.close().unwrap();
        assert_eq!(lost.load(Ordering::Relaxed), 0);
        assert_eq!(Rc::strong_count(&driver.0), 1);
        println!("CLOSED A OUT+IN revoked");
    })
    .join()
    .unwrap();
}
