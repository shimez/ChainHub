//! Opt-in interactive test. The test driver requires the receiver to stay foreground.
use super::*;
use chainhub::config::{Action, Chain, Trigger, key_output::KeyAction::*};
use std::{net::UdpSocket, thread};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::GetForegroundWindow,
};

fn scenario() -> ValidatedConfig {
    let mut raw = fixture(&[], json!([])).config().clone();
    raw.keyboard_output.enabled = true;
    let mut second = json!(raw);
    second["triggers"][0]["id"] = json!(Uuid::new_v4());
    second["triggers"][0]["match"]["key"] = json!("F13");
    raw.triggers.push(
        ValidatedConfig::from_json(&second.to_string())
            .unwrap()
            .config()
            .triggers[0]
            .clone(),
    );
    let mut child = Chain::new("child".into());
    child.actions = vec![
        Action::Keyboard(Tap(14, 0, 24)),
        Action::Keyboard(Tap(104, 0, 24)),
    ];
    let main = raw.chains[0].id();
    raw.chains[0].actions = vec![
        Action::Loop {
            count: chainhub::value::ValueSource::Fixed {
                value: chainhub::value::Value::Int32(2),
            },
            actions: vec![Action::CallChain {
                chain_id: child.id(),
            }],
        },
        Action::Keyboard(Down(4, 1)),
    ];
    if std::env::var("CHAINHUB_TEST_AUDIO").as_deref() == Ok("yes") {
        raw.chains[0]
            .actions
            .insert(0, Action::Keyboard(Consumer(234)));
    }
    raw.chains.push(child);
    raw.triggers
        .push(Trigger::new("osc".into(), "/c".into(), main));
    raw.validate().unwrap()
}

#[test]
fn receiver_configuration() {
    assert_eq!(scenario().config().triggers.len(), 3);
}

struct Cleanup(Arc<Keyboard>);
impl Drop for Cleanup {
    fn drop(&mut self) {
        self.0.close();
        self.0
            .retire_output(Instant::now() + Duration::from_secs(2));
    }
}

#[tokio::test]
#[ignore = "requires the dedicated foreground receiver and an operator"]
async fn interactive_output() {
    let target: usize = std::env::var("CHAINHUB_TEST_RECEIVER")
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(target, 0);
    assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut log = Log::open(dir, |_| {}).unwrap();
    let cfg = scenario();
    let k = Keyboard::new();
    let _cleanup = Cleanup(k.clone());
    k.live.store(true, SeqCst);
    let mut rx = k.receiver();
    k.prepare(&cfg, 0).unwrap();
    k.publish(0);
    let start = Instant::now();
    let pause = || {
        assert!(start.elapsed() < Duration::from_secs(90));
        thread::sleep(Duration::from_millis(2));
    };
    while k.gate.epoch.load(SeqCst) & 1 == 0
        || k.gate.output.lock().unwrap().as_ref().unwrap().paused()
    {
        assert!(start.elapsed() < Duration::from_secs(3));
        pause()
    }
    let mut e = Engine::new(&cfg);
    e.keyboard = Some(k.clone());
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    socket
        .send_to(b"/c\0\0,\0\0\0", socket.local_addr().unwrap())
        .unwrap();
    let mut b = [0; 64];
    let size = socket.recv(&mut b).unwrap();
    crate::core::dispatch_test_datagram(&cfg, &mut e, &mut log, &b[..size]);
    assert_eq!(e.active_count(), 1);
    let sent = Instant::now();
    while e.active_count() != 0 {
        k.service_output();
        e.poll_keys(&mut log);
        if e.has_ready() {
            e.step(Instant::now(), || false, |_, _| unreachable!(), &mut log)
        } else {
            pause()
        }
        assert!(sent.elapsed() < Duration::from_secs(3));
    }
    println!(
        "OSC -> Loop/Call -> K,F13 x2 -> Ctrl+A elapsed_us={}",
        sent.elapsed().as_micros()
    );
    assert!(unsafe { GetAsyncKeyState(162) } < 0 && unsafe { GetAsyncKeyState(65) } < 0);
    assert!(rx.try_recv().is_err());
    assert!(k.begin(0).is_none());
    let reset = k.stop_keys().unwrap();
    while k.reset_deadline().is_some() {
        k.service_output();
        pause()
    }
    reset.recv().unwrap().unwrap();
    assert!(rx.try_recv().is_err());
    for v in [162, 65, 75, 124] {
        assert!(unsafe { GetAsyncKeyState(v) } >= 0)
    }
    println!("self tickets=0; capture refused; Ctrl+A released; sync complete");
    fs::write("physical.ready", b"ready").unwrap();
    for i in [0, 0, 1] {
        let ticket = loop {
            if let Ok(t) = rx.try_recv() {
                break t;
            }
            pause()
        };
        assert_eq!(ticket.index, i);
        println!("external trigger matched row={i}");
    }
    assert!(k.shutdown(Instant::now() + Duration::from_secs(2)).await);
    assert!(log.finish(Duration::from_secs(2)));
    println!("worker exit confirmed");
}
