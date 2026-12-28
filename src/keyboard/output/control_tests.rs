use super::{driver::*, *};
use KeyAction::*;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Default)]
pub(crate) struct Model {
    pub panic_next: bool,
    pub events: Vec<(Code, bool)>,
    pub held: Vec<u8>,
    reject: Option<Code>,
    pub fail_up: bool,
    stuck: bool,
    inaccessible: bool,
    change: bool,
    interrupt: bool,
    stall: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
}
struct Fake(Arc<Mutex<Model>>);
fn vk(c: Code) -> u8 {
    if let Some(i) = MODIFIERS.iter().position(|k| *k == c) {
        return [162, 160, 164, 91, 163, 161, 165, 92][i];
    }
    match c {
        Code::Scan(s, _) | Code::Virtual(s, _) => s,
    }
}
impl Device for Fake {
    fn delay(&self, _: u64) {}
    fn available(&self) -> bool {
        !self.0.lock().unwrap().inaccessible
    }
    fn focus(&self) -> Option<Focus> {
        let x = self.0.lock().unwrap();
        Some(Focus((x.change && !x.events.is_empty()) as usize, 1, 1, 1))
    }
    fn resolve(&self, c: Code, _: Focus) -> Option<Button> {
        Some(Button {
            code: c,
            vk: vk(c),
            alternate: 0,
        })
    }
    fn pressed(&self, v: u8) -> bool {
        self.0.lock().unwrap().held.contains(&v)
    }
    fn send(&mut self, c: Code, up: bool) -> bool {
        let mut x = self.0.lock().unwrap();
        if std::mem::take(&mut x.panic_next) {
            drop(x);
            panic!("controlled keyboard device failure")
        }
        x.events.push((c, up));
        if up && x.fail_up || !up && x.reject == Some(c) {
            return false;
        }
        if up {
            if !x.stuck {
                x.held.retain(|&v| v != vk(c))
            }
        } else {
            x.held.push(vk(c))
        }
        if x.interrupt {
            x.held.push(164)
        }
        if let Some((enter, wait)) = x.stall.take() {
            drop(x);
            enter.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        true
    }
}
pub(crate) fn fake(
    g: u64,
    wake: Arc<tokio::sync::Notify>,
    watch: Arc<Watch>,
) -> (Output, Arc<Mutex<Model>>) {
    let m = Arc::new(Mutex::new(Model::default()));
    (
        Output::spawn(
            Default::default(),
            g,
            wake,
            Driver::new(Fake(m.clone()), watch),
        )
        .unwrap(),
        m,
    )
}
fn rig() -> (Output, Arc<Mutex<Model>>) {
    fake(1, Arc::default(), Arc::default())
}
fn root(serial: u64) -> Owner {
    Owner {
        generation: 1,
        serial,
    }
}
fn wait(r: Receipt) -> Result<Outcome> {
    r.recv_timeout(Duration::from_secs(2)).unwrap()
}
fn run(o: &Output, s: u64, a: KeyAction) -> Result<Outcome> {
    wait(o.submit(root(s), a, None)?.1)
}
#[test]
fn interruption_focus_and_partial_recovery() {
    for i in 0..3 {
        let (mut o, m) = rig();
        {
            let mut x = m.lock().unwrap();
            match i {
                0 => x.change = true,
                1 => x.interrupt = true,
                _ => x.reject = key(4),
            }
        }
        assert_eq!(
            run(&o, 1, Down(4, 1)),
            Err(if i == 2 {
                Error::Rejected
            } else {
                Error::Conflict
            })
        );
        let x = m.lock().unwrap();
        assert!(!x.held.contains(&162));
        assert_eq!(x.events.len(), if i == 2 { 3 } else { 2 });
        assert_eq!(x.events.last(), Some(&(MODIFIERS[0], true)));
        drop(x);
        assert!(o.shutdown(Instant::now() + Duration::from_secs(1)));
    }
}
#[test]
fn shared_survives_rejection_and_duplicate() {
    let (o, m) = rig();
    run(&o, 1, Down(4, 1)).unwrap();
    run(&o, 2, Down(4, 1)).unwrap();
    assert!(o.finish(root(1), false).is_none());
    m.lock().unwrap().reject = key(5);
    assert_eq!(run(&o, 3, Down(5, 1)), Err(Error::Rejected));
    assert_eq!(m.lock().unwrap().events.len(), 3);
    assert_eq!(run(&o, 4, Tap(4, 1, 3)), Ok(Outcome::Busy));
    run(&o, 4, Up(4)).unwrap();
    run(&o, 4, Up(4)).unwrap();
    assert_eq!(m.lock().unwrap().events.len(), 5);
}
#[test]
fn unconfirmed_retry_and_no_blind_up() {
    for mode in 0..3 {
        let (o, m) = rig();
        run(&o, 1, Down(4, 0)).unwrap();
        {
            let mut x = m.lock().unwrap();
            match mode {
                0 => x.fail_up = true,
                1 => x.stuck = true,
                _ => {
                    x.inaccessible = true;
                    x.held.clear()
                }
            }
        }
        assert_eq!(run(&o, 2, Up(4)), Err(Error::Unconfirmed));
        assert_eq!(m.lock().unwrap().events.len(), [4, 2, 1][mode]);
        assert!(o.fault() && !o.pause_idle());
        assert!(matches!(
            o.submit(root(3), Down(5, 0), None),
            Err(Error::Closed)
        ));
        {
            let mut x = m.lock().unwrap();
            x.inaccessible = false;
            x.held.clear();
            x.fail_up = false
        }
        wait(o.clear(true).unwrap()).unwrap();
        o.resume();
        assert_eq!(m.lock().unwrap().events.len(), [4, 2, 1][mode]);
    }
}
#[test]
fn monitor_emergency_release_is_private_and_terminal() {
    let admission = crate::inputs::Admission::default();
    let h = admission.history();
    h.monitor_for_test(crate::inputs::history::Direction::Both, true);
    let m = Arc::new(Mutex::new(Model::default()));
    let o = Output::spawn(
        admission.clone(),
        1,
        Arc::default(),
        Driver::new(Fake(m.clone()), Arc::default()),
    )
    .unwrap();
    run(&o, 1, Down(4, 0)).unwrap();
    wait(o.emergency().unwrap()).unwrap();
    assert!(m.lock().unwrap().held.is_empty());
    let p = h.read_test(false);
    assert_eq!(p["rows"].as_array().unwrap().len(), 1);
    assert_eq!(p["rows"][0]["operation"], "emergency_release");
    let copied: serde_json::Value =
        serde_json::from_str(h.read_test(true)["text"].as_str().unwrap()).unwrap();
    assert_eq!(copied[0]["operation"], "emergency_release");
    assert!(copied[0].get("key").is_none());
}
#[test]
fn stalled_queue_cut_and_late_down() {
    let (o, m) = rig();
    let (tx, rx) = mpsc::channel();
    let (release, waiter) = mpsc::channel();
    m.lock().unwrap().stall = Some((tx, waiter));
    let first = o.submit(root(1), Down(4, 1), None).unwrap().1;
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(!o.pause_idle());
    let batch: Vec<_> = (2..34)
        .map(|s| o.submit(root(s), Down(5, 0), None).unwrap().1)
        .collect();
    assert!(matches!(
        o.submit(root(34), Down(5, 0), None),
        Err(Error::QueueFull)
    ));
    let full: Vec<_> = (0..32).map(|_| o.clear(false).unwrap()).collect();
    assert!(matches!(o.clear(false), Err(Error::QueueFull)));
    let emergency = o.emergency().unwrap();
    let clear = o.clear(true).unwrap();
    release.send(()).unwrap();
    wait(clear).unwrap();
    wait(emergency).unwrap();
    for reply in full {
        wait(reply).unwrap();
    }
    for reply in batch.into_iter().chain([first]) {
        assert_eq!(wait(reply), Ok(Outcome::Released))
    }
    assert_eq!(
        m.lock().unwrap().events,
        [(MODIFIERS[0], false), (MODIFIERS[0], true)]
    );
    o.resume();
    assert!(o.pause_idle());
    assert_eq!(run(&o, 1, Down(4, 0)), Err(Error::Closed));
}
#[test]
fn tap_release_all_and_expiry() {
    let (o, m) = rig();
    let tap = o.submit(root(1), Tap(4, 1, 86400000), None).unwrap().1;
    run(&o, 2, Down(5, 1)).unwrap();
    wait(o.finish(root(2), true).unwrap()).unwrap();
    o.expire();
    run(&o, 3, Consumer(233)).unwrap();
    assert_eq!(m.lock().unwrap().held, [162, 30]);
    run(&o, 4, ReleaseAll).unwrap();
    assert_eq!(wait(tap), Ok(Outcome::Released));
    run(&o, 5, Tap(4, 0, 1)).unwrap();
    run(&o, 6, Down(4, 0)).unwrap();
    wait(o.finish(root(6), true).unwrap()).unwrap();
    assert!(m.lock().unwrap().held.is_empty())
}

#[test]
fn all_input_pairs() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let mut count = 0;
    for c in (0..=255)
        .filter_map(key)
        .chain((0..=255).filter_map(consumer))
        .chain(MODIFIERS)
    {
        let (vk, scan, flags) = match c {
            Code::Scan(s, e) => (0, s as u16, KEYEVENTF_SCANCODE | u32::from(e)),
            Code::Virtual(v, e) => (v as u16, 0, u32::from(e)),
        };
        for up in [false, true] {
            let event = input(c, up);
            assert_eq!(event.r#type, INPUT_KEYBOARD);
            let k = unsafe { event.Anonymous.ki };
            assert_eq!(
                (k.wVk, k.wScan, k.dwFlags),
                (vk, scan, flags | if up { KEYEVENTF_KEYUP } else { 0 })
            );
            assert_ne!(k.dwExtraInfo, 0);
            assert_eq!(k.dwExtraInfo, tag());
        }
        count += 1;
    }
    assert_eq!(count, 117);
}

#[test]
fn watchdog_and_external_overlap() {
    let watch = Arc::default();
    let (o, m) = fake(1, Arc::default(), Arc::clone(&watch));
    run(&o, 1, Down(4, 1)).unwrap();
    watch.observe(30, true);
    assert_eq!(run(&o, 2, Up(4)), Err(Error::Unconfirmed));
    assert_eq!(m.lock().unwrap().held, [30]);
    watch.observe(30, false);
    m.lock().unwrap().held.clear();
    wait(o.clear(true).unwrap()).unwrap();
    o.resume();
    let (tx, rx) = mpsc::channel();
    let (release, waiter) = mpsc::channel();
    m.lock().unwrap().stall = Some((tx, waiter));
    let pending = o.submit(root(3), Down(5, 1), None).unwrap().1;
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    o.check_timeout(o.deadline().unwrap());
    assert!(o.fault());
    assert_eq!(run(&o, 4, Down(6, 0)), Err(Error::Closed));
    release.send(()).unwrap();
    assert_eq!(wait(pending), Err(Error::Stale));
    assert!(m.lock().unwrap().held.is_empty());
}

#[test]
fn focus_change_recovers_and_mask_update_releases_main_first() {
    let (o, m) = rig();
    run(&o, 1, Down(4, 1)).unwrap();
    run(&o, 2, Down(4, 16)).unwrap();
    m.lock().unwrap().change = true;
    assert_eq!(run(&o, 3, Down(5, 0)), Err(Error::Conflict));
    let x = m.lock().unwrap();
    assert_eq!(
        &x.events[4..],
        [(key(4).unwrap(), true), (MODIFIERS[4], true)]
    );
    assert!(x.held.is_empty());
}

#[test]
fn expiry_serializes_with_transfer_and_completion() {
    for finish_first in [true, false] {
        let (o, m) = rig();
        let old = o.submit(root(1), Down(4, 1), None).unwrap();
        wait(old.1).unwrap();
        if finish_first {
            wait(o.finish(root(1), true).unwrap()).unwrap();
        }
        run(&o, 2, Down(4, 1)).unwrap();
        o.expire();
        assert!(o.finish(root(1), true).is_none());
        wait(o.submit(root(1), Up(4), Some(old.0)).unwrap().1).unwrap();
        assert_eq!(m.lock().unwrap().events.len(), 2);
        wait(o.finish(root(2), true).unwrap()).unwrap();
        assert!(m.lock().unwrap().held.is_empty());
    }
}

#[test]
fn each_down_failure_only_releases_accepted_prefix() {
    for (i, rejected) in MODIFIERS.into_iter().chain(key(4)).enumerate() {
        let (o, m) = rig();
        m.lock().unwrap().reject = Some(rejected);
        assert_eq!(run(&o, 1, Down(4, 255)), Err(Error::Rejected));
        let x = m.lock().unwrap();
        assert_eq!(x.events.len(), i * 2 + 1);
        assert!(x.held.is_empty());
        assert!(!x.events.contains(&(rejected, true)));
    }
}
