use super::super::super::supervisor;
use super::*;
use std::thread;

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Normal,
    Empty,
    Fail,
    BluetoothDown,
    Missing,
    Ble,
    Stall,
    Close,
    Browser,
}
#[derive(Default)]
struct Plan {
    mode: Mode,
    starts: [usize; 3],
    scans: [usize; 3],
    remove_at: Option<usize>,
}
pub(super) struct Rig {
    h: Arc<Shared>,
    plan: Arc<Mutex<Plan>>,
    worker: Option<thread::JoinHandle<supervisor::Unconfirmed>>,
}
impl Rig {
    fn mode(&self, m: Mode) {
        self.plan.lock().unwrap().mode = m;
    }
    pub fn browser(&self) {
        self.mode(Mode::Browser)
    }
    pub fn idle(&self) {
        assert_eq!(self.plan.lock().unwrap().starts, [0; 3]);
        self.h.edit(|s, _| {
            assert!(
                s.inventory
                    .lanes
                    .iter()
                    .all(|l| !l.running && l.rows.is_empty())
            )
        });
    }
    fn connected(&self, n: usize) {
        let (s, _) = self
            .h
            .wake
            .wait_timeout_while(self.h.state.lock().unwrap(), Duration::from_secs(2), |s| {
                s.leases.values().filter(|l| s.current(l.stamp)).count() != n
            })
            .unwrap();
        let actual = s.leases.values().filter(|l| s.current(l.stamp)).count();
        drop(s);
        assert_eq!(actual, n);
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.h.edit(|s, t| s.shutdown(t));
        let result = self.worker.take().unwrap().join().unwrap();
        if !thread::panicking() {
            assert!(result.ports.is_empty());
            assert_eq!(
                result.watchers.len(),
                if self.plan.lock().unwrap().mode == Mode::Close {
                    3
                } else {
                    0
                }
            );
        }
    }
}
pub(super) fn cold(dir: &Path) -> (Editor, Rig) {
    let h = Shared::new();
    let names = catalog()
        .into_iter()
        .map(|(k, n)| ((k.direction, k.id), n.into()))
        .collect();
    let e = Editor::start(dir.into(), h.clone(), names).unwrap();
    let plan = Arc::new(Mutex::new(Plan::default()));
    let p = plan.clone();
    let shared = h.clone();
    let worker = thread::spawn(move || {
        supervisor::drive(
            shared,
            move |h, src, epoch| {
                let i = src.index();
                p.lock().unwrap().starts[i] += 1;
                h.edit(|s, _| s.signal(src, epoch, Event::Complete));
                loop {
                    let s = h
                        .wake
                        .wait_while(h.state.lock().unwrap(), |s| {
                            src.needed(s) && !s.inventory.get(src).dirty
                        })
                        .unwrap();
                    let mut plan = p.lock().unwrap();
                    let mode = plan.mode;
                    if !src.needed(&s) {
                        return if mode == Mode::Close {
                            Err(Stage::Close.fault(Reason::Other))
                        } else {
                            Ok(())
                        };
                    }
                    if mode == Mode::Browser && s.config == 2 && src == Midi(Input) {
                        plan.mode = Mode::Normal;
                        return Err(Stage::Initialize.fault(Reason::Other));
                    }
                    let rev = s.inventory.get(src).revision;
                    plan.scans[i] += 1;
                    let remove = plan.remove_at == Some(plan.scans[i]);
                    drop(plan);
                    drop(s);
                    if mode == Mode::Stall {
                        drop(
                            h.wake
                                .wait_while(h.state.lock().unwrap(), |s| src.needed(s))
                                .unwrap(),
                        );
                    }
                    let result = match src {
                        _ if mode == Mode::Fail => Err(Stage::Enumerate.fault(Reason::Other)),
                        Bluetooth if mode == Mode::BluetoothDown => {
                            Err(Stage::Initialize.fault(Reason::Access))
                        }
                        Bluetooth if mode == Mode::Missing => {
                            Err(Stage::Enumerate.fault(Reason::Data))
                        }
                        Bluetooth => Ok(Snapshot::BluetoothDevices(if mode == Mode::Ble {
                            vec![Aep {
                                id: "aep".into(),
                                container: id(8),
                                address: 123,
                                kind: AddressType::Public,
                                paired: true,
                                connected: true,
                            }]
                        } else {
                            vec![]
                        })),
                        Midi(d) => {
                            let mut rows: Vec<_> = catalog()
                                .into_iter()
                                .filter(|(k, _)| k.direction == d)
                                .map(|(key, _)| Row {
                                    usb: Observation::default(),
                                    key,
                                    container: None,
                                })
                                .collect();
                            if matches!(mode, Mode::Ble | Mode::BluetoothDown | Mode::Missing) {
                                rows.push(Row {
                                    usb: Observation::default(),
                                    key: key(
                                        d,
                                        "loop",
                                        Proof::Loop {
                                            pair: id(7),
                                            a: true,
                                        },
                                    ),
                                    container: None,
                                });
                                rows.push(Row {
                                    usb: Observation::default(),
                                    key: key(d, "ble", Proof::Manual),
                                    container: Some(id(8)),
                                });
                            }
                            if remove || mode == Mode::Empty {
                                rows.clear();
                            }
                            Ok(Snapshot::Ports(rows))
                        }
                    };
                    h.edit(|s, _| s.publish(src, epoch, rev, result));
                }
            },
            |h, serial| {
                h.edit(|s, t| s.ready(serial, t));
                drop(
                    h.wake
                        .wait_while(h.state.lock().unwrap(), |s| !s.leases[&serial].invalid)
                        .unwrap(),
                );
                Exit::Released
            },
        )
    });
    (
        e,
        Rig {
            h,
            plan,
            worker: Some(worker),
        },
    )
}
fn query(e: &Editor) -> Value {
    json!({"format":FORMAT,"base":base(&e.view().unwrap()),"inputs":[],"outputs":[]})
}
fn first(enabled: bool) {
    let mut doc = json!(RawConfig::default());
    doc["midi"]["enabled"] = json!(enabled);
    let (mut e, r) = cold(&folder(&doc));
    r.idle();
    let q = query(&e);
    let ports = call(&mut e, "midi/devices", &q, 200);
    assert_eq!(ports[0]["name"], "USB Pad");
    let uid = ports[0]["newId"].as_str().unwrap();
    let mut c = change(&e);
    c["config"]["midi"]["inputs"] = json!([{"id":uid,"name":"new","route":{"mode":"off"},"binding":{"kind":"auto","token":ports[0]["tokens"][uid]}}]);
    call(&mut e, "config/apply", &c, 200);
    assert_eq!(e.active.bindings.len(), 1);
    assert_eq!(e.manager.edit(|s, _| s.regs.len()), usize::from(enabled));
    r.connected(usize::from(enabled));
}
#[test]
fn r01_empty() {
    first(true)
}
#[test]
fn r02_legacy() {
    let (mut e, r) = cold(&folder(&example()));
    r.idle();
    let original = bytes(&e);
    let mut c = change(&e);
    select(&mut c, &search(&mut e), 0);
    call(&mut e, "config/validate", &c, 200);
    assert!(bytes(&e) == original);
    call(&mut e, "config/apply", &c, 200);
    r.connected(1);
    assert!(
        e.active.bindings[&id(2)] == Binding::Reselect
            && fs::read(backup(&e, &original)).unwrap() == original
    );
}
#[test]
fn r03_disabled() {
    first(false)
}
#[test]
fn r04_opposite() {
    let (mut e, r) = cold(&folder(&example()));
    r.idle();
    for n in [0, 2] {
        let mut c = change(&e);
        select(&mut c, &search(&mut e), n);
        call(&mut e, "config/apply", &c, 200);
        r.connected(if n == 0 { 1 } else { 2 });
    }
    assert_eq!(r.plan.lock().unwrap().starts[0], 2);
}
#[test]
fn r05_bluetooth() {
    let (mut e, r) = cold(&folder(&example()));
    for mode in [Mode::BluetoothDown, Mode::Missing, Mode::Ble] {
        r.mode(mode);
        let p = search(&mut e);
        if mode == Mode::Ble {
            assert_eq!(p[3]["binding"]["kind"], "auto");
            assert!(e.search.tokens.values().any(|(_, p)| p.key.ble()));
        } else {
            assert_eq!(p.as_array().unwrap().len(), 4);
            assert!(
                p[0]["warning"]
                    .as_str()
                    .unwrap()
                    .contains(if mode == Mode::Missing {
                        "識別"
                    } else {
                        "Bluetooth"
                    })
            );
            let mut c = change(&e);
            select(&mut c, &p, 0);
            call(&mut e, "config/validate", &c, 200);
        }
    }
}
#[test]
fn r06_release() {
    let (mut e, r) = cold(&folder(&example()));
    for n in 1..=2 {
        search(&mut e);
        assert_eq!(r.plan.lock().unwrap().starts, [n; 3]);
        assert!(e.manager.edit(|s, _| {
            s.leases.is_empty()
                && s.inventory
                    .lanes
                    .iter()
                    .all(|l| !l.running && !l.requested && l.stopped)
        }));
        assert_eq!(e.generation, 1);
    }
    r.browser();
    let mut c = change(&e);
    select(&mut c, &search(&mut e), 0);
    call(&mut e, "config/apply", &c, 200);
    let (s, _) =
        r.h.wake
            .wait_timeout_while(r.h.state.lock().unwrap(), Duration::from_secs(2), |s| {
                s.inventory.lane(Input).recovery != Recovery::Retryable
            })
            .unwrap();
    let stopped = s.inventory.lane(Input).recovery == Recovery::Retryable;
    drop(s);
    assert!(stopped);
    assert_eq!(search(&mut e)[0]["name"], "USB Pad");
    assert!(r.h.edit(
        |s, _| s.inventory.lane(Input).recovery == Recovery::Retryable && s.leases.is_empty()
    ));
}
#[test]
fn r07_recheck() {
    for (scan, code) in [(None, 200), (Some(3), 409), (Some(4), 409)] {
        let (mut e, r) = cold(&folder(&example()));
        r.plan.lock().unwrap().remove_at = scan;
        let old = bytes(&e);
        let mut c = change(&e);
        select(&mut c, &search(&mut e), 1);
        let reply = call(&mut e, "config/apply", &c, code);
        assert_eq!(bytes(&e) == old, scan == Some(3));
        if code == 200 {
            r.connected(1)
        } else {
            assert_eq!(reply["saved"], scan == Some(4));
            assert_eq!(e.generation, 1);
        }
    }
}
#[tokio::test]
async fn r08_timeout_and_stale() {
    use hyper::service::Service;
    use hyper_util::service::TowerToHyperService;
    let (mut e, r) = cold(&folder(&example()));
    let mut c = change(&e);
    select(&mut c, &search(&mut e), 0);
    let q = query(&e);
    r.mode(Mode::Stall);
    let editor = Arc::new(Mutex::new(e));
    let service = TowerToHyperService::new(routes(editor.clone()));
    let req = || {
        hyper::Request::post("/api/midi/devices")
            .body(axum::body::Body::from(q.to_string()))
            .unwrap()
    };
    let now = Instant::now();
    let first = service.call(req());
    let concurrent = async {
        let h = r.h.clone();
        tokio::task::spawn_blocking(move || {
            let (s, _) = h
                .wake
                .wait_timeout_while(h.state.lock().unwrap(), Duration::from_secs(1), |s| {
                    !s.inventory.lane(Input).requested
                })
                .unwrap();
            assert!(s.inventory.lane(Input).requested);
        })
        .await
        .unwrap();
        assert_eq!(service.call(req()).await.unwrap().status(), 409);
    };
    let (response, ()) = tokio::join!(first, concurrent);
    assert_eq!(response.unwrap().status(), 504);
    let mut e = editor.lock().unwrap();
    println!(
        "R08 controlled timeout {:?}, no tokens retained",
        now.elapsed()
    );
    assert!(e.search.tokens.is_empty());
    r.mode(Mode::Normal);
    let current = search(&mut e);
    call(&mut e, "config/apply", &c, 409);
    select(&mut c, &current, 0);
    e.manager
        .edit(|s, _| s.publish(Midi(Input), 2, 1, Ok(Snapshot::Ports(vec![]))));
    call(&mut e, "config/validate", &c, 200);
}
#[test]
fn r09_outcomes() {
    let (mut e, r) = cold(&folder(&example()));
    r.mode(Mode::Empty);
    assert_eq!(search(&mut e), json!([]));
    let q = query(&e);
    for (m, why) in [
        (Mode::Fail, "enumeration"),
        (Mode::Close, "unconfirmed"),
        (Mode::Close, "unconfirmed"),
    ] {
        r.mode(m);
        assert_eq!(call(&mut e, "midi/devices", &q, 503)["error"], why);
    }
    assert_eq!(r.plan.lock().unwrap().starts, [3; 3]);
}
#[test]
fn r10_coexist() {
    let (mut e, r) = cold(&folder(&example()));
    let mut c = change(&e);
    select(&mut c, &search(&mut e), 1);
    call(&mut e, "config/apply", &c, 200);
    r.connected(1);
    let stamp = e
        .manager
        .edit(|s, _| e.active_stamp(s, id(2), Input).unwrap());
    search(&mut e);
    assert!(e.manager.edit(|s, _| s.current(stamp)));
    drop(r);
    let (mut e, r) = cold(&e.folder);
    r.idle();
    assert_eq!(search(&mut e)[1]["binding"]["kind"], "manual");
}
#[test]
fn r11_no_implicit() {
    let (mut e, r) = cold(&folder(&example()));
    let c = change(&e);
    for path in ["config", "status", "config/validate"] {
        call(&mut e, path, &c, 200);
    }
    r.idle();
}
