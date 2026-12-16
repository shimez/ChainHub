use super::*;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

fn device(p: &Port) -> Device {
    Device {
        id: Uuid::new_v4(),
        name: p.name.clone(),
        binding: p.binding.clone(),
    }
}

#[tokio::test]
#[ignore = "requires explicit permission and a dedicated CH4B-A / CH4B-B loopback pair"]
async fn isolated_loopback() {
    use windows_sys::Win32::Media::{Audio::*, MM_MIM_DATA};
    static RECEIVED: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "system" fn peer(_: HMIDIIN, msg: u32, _: usize, data: usize, _: usize) {
        if msg == MM_MIM_DATA {
            RECEIVED.store(data & 0xffffff, SeqCst)
        }
    }
    let ports = win::Win.list();
    let find = |input, name: &str| {
        let mut it = ports
            .iter()
            .filter(|p| p.input == input && p.name == name && !p.manual());
        let p = it.next().expect("dedicated endpoint missing").clone();
        assert!(it.next().is_none());
        p
    };
    let m = Midi::new();
    let config = Settings {
        enabled: true,
        inputs: vec![device(&find(true, "CH4B-A"))],
        outputs: vec![device(&find(false, "CH4B-A"))],
        default_output_id: None,
    };
    m.apply(1, &config);
    until(|| connected(&m, 2)).await;
    let mut peer_in = std::ptr::null_mut();
    let mut peer_out = std::ptr::null_mut();
    let pi = find(true, "CH4B-B");
    let po = find(false, "CH4B-B");
    assert_eq!(win::Win.list(), ports);
    unsafe {
        assert_eq!(
            midiInOpen(
                &mut peer_in,
                pi.index,
                peer as *const () as usize,
                0,
                CALLBACK_FUNCTION
            ),
            0
        );
        assert_eq!(midiInStart(peer_in), 0);
        assert_eq!(midiOutOpen(&mut peer_out, po.index, 0, 0, 0), 0);
    }
    let last = || {
        m.state
            .lock()
            .unwrap()
            .jobs
            .iter()
            .find(|j| j.port.input)
            .and_then(|j| j.shared.lock().unwrap().last.map(|x| x.0))
    };
    assert_eq!(win::Win.list(), ports);
    assert_eq!(unsafe { midiOutShortMsg(peer_out, 0x4010bf) }, 0);
    until(|| last() == Some(0x4010bf)).await;
    {
        let s = m.state.lock().unwrap();
        let j = s.jobs.iter().find(|j| !j.port.input).unwrap();
        assert!(!j.enqueue(0, j.serial, 0x4110bf));
        assert!(!j.enqueue(1, j.serial + 1, 0x4110bf));
        assert!(j.enqueue(1, j.serial, 0x4110bf));
    }
    until(|| RECEIVED.load(SeqCst) == 0x4110bf).await;
    // Only the independent test sender uses a long buffer.
    let data = Box::into_raw(Box::new([0xf0u8, 0x7d, 1, 2, 0xf7]));
    let ptr = Box::into_raw(Box::new(MIDIHDR {
        lpData: data.cast(),
        dwBufferLength: 5,
        ..Default::default()
    }));
    let bytes = size_of::<MIDIHDR>() as u32;
    unsafe {
        assert_eq!(midiOutPrepareHeader(peer_out, ptr, bytes), 0);
        assert_eq!(midiOutLongMsg(peer_out, ptr, bytes), 0);
    }
    until(|| unsafe { midiOutUnprepareHeader(peer_out, ptr, bytes) == 0 }).await;
    unsafe {
        drop(Box::from_raw(ptr));
        drop(Box::from_raw(data));
        assert_eq!(midiOutShortMsg(peer_out, 0x4210bf), 0);
    }
    until(|| last() == Some(0x4210bf)).await;
    println!("before/after SysEx, independent receive: {}", m.snapshot());
    m.apply(2, &Settings::default());
    until(|| m.snapshot()["owners"] == 0).await;
    m.apply(3, &config);
    until(|| connected(&m, 2)).await;
    assert_eq!(unsafe { midiOutShortMsg(peer_out, 0x4310bf) }, 0);
    until(|| last() == Some(0x4310bf)).await;
    unsafe {
        assert_eq!(midiInStop(peer_in), 0);
        assert_eq!(midiInClose(peer_in), 0);
        assert_eq!(midiOutClose(peer_out), 0);
    }
    assert!(m.shutdown(Instant::now() + SECOND * 2).await);
}
fn port(index: u32, input: bool) -> Port {
    Port {
        index,
        input,
        name: "same name".into(),
        binding: Binding::Interface {
            path: format!("port-{index}"),
        },
    }
}
#[derive(Default)]
struct Fake {
    ports: Mutex<Vec<Port>>,
    state: Arc<Gates>,
}
#[derive(Default)]
struct Gates {
    key: AtomicUsize,
    occupied: AtomicBool,
    opens: AtomicUsize,
    holding: AtomicBool,
    sent: Mutex<Vec<(u32, u32)>>,
    stall: AtomicUsize,
    entered: AtomicUsize,
}
impl Gates {
    fn call(&self, step: usize) {
        if self.stall.load(SeqCst) != step {
            return;
        }
        self.entered.store(step, SeqCst);
        while self.stall.load(SeqCst) == step {
            thread::park_timeout(Duration::from_millis(2))
        }
    }
}
impl Driver for Fake {
    fn list(&self) -> Vec<Port> {
        self.ports.lock().unwrap().clone()
    }
    fn open(&self, p: &Port, key: usize) -> Result<Box<dyn Handle>, u32> {
        if self.state.occupied.load(SeqCst) {
            return Err(4);
        }
        self.state.opens.fetch_add(1, SeqCst);
        if p.input {
            self.state.key.store(key, SeqCst);
        }
        self.state.call(1);
        Ok(Box::new(Mock(p.index, self.state.clone())))
    }
}
struct Mock(u32, Arc<Gates>);
impl Handle for Mock {
    fn verify(&self, _: &Port) -> bool {
        true
    }
    fn start(&self) -> u32 {
        0
    }
    fn stop(&self) -> u32 {
        self.1.call(2);
        0
    }
    fn close(&self) -> u32 {
        self.1.call(3);
        0
    }
    fn send(&self, w: u32) -> u32 {
        self.1.sent.lock().unwrap().push((self.0, w));
        while self.0 == 0 && self.1.holding.load(SeqCst) {
            thread::park_timeout(Duration::from_millis(2))
        }
        0
    }
}
async fn until(mut ok: impl FnMut() -> bool) {
    tokio::time::timeout(SECOND * 5, async {
        while !ok() {
            tokio::time::sleep(Duration::from_millis(3)).await
        }
    })
    .await
    .expect("MIDI state did not converge")
}
fn connected(m: &Midi, n: usize) -> bool {
    let v = m.snapshot();
    let rows = v["devices"].as_array().unwrap();
    rows.len() == n && rows.iter().all(|v| v["state"] == "接続済み")
}
#[tokio::test]
async fn manual_requires_fresh_selection_and_old_callbacks_cannot_cross_apply() {
    let f = Arc::new(Fake::default());
    let p = Port {
        binding: Binding::Manual {},
        ..port(0, true)
    };
    f.ports.lock().unwrap().push(p.clone());
    let m = Midi::with(f.clone());
    let cfg = Settings {
        enabled: true,
        inputs: vec![device(&p)],
        ..Default::default()
    };
    let id = cfg.inputs[0].id;
    let token = m.devices().await.unwrap()[0].token;
    m.apply(1, &cfg);
    m.changed();
    assert!(m.connect(1, id, Some(token)).is_err());
    let idle = || {
        let s = m.state.lock().unwrap();
        !s.refresh && !s.scanning && s.jobs.is_empty()
    };
    until(idle).await;
    let token = m.devices().await.unwrap()[0].token;
    m.connect(1, id, Some(token)).unwrap();
    until(|| connected(&m, 1)).await;
    let old = f.state.key.load(SeqCst);
    for i in 0..257 {
        receive(old, 0x7f3090, i)
    }
    assert_eq!(m.snapshot()["devices"][0]["lost"], 1);
    m.apply(2, &cfg);
    until(idle).await;
    assert!(m.connect(1, id, Some(token)).is_err());
    assert!(m.connect(2, id, Some(token)).is_err());
    let token = m.devices().await.unwrap()[0].token;
    m.connect(2, id, Some(token)).unwrap();
    until(|| connected(&m, 1)).await;
    receive(old, 0x123490, 1);
    let key = f.state.key.load(SeqCst);
    for word in [0xf0, 0xf7, 0xf9, 0x8090, 0xf8, 0x4010b0] {
        receive(key, word, 2)
    }
    until(|| m.snapshot()["devices"][0]["ok"] == 2).await;
    assert_eq!(m.snapshot()["devices"][0]["unsupported"], 4);
    assert!(m.shutdown(Instant::now() + SECOND).await);
    receive(key, 0xf8, 3);
}

#[tokio::test]
async fn ambiguous_disconnected_occupied_and_renumbered() {
    let f = Arc::new(Fake::default());
    let m = Midi::with(f.clone());
    let p = port(1, true);
    let cfg = Settings {
        enabled: true,
        inputs: vec![device(&p)],
        ..Default::default()
    };
    *f.ports.lock().unwrap() = vec![
        p.clone(),
        Port {
            index: 2,
            ..p.clone()
        },
    ];
    m.apply(1, &cfg);
    until(|| m.snapshot()["devices"][0]["state"] == "候補が複数・再選択が必要").await;
    f.state.occupied.store(true, SeqCst);
    f.ports.lock().unwrap().pop();
    m.changed();
    until(|| m.snapshot().to_string().contains("占有中")).await;
    f.state.occupied.store(false, SeqCst);
    m.connect(1, cfg.inputs[0].id, None).unwrap();
    until(|| connected(&m, 1)).await;
    let old = f.state.key.load(SeqCst);
    *f.ports.lock().unwrap() = vec![port(0, true)];
    m.changed();
    until(|| m.snapshot()["owners"] == 0).await;
    f.ports.lock().unwrap().push(Port { index: 3, ..p });
    m.changed();
    until(|| connected(&m, 1)).await;
    assert_ne!(old, f.state.key.load(SeqCst));
    assert!(m.shutdown(Instant::now() + SECOND).await);
}

#[tokio::test]
async fn stalled_output_does_not_block_peer_or_duplicate_ownership() {
    let f = Arc::new(Fake::default());
    let m = Midi::with(f.clone());
    *f.ports.lock().unwrap() = vec![port(0, false), port(1, false)];
    let mut cfg = Settings {
        enabled: true,
        outputs: f.list().iter().map(device).collect(),
        ..Default::default()
    };
    m.apply(1, &cfg);
    until(|| connected(&m, 2)).await;
    f.state.holding.store(true, SeqCst);
    let send = |n: usize| {
        let s = m.state.lock().unwrap();
        let j = &s.jobs[n];
        j.enqueue(1, j.serial, 0x4010b0)
    };
    assert!(send(0));
    until(|| !f.state.sent.lock().unwrap().is_empty()).await;
    for _ in 0..256 {
        assert!(send(0))
    }
    assert!(!send(0));
    assert!(send(1));
    until(|| f.state.sent.lock().unwrap().len() == 2).await;
    m.state.lock().unwrap().jobs[0].service(Instant::now() + SECOND);
    assert!(!send(0));
    assert_eq!(m.snapshot()["isolated"], 1);
    cfg.outputs.truncate(1);
    for generation in 2..6 {
        cfg.outputs[0].id = Uuid::new_v4();
        m.apply(generation, &cfg);
        tokio::task::yield_now().await;
    }
    until(|| m.snapshot()["owners"] == 1).await;
    assert_eq!(f.state.opens.load(SeqCst), 2);
    f.state.holding.store(false, SeqCst);
    until(|| connected(&m, 1)).await;
    assert_eq!(f.state.opens.load(SeqCst), 3);
    assert_eq!(f.state.sent.lock().unwrap().len(), 2);
    assert!(m.shutdown(Instant::now() + SECOND).await);
}

#[tokio::test]
async fn stalled_open_stop_close_are_not_reported_as_released() {
    for step in 1..=3 {
        let f = Arc::new(Fake::default());
        let p = port(0, true);
        f.ports.lock().unwrap().push(p.clone());
        f.state.stall.store(step, SeqCst);
        let m = Midi::with(f.clone());
        m.apply(
            1,
            &Settings {
                enabled: true,
                inputs: vec![device(&p)],
                ..Default::default()
            },
        );
        if step != 1 {
            until(|| connected(&m, 1)).await;
            m.apply(2, &Settings::default());
        }
        until(|| f.state.entered.load(SeqCst) == step).await;
        m.state.lock().unwrap().jobs[0].service(Instant::now() + SECOND * 2);
        assert_eq!(m.snapshot()["isolated"], 1);
        assert!(!m.shutdown(Instant::now()).await);
        f.state.stall.store(0, SeqCst);
        assert!(m.shutdown(Instant::now() + SECOND).await);
    }
}
