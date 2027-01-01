use super::*;
use crate::engine::PAIR_WAITS;

fn publish(h: &Shared, outputs: [Stamp; 2]) {
    for o in outputs {
        begin(h, o, ON);
        h.edit(|s, t| s.returned(o, Ok(()), t));
    }
}

#[tokio::test]
async fn j1_boundary() {
    let end = MS * 100;
    let ns = Duration::from_nanos(1);
    for stage in ["accept", "prepare", "begin"] {
        for reverse in [false, true] {
            for at in [end - ns, end, end + ns] {
                exercise(|e, h, mut outputs, log| {
                    publish(h, outputs);
                    if reverse {
                        outputs.reverse();
                    }
                    e.midi.as_ref().unwrap().release_window(h.start + end);
                    let admitted = stage != "accept" || at < end;
                    super::super::super::J1_CLOCK.set(Some(if stage == "accept" {
                        at
                    } else {
                        end - 3 * ns
                    }));
                    e.stop("cutoff", || false, log);
                    super::super::super::J1_CLOCK.set(None);
                    let mut s = h.state.lock().unwrap();
                    assert_eq!(s.release_until, Some(end));
                    let mut ready = vec![];
                    for o in outputs {
                        assert_eq!(s.leases[&o.serial].fifo.len(), usize::from(admitted));
                    }
                    for o in outputs {
                        let p = s.prepare_head(
                            o.serial,
                            if stage == "begin" { end - 2 * ns } else { at },
                        );
                        assert_eq!(p.is_some(), stage == "begin" || at < end);
                        if let Some(p) = p {
                            assert_eq!(p.output, o);
                            assert_eq!(p.msg.packed(), OFF);
                            ready.push(p);
                        }
                    }
                    for p in ready {
                        assert_eq!(s.prepared(p, true, at), at < end);
                    }
                    println!(
                        "R01 {stage} E={end:?} t={at:?} order={outputs:?} admitted={admitted} allowed={}",
                        at < end
                    );
                    s.tick(end.max(at));
                    for o in outputs {
                        s.returned(o, Ok(()), end + ns);
                    }
                    drop(s);
                    e.finish_releases(log);
                    assert!(!e.has_ready());
                });
            }
        }
    }
}

#[test]
fn j1_permit_and_delayed_call() {
    let h = Shared::new();
    let mut s = fixture(vec![usb(1, Output)]);
    let o = open(&mut s, 1);
    let end = 100 * MS;
    let ticket = s
        .enqueue_action(o, 1, short(&[0x80, 60, 0]).unwrap(), ZERO, true)
        .unwrap();
    let p = s.prepare_head(o.serial, MS).unwrap();
    s.release_until = Some(end);
    *h.state.lock().unwrap() = s;
    let clock = &super::super::super::J1_CLOCK;
    clock.set(Some(end - Duration::from_nanos(1)));
    let mut calls = 0;
    owner::send_one(&h, p, Ok, |buffer| {
        // Simulate preemption between permission and the external call.
        assert!(ticket.progress.started.get().is_some());
        clock.set(Some(end));
        h.edit(|s, _| {
            assert_eq!(ticket.result.get(), Some(&Outcome::Unknown));
            s.install(s.regs.clone());
            assert!(!s.current(o));
        });
        assert_eq!(buffer.packed(), OFF);
        calls += 1;
        clock.set(Some(end + MS));
        Ok(())
    })
    .unwrap();
    clock.set(None);
    assert_eq!(calls, 1);
    assert_eq!(ticket.result.get(), Some(&Outcome::Unknown));
    assert!(ticket.progress.sent_at.get().is_none());
    let s = h.state.lock().unwrap();
    let l = &s.leases[&o.serial];
    assert!(l.fifo.is_empty() && l.running.is_none());
    println!(
        "R02 control: permit E-1ns {o:?}, invalidate E, simulated old call returns E+1ms, Unknown unchanged; current {:?} no retry",
        l.stamp
    );
}

#[tokio::test]
async fn j1_wait_paths() {
    for mode in [
        "none", "zero", "done", "early", "partial", "lost", "full", "api",
    ] {
        exercise(|e, h, outputs, log| {
            if mode != "none" {
                publish(h, outputs);
            }
            if matches!(mode, "done" | "partial" | "api") {
                e.stop("detach", || false, log);
                for o in outputs {
                    begin(h, o, OFF);
                    if mode == "done" || mode == "partial" && o == outputs[0] {
                        h.edit(|s, t| s.returned(o, Ok(()), t));
                    }
                }
            }
            if mode == "lost" {
                h.edit(|s, _| {
                    for o in outputs {
                        s.invalidate(o.serial)
                    }
                });
            }
            if mode == "full" {
                h.edit(|s, t| {
                    for o in outputs {
                        for _ in 0..CAP {
                            s.enqueue_action(o, 999, short(&[0x80, 61, 0]).unwrap(), t, true)
                                .unwrap();
                        }
                    }
                });
            }
            PAIR_WAITS.with(|w| w.borrow_mut().clear());
            std::thread::scope(|scope| {
                if mode == "early" {
                    scope.spawn(|| {
                        let (guard, wait) = h
                            .wake
                            .wait_timeout_while(h.state.lock().unwrap(), SECOND, |s| {
                                outputs.iter().any(|o| s.leases[&o.serial].fifo.is_empty())
                            })
                            .unwrap();
                        drop(guard);
                        assert!(!wait.timed_out());
                        for o in outputs {
                            begin(h, o, OFF);
                            h.edit(|s, t| s.returned(o, Ok(()), t));
                        }
                    });
                }
                let start = Instant::now();
                let budget = if mode == "zero" { ZERO } else { MS * 500 };
                e.release_before_switch(start, start + budget, log);
                let elapsed = start.elapsed();
                let waits = PAIR_WAITS.take();
                println!(
                    "R05 {mode} elapsed={elapsed:?} waits={waits:?} pending={}",
                    e.release_count()
                );
                if mode == "early" || mode == "done" {
                    assert_eq!(e.release_count(), 0);
                }
                if matches!(mode, "partial" | "api") {
                    assert!(!waits.is_empty());
                } else if mode != "early" {
                    assert!(waits.is_empty());
                }
                for (at, requested, _) in waits {
                    assert!(at + requested <= start + budget.min(MS * 100));
                }
            });
            e.midi.as_ref().unwrap().pause();
            e.finish_releases(log);
            assert!(!e.has_ready());
            if matches!(mode, "partial" | "api") {
                h.edit(|s, t| {
                    for o in outputs {
                        s.returned(o, Ok(()), t)
                    }
                });
                assert!(!e.finish_midi(log));
            }
        });
    }
}

#[tokio::test]
#[ignore = "bounded J1 timing series, explicit invocation only"]
async fn j1_return_time() {
    crate::engine::PAIR_TIMING.set(true);
    for budget in [0, 12, 500] {
        for i in 1..=3 {
            exercise(|e, h, outputs, log| {
                publish(h, outputs);
                PAIR_WAITS.with(|w| {
                    w.borrow_mut().clear();
                    w.borrow_mut().reserve(4);
                });
                crate::engine::PAIR_COLLECTION.set(ZERO);
                let start = Instant::now();
                let d = start + MS * budget;
                let end = d.min(start + MS * 100);
                e.release_before_switch(start, d, log);
                let returned = Instant::now();
                let waits = PAIR_WAITS.take();
                let samples: Vec<_> = waits
                    .iter()
                    .map(|&(a, b, c)| {
                        [(a - start).as_nanos(), b.as_nanos(), (c - start).as_nanos()]
                    })
                    .collect();
                let slots = e.release_count();
                e.midi.as_ref().unwrap().pause();
                e.finish_releases(log);
                println!(
                    "R03 {}",
                    json!({"budget_ms":budget,"i":i,"wait_ns":samples,"collect_ns":crate::engine::PAIR_COLLECTION.get().as_nanos(),"return_ns":(returned-start).as_nanos(),"over_ns":returned.saturating_duration_since(end).as_nanos(),"left_ns":d.saturating_duration_since(returned).as_nanos(),"slots":slots,"final":e.release_count()})
                );
                for (a, b, _) in waits {
                    assert!(a < end && a + b <= end && !b.is_zero());
                }
                assert_eq!(e.release_count(), 0);
            });
        }
    }
}
