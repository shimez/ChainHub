use super::*;
mod j1;
use crate::{engine::Engine, logging::Log};
use chainhub::config::{RawConfig, ValidatedConfig};
use serde_json::json;
use std::rc::Rc;

fn exercise(test: impl FnOnce(&mut Engine<'_>, &Shared, [Stamp; 2], &mut Log)) {
    let m = crate::midi::Midi::new();
    let mut st = fixture(vec![usb(1, Output), usb(2, Output), usb(3, Input)]);
    let stamps = [open(&mut st, 1), open(&mut st, 2)];
    open(&mut st, 3);
    st.settings.enabled = true;
    *m.pair_test_state().state.lock().unwrap() = st;
    let mut raw = json!(RawConfig::default());
    let fixed = |n: i32| json!({"source":"fixed","value":{"type":"int32","value":n}});
    raw["midi"]["enabled"] = json!(true);
    for i in [1, 2] {
        raw["midi"]["outputs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":id(i),"name":format!("out{i}"),"binding":{"kind":"manual"}}));
        raw["chains"].as_array_mut().unwrap().push(json!({"id":id(10+i),"name":format!("pair{i}"),"retrigger":"ignore","actions":[
            {"kind":"midi","message":"note_on_off","output":{"mode":"device","output_id":id(i)},"channel":fixed(1),"note":fixed(60),"velocity":fixed(127),"hold_ms":250},
            {"kind":"osc","address":"/done","arguments":[]}
        ]}));
    }
    let cfg = ValidatedConfig::from_json(&raw.to_string()).unwrap();
    let mut e = Engine::new(&cfg);
    e.attach_obs(Arc::new(chainhub::obs::Client::new(|_| {})), 1);
    e.midi = Some(m.clone());
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut log = Log::open(dir.clone(), |_| {}).unwrap();
    #[cfg(feature = "trial")]
    crate::trial::boundary(-1);
    for i in 0..2 {
        let key = cfg.config().chains[i].id();
        e.request(key, Rc::from([]), &mut log);
        e.step(Instant::now(), || false, |_, _| unreachable!(), &mut log);
        e.request(key, Rc::from([]), &mut log);
    }
    assert_eq!(e.sequence().1, 2);
    #[cfg(feature = "trial")]
    {
        crate::trial::boundary(0);
        e.request(cfg.config().chains[0].id(), Rc::from([]), &mut log);
        println!("Trial -1ms: accepted 2; boundary 0ms before On result");
    }
    test(&mut e, m.pair_test_state(), stamps, &mut log);
    assert_eq!(e.deadline(), None);
    assert_eq!(e.active_count(), 0);
    #[cfg(feature = "trial")]
    {
        e.request(cfg.config().chains[0].id(), Rc::from([]), &mut log);
        assert_eq!(e.sequence().1, 2);
        println!("Trial 0ms: rejected new root after retirement, serial remains 2");
        crate::trial::boundary(-1);
    }
    assert!(log.finish(LIMIT));
    std::fs::remove_dir_all(dir).unwrap();
}

fn begin(h: &Shared, out: Stamp, word: u32) {
    h.edit(|s, t| {
        let p = s.prepare_head(out.serial, t).unwrap();
        assert_eq!(p.msg.packed(), word);
        assert!(s.prepared(p, true, t));
    });
}
const ON: u32 = 0x7f3c90;
const OFF: u32 = 0x3c80;

#[test]
fn j1_existing_off() {
    let end = MS * 100;
    for stage in [
        "fifo",
        "prepare",
        "allowed",
        "api",
        "published",
        "late",
        "individual",
    ] {
        let mut s = fixture(vec![usb(1, Output), usb(2, Output)]);
        let outputs = [open(&mut s, 1), open(&mut s, 2)];
        let mut jobs = Vec::new();
        for o in outputs {
            let msg = short(&[0x80, 60, 0]).unwrap();
            let ticket = s.enqueue_action(o, o.serial, msg, ZERO, true).unwrap();
            let prep = if stage == "fifo" {
                None
            } else {
                s.prepare_head(o.serial, MS)
            };
            if !matches!(stage, "fifo" | "prepare") {
                assert!(s.prepared(prep.unwrap(), true, MS * 2));
            }
            if stage == "published" {
                s.returned(o, Ok(()), MS * 3);
            }
            jobs.push((o, ticket, prep));
        }
        let e = if stage == "individual" {
            SECOND + MS * 50
        } else {
            end
        };
        s.release_until = Some(e);
        s.stop_origin(None, e - MS * 90);
        let at = e.min(SECOND);
        s.tick(at);
        for (o, t, p) in jobs {
            if stage == "prepare" {
                assert!(!s.prepared(p.unwrap(), true, at));
            }
            if stage == "fifo" {
                assert!(s.prepare_head(o.serial, at).is_none());
            }
            let expected = match stage {
                "fifo" | "prepare" => Outcome::Unsent,
                "published" => Outcome::Sent,
                _ => Outcome::Unknown,
            };
            println!(
                "{stage} {o:?} E={e:?} ticket={:?} at={at:?} result={:?}",
                t.deadline,
                t.result.get()
            );
            assert_eq!(t.result.get(), Some(&expected));
            s.returned(o, Ok(()), at + MS);
            assert_eq!(t.result.get(), Some(&expected));
            assert!(s.leases[&o.serial].fifo.is_empty());
        }
    }
}

#[tokio::test]
async fn pair_clock_and_admission() {
    exercise(|e, h, outputs, log| {
        let at = Instant::now();
        for out in outputs {
            begin(h, out, ON);
            h.edit(|s, t| s.returned_at(out, Ok(()), t + MS * 20, at));
        }
        for _ in outputs {
            assert!(e.finish_midi_at(at + MS * 75, log));
        }
        assert_eq!(e.deadline(), Some(at + MS * 250));
        assert!(!e.finish_midi_at(at + MS * 250 - Duration::from_nanos(1), log));
        assert!(h.edit(|s, _| {
            s.leases
                .values()
                .all(|l| l.fifo.is_empty() && l.running.is_none())
        }));
        h.edit(|s, t| {
            let src = s.leases.values().find(|l| l.reg.id == id(3)).unwrap().stamp;
            s.route(src, msg(7), vec![], Some(outputs[0]));
            assert!(s.begin(outputs[0], msg(7), t));
            s.returned(outputs[0], Ok(()), t);
        });
        for ms in [250, 300] {
            assert!(e.finish_midi_at(at + MS * ms, log));
        }
        assert!(!e.has_ready());
        for out in outputs {
            begin(h, out, OFF);
            h.edit(|s, t| s.returned(out, Ok(()), t));
            assert!(e.finish_midi(log));
        }
        let mut sends = 0;
        for _ in outputs {
            e.step(
                Instant::now(),
                || false,
                |_, _| {
                    sends += 1;
                    Ok(())
                },
                log,
            );
        }
        assert_eq!(sends, 2);
        println!(
            "controlled ms: stamps={outputs:?}, On=0 publication tick +20 accepted=75 hold=250 pre=-1ns no Off, Off=250/300 both ok, continuations={sends}, slots=0"
        );
    });
}

#[tokio::test]
async fn pair_stop_matrix() {
    for stage in [
        "queued",
        "preparing",
        "api",
        "published",
        "hold",
        "off-queued",
        "off-preparing",
        "off-api",
        "off-done",
        "failed-on",
        "failed-off",
        "late",
        "disconnect",
        "full",
    ] {
        exercise(|e, h, outputs, log| {
            let at = Instant::now();
            let mut prepared = vec![];
            let mut sends = 0;
            if stage == "late" {
                // Advance the shared clock only after both APIs have begun.
                for out in outputs {
                    begin(h, out, ON);
                }
            }
            for out in outputs {
                if stage == "queued" {
                    continue;
                }
                if stage == "preparing" {
                    prepared.push(h.edit(|s, t| s.prepare_head(out.serial, t).unwrap()));
                    continue;
                }
                if stage != "late" {
                    begin(h, out, ON);
                }
                if stage == "api" {
                    continue;
                }
                h.edit(|s, t| {
                    let result = if stage == "failed-on" {
                        Err(Stage::Send.fault(Reason::Other))
                    } else {
                        Ok(())
                    };
                    s.returned_at(
                        out,
                        result,
                        if stage == "late" { t + SECOND } else { t },
                        at,
                    )
                });
                if stage == "published" {
                    continue;
                }
                assert!(e.finish_midi_at(at + MS, log));
                if stage == "disconnect" {
                    h.edit(|s, _| s.invalidate(out.serial));
                }
                if stage == "full" {
                    h.edit(|s, t| {
                        for _ in 0..CAP {
                            s.action(out, 999, msg(1), t).unwrap();
                        }
                    });
                }
            }
            if stage.starts_with("off-") || stage == "failed-off" {
                for _ in outputs {
                    assert!(e.finish_midi_at(at + MS * 250, log));
                }
                for out in outputs {
                    if stage == "off-queued" {
                        continue;
                    }
                    if stage == "off-preparing" {
                        prepared.push(h.edit(|s, t| s.prepare_head(out.serial, t).unwrap()));
                        continue;
                    }
                    begin(h, out, OFF);
                    sends += 1;
                    if stage == "off-done" || stage == "failed-off" {
                        h.edit(|s, t| {
                            s.returned(
                                out,
                                if stage == "failed-off" {
                                    Err(Stage::Send.fault(Reason::Other))
                                } else {
                                    Ok(())
                                },
                                t,
                            )
                        });
                    }
                }
            }
            println!("stop {stage} at +{:?}", at.elapsed());
            e.stop("test", || false, log);
            e.stop("repeat", || false, log);
            h.edit(|s, t| s.stop_origin(None, t));
            for p in prepared {
                assert_eq!(
                    h.edit(|s, t| s.prepared(p, true, t)),
                    stage == "off-preparing"
                );
                if stage == "off-preparing" {
                    sends += 1;
                }
            }
            for out in outputs {
                if matches!(stage, "published" | "hold" | "off-queued") {
                    begin(h, out, OFF);
                    sends += 1;
                }
                if matches!(
                    stage,
                    "published" | "hold" | "api" | "off-queued" | "off-preparing" | "off-api"
                ) {
                    h.edit(|s, t| s.returned(out, Ok(()), t));
                }
            }
            while e.finish_midi(log) {}
            assert_eq!(
                sends,
                if matches!(stage, "published" | "hold" | "failed-off") || stage.starts_with("off-")
                {
                    2
                } else {
                    0
                }
            );
            assert!(!e.has_ready());
            assert!(h.edit(|s, _| {
                s.leases
                    .values()
                    .all(|l| l.fifo.is_empty() && l.running.is_none())
            }));
            println!(
                "stop={stage} stamps={outputs:?} Off API count={sends} subsequent=0 tracking={:?}",
                e.deadline()
            );
        });
    }
}

#[tokio::test]
async fn pair_reopen_and_failure() {
    for mode in ["reopen", "on", "off", "off-timeout"] {
        exercise(|e, h, outputs, log| {
            let now = Instant::now();
            for out in outputs {
                begin(h, out, ON);
                h.edit(|s, t| {
                    s.returned_at(
                        out,
                        if mode == "on" {
                            Err(Stage::Send.fault(Reason::Other))
                        } else {
                            Ok(())
                        },
                        t,
                        now,
                    )
                });
                assert!(e.finish_midi_at(now + MS, log));
            }
            if mode == "on" {
                assert!(!e.has_ready());
                return;
            }
            if mode == "reopen" {
                h.edit(|s, _| {
                    for out in outputs {
                        s.invalidate(out.serial);
                        s.retired(out.serial, Exit::Released, ZERO);
                        let new = open(s, out.serial.into());
                        assert_ne!(out.connection, new.connection);
                        println!("reconnected {out:?} -> {new:?}");
                    }
                });
                e.stop("reopen", || false, log);
                assert!(h.edit(|s, _| s.leases.values().all(|l| l.fifo.is_empty())));
                return;
            }
            for _ in outputs {
                assert!(e.finish_midi_at(now + MS * 300, log));
            }
            for out in outputs {
                begin(h, out, OFF);
            }
            h.edit(|s, t| {
                for out in outputs {
                    if mode == "off-timeout" {
                        s.returned(out, Ok(()), t + SECOND);
                    } else {
                        s.returned(out, Err(Stage::Send.fault(Reason::Other)), t);
                    }
                }
            });
            for _ in outputs {
                assert!(e.finish_midi(log));
            }
            assert!(!e.has_ready());
        });
    }
}

#[tokio::test]
async fn pair_shared_cutoff() {
    for budget in [0, 12, 500] {
        exercise(|e, h, outputs, log| {
            for out in outputs {
                begin(h, out, ON);
                h.edit(|s, t| s.returned(out, Ok(()), t));
            }
            let start = Instant::now();
            e.release_before_switch(start, start + MS * budget, log);
            let elapsed = start.elapsed();
            let cap = start + MS * budget.min(100);
            assert_eq!(
                h.edit(|s, _| s.release_until),
                Some(cap.saturating_duration_since(h.start))
            );
            assert!(elapsed >= MS * budget.min(100));
            assert!(h.edit(|s, t| {
                outputs
                    .iter()
                    .all(|o| s.prepare_head(o.serial, t).is_none())
            }));
            e.finish_releases(log);
            println!(
                "budget={budget}ms shared cutoff={}ms elapsed={elapsed:?} outputs=2 blocked, pending={:?}",
                budget.min(100),
                e.deadline()
            );
        });
    }
}
