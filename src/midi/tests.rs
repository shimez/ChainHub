use super::*;
mod pass;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

fn device(p: &Port) -> Device {
    Device {
        route: p.input.then_some(Route::Off {}),
        id: Uuid::new_v4(),
        name: p.name.clone(),
        binding: p.binding.clone(),
    }
}

fn simulated_input() -> (Arc<Midi>, Device, impl Fn(u32)) {
    let (m, d, _, g) = simulated_io();
    (m, d, move |word| g.input(word))
}

pub(crate) fn simulated_io() -> (Arc<Midi>, Device, Device, Arc<Gates>) {
    let driver = Arc::new(Fake::default());
    let p = port(0, true);
    let out = port(0, false);
    *driver.ports.lock().unwrap() = vec![p.clone(), out.clone()];
    (
        Midi::with(driver.clone()),
        device(&p),
        device(&out),
        driver.state.clone(),
    )
}

fn routes(cfg: &Settings, filters: Vec<(usize, Value, bool)>) -> Value {
    let mut raw = json!(chainhub::config::RawConfig::default());
    raw["midi"] = json!(cfg);
    let ids: Vec<_> = (0..=filters.iter().map(|f| f.0).max().unwrap())
        .map(|_| Uuid::new_v4())
        .collect();
    raw["chains"] = json!(
        ids.iter()
            .map(|id| json!({"id":id,"name":"target","retrigger":"ignore","actions":[]}))
            .collect::<Vec<_>>()
    );
    for (idx, mut filter, enabled) in filters {
        filter["mode"] = json!("midi");
        filter["input_id"] = json!(cfg.inputs[0].id);
        raw["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"enabled":enabled,"name":"test","chain_id":ids[idx],"match":filter}));
    }
    raw
}
fn prepare(raw: &Value) -> Option<Router> {
    let cfg = chainhub::config::ValidatedConfig::from_json(&raw.to_string()).unwrap();
    Router::prepare(&cfg).unwrap()
}
fn requests(m: &Midi, generation: u64) -> Vec<(chainhub::config::ChainId, Vec<i32>)> {
    let mut v = vec![];
    loop {
        match m.step(generation) {
            Step::Request(id, args, len) => v.push((id, args[..len].to_vec())),
            Step::Continue => (),
            Step::Idle => return v,
        }
    }
}
#[tokio::test]
async fn voice_filters_and_generation_cutover() {
    let (m, d, send) = simulated_input();
    let cfg = Settings {
        enabled: true,
        inputs: vec![d],
        ..Default::default()
    };
    let any = json!({"op":"any"});
    let mut filters = vec![];
    for (idx, (kind, fields)) in [
        ("note_on", "note velocity"),
        ("note_off", "note release_velocity"),
        ("control_change", "controller value"),
        ("program_change", "program"),
        ("pitch_bend", "bend"),
        ("poly_pressure", "note pressure"),
        ("channel_pressure", "pressure"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut f = json!({"channel":any,"message":kind});
        for k in fields.split_whitespace() {
            f[k] = any.clone()
        }
        filters.push((idx, f, true));
    }
    filters.push((7, filters[0].1.clone(), false));
    let raw = routes(&cfg, filters);
    m.publish(1, &cfg, prepare(&raw));
    until(|| connected(&m, 1)).await;
    let serial = m.snapshot()["devices"][0]["connection"].clone();
    let cases = [
        (0x7f0090, 0, vec![1, 0, 127]),
        (0x007f9f, 1, vec![16, 127, 0]),
        (0x0c3080, 1, vec![1, 48, 12]),
        (0x4001bf, 2, vec![16, 1, 64]),
        (0x7fc0, 3, vec![1, 127]),
        (0xe0, 4, vec![1, -8192]),
        (0x4000e0, 4, vec![1, 0]),
        (0x7f7fef, 4, vec![16, 8191]),
        (0x0302a1, 5, vec![2, 2, 3]),
        (0x09d2, 6, vec![3, 9]),
    ];
    for (word, _, _) in &cases {
        send(*word)
    }
    for w in [0xf8, 0x10f1, 0xf0] {
        send(w)
    }
    until(|| m.snapshot()["devices"][0]["unsupported"] == 1).await;
    let got = requests(&m, 1);
    assert_eq!(got.len(), cases.len());
    for ((id, args), (_, idx, expected)) in got.into_iter().zip(cases) {
        assert_eq!(json!(id), raw["chains"][idx]["id"]);
        assert_eq!(args, expected);
    }
    send(0x203090);
    until(|| m.snapshot()["devices"][0]["ok"] == 13).await;
    send(0x203090);
    m.pause();
    send(0x203090);
    let next = routes(
        &cfg,
        vec![(
            0,
            json!({"message":"note_on","channel":{"op":"exact","value":1},"note":{"op":"range","min":50,"max":52},"velocity":any}),
            true,
        )],
    );
    m.publish(2, &cfg, prepare(&next));
    assert_eq!(serial, m.snapshot()["devices"][0]["connection"]);
    assert!(requests(&m, 1).is_empty());
    for n in [48, 49, 50, 52, 53] {
        send(0x200090 | (n << 8))
    }
    send(0x203291);
    until(|| m.snapshot()["devices"][0]["ok"] == 19).await;
    assert_eq!(
        requests(&m, 2)
            .iter()
            .map(|(_, v)| v[1])
            .collect::<Vec<_>>(),
        [50, 52]
    );
    send(0x203290);
    until(|| m.snapshot()["devices"][0]["ok"] == 20).await;
    m.changed();
    m.apply(3, &Settings::default());
    assert!(requests(&m, 2).is_empty());
    assert!(m.shutdown(Instant::now() + SECOND).await);
}

#[tokio::test]
async fn fanout_is_bounded_and_loss_is_event_atomic() {
    let (m, mut d, out, g) = simulated_io();
    let send = |w| g.input(w);
    d.route = Some(Route::Full { output_id: out.id });
    let cfg = Settings {
        outputs: vec![out],
        enabled: true,
        inputs: vec![d],
        ..Default::default()
    };
    let mut filters = vec![];
    for i in 0..67 {
        for channel in [json!({"op":"any"}), json!({"op":"exact","value":1})] {
            filters.push((
                i,
                json!({"message":"program_change","channel":channel,"program":{"op":"any"}}),
                true,
            ))
        }
    }
    let raw = routes(&cfg, filters);
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    m.diagnostics(tx);
    m.publish(1, &cfg, prepare(&raw));
    until(|| connected(&m, 2)).await;
    for i in 0..CAP {
        send(0xc0 | ((i as u32 % 128) << 8))
    }
    until(|| m.snapshot()["trigger_peak"] == CAP).await;
    until(|| g.sent.lock().unwrap().len() == CAP).await;
    send(0x05c0);
    send(0x06c0);
    until(|| m.snapshot()["trigger_lost"] == 2).await;
    assert_eq!(m.snapshot()["roots_lost"], 134);
    until(|| g.sent.lock().unwrap().len() == CAP + 2).await;
    assert_eq!(m.snapshot()["devices"][0]["lost"], 0);
    assert!(rx.try_recv().unwrap().contains("roots=67"));
    assert!(rx.try_recv().is_err());
    let got = requests(&m, 1);
    assert_eq!(got.len(), CAP * 67);
    for (i, batch) in got.chunks(67).enumerate() {
        assert_eq!(
            batch
                .iter()
                .map(|x| x.0)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            67
        );
        assert!(batch.iter().all(|x| x.1 == [1, (i % 128) as i32]));
    }
    assert!(m.shutdown(Instant::now() + SECOND).await);
}

#[test]
fn normalized_midi_validation() {
    use chainhub::config::ValidatedConfig;
    let cfg = Settings {
        inputs: vec![device(&port(0, true))],
        ..Default::default()
    };
    let f = json!({"message":"note_on","channel":{"op":"range","min":1,"max":16},"note":{"op":"range","min":42,"max":42},"velocity":{"op":"range","min":1,"max":127}});
    let mut raw = routes(&cfg, vec![(0, f.clone(), true), (0, f, false)]);
    let valid = ValidatedConfig::from_json(&raw.to_string()).unwrap();
    let disk = valid.to_json().unwrap();
    let parsed: Value = serde_json::from_str(&disk).unwrap();
    assert_eq!(
        parsed["triggers"][0]["match"]["note"],
        json!({"op":"exact","value":42})
    );
    assert_eq!(
        parsed["triggers"][0]["match"]["velocity"],
        json!({"op":"any"})
    );
    assert!(
        ValidatedConfig::from_json(&disk.replacen("\"op\":", "\"op\":\"any\",\"op\":", 1)).is_err()
    );
    raw["triggers"][1]["match"] = parsed["triggers"][0]["match"].clone();
    raw["triggers"][1]["enabled"] = json!(true);
    assert_eq!(
        ValidatedConfig::from_json(&raw.to_string())
            .unwrap_err()
            .related_triggers
            .len(),
        2
    );
    raw["triggers"][1]["enabled"] = json!(false);
    for (field, value) in [
        ("channel", json!({"op":"exact","value":0})),
        ("note", json!({"op":"range","min":7,"max":6})),
        ("velocity", json!({"op":"exact","value":0})),
        ("velocity", json!({"op":"unknown"})),
        ("note", json!({"op":"exact","value":128})),
        ("note", json!({"op":"exact","value":1.1})),
        ("input_id", json!(Uuid::new_v4())),
        ("bend", json!({"op":"any"})),
        ("message", json!("sysex")),
    ] {
        let mut bad = raw.clone();
        bad["triggers"][1]["match"][field] = value;
        assert!(
            ValidatedConfig::from_json(&bad.to_string()).is_err(),
            "{field}"
        );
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
        endpoint: None,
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
pub(crate) struct Gates {
    keys: Mutex<HashMap<u32, usize>>,
    pub code: AtomicUsize,
    key: AtomicUsize,
    occupied: AtomicBool,
    opens: AtomicUsize,
    pub holding: AtomicBool,
    pub sent: Mutex<Vec<(u32, u32)>>,
    stall: AtomicUsize,
    entered: AtomicUsize,
}
impl Gates {
    pub fn input(&self, word: u32) {
        receive(self.key.load(SeqCst), word, 0)
    }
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
            self.state.keys.lock().unwrap().insert(p.index, key);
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
        self.1.code.load(SeqCst) as u32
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
    assert!(connected(&m, 1));
    assert_eq!(f.state.opens.load(SeqCst), 1);
    assert_eq!(m.snapshot()["devices"][0]["generation"], 2);
    assert!(m.connect(1, id, Some(token)).is_err());
    assert!(m.connect(2, id, Some(token)).is_err());
    m.changed();
    until(idle).await;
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
async fn manual_input_survives_apply_but_not_reassignment() {
    let f = Arc::new(Fake::default());
    let a = Port {
        binding: Binding::Manual {},
        ..port(0, true)
    };
    let b = port(1, true);
    let output = port(0, false);
    *f.ports.lock().unwrap() = vec![a.clone(), b.clone(), output.clone()];
    let m = Midi::with(f.clone());
    let mut cfg = Settings {
        enabled: true,
        inputs: vec![device(&a)],
        outputs: vec![device(&output)],
        default_output_id: None,
    };
    m.apply(1, &cfg);
    until(|| {
        let s = m.state.lock().unwrap();
        !s.refresh && !s.scanning && s.jobs.iter().any(Job::ready)
    })
    .await;
    let token = m.devices().await.unwrap()[0].token;
    m.connect(1, cfg.inputs[0].id, Some(token)).unwrap();
    until(|| connected(&m, 2)).await;
    let key = f.state.key.load(SeqCst);
    let serial = m.snapshot()["devices"][1]["connection"].as_u64().unwrap() as usize;
    let filter = json!({"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}});
    let next = prepare(&routes(&cfg, vec![(0, filter, true)]));
    // Leave one event queued at the boundary and race additional callbacks
    // against revocation. None may reach the new wildcard rule.
    receive(key, 0x01c0, 0);
    let sender = thread::spawn(move || {
        for _ in 0..256 {
            receive(key, 0x02c0, 1)
        }
    });
    m.pause();
    sender.join().unwrap();
    receive(key, 0x03c0, 2);
    m.publish(2, &cfg, next);
    receive(key, 0x04c0, 3);
    until(|| m.snapshot()["trigger_peak"] == 1).await;
    assert_eq!(
        requests(&m, 2).iter().map(|e| e.1[1]).collect::<Vec<_>>(),
        [4]
    );
    assert_eq!(f.state.opens.load(SeqCst), 2);
    {
        let s = m.state.lock().unwrap();
        let job = s.jobs.iter().find(|j| !j.port.input).unwrap();
        assert_eq!(job.serial, serial);
        assert!(!job.enqueue(1, serial, 0x4010b0));
        assert!(job.enqueue(2, serial, 0x4010b0));
    }
    until(|| m.snapshot()["devices"][1]["ok"] == 1).await;
    receive(key, 0x05c0, 4);
    until(|| m.snapshot()["devices"][0]["ok"] == 2).await;
    m.changed();
    assert!(requests(&m, 2).is_empty());
    cfg.inputs[0].binding = b.binding;
    m.apply(3, &cfg);
    until(|| connected(&m, 2)).await;
    assert_ne!(key, f.state.key.load(SeqCst));
    assert_eq!(m.snapshot()["devices"][1]["connection"], serial);
    cfg.inputs.clear();
    m.apply(4, &cfg);
    until(|| m.snapshot()["owners"] == 1).await;
    assert_eq!(m.snapshot()["devices"][0]["connection"], serial);
    cfg.enabled = false;
    m.apply(5, &cfg);
    until(|| m.snapshot()["owners"] == 0).await;
    assert!(m.shutdown(Instant::now() + SECOND).await);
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
async fn receipts_do_not_survive_reuse_disconnect_or_stall() {
    let (m, _, out, g) = simulated_io();
    let cfg = Settings {
        enabled: true,
        outputs: vec![out.clone()],
        ..Default::default()
    };
    let send = |generation, id| {
        m.submit(
            Request {
                generation,
                id,
                output: out.id,
                root: Uuid::nil(),
                execution: 1,
            },
            0x123490,
        )
    };
    m.apply(1, &cfg);
    until(|| connected(&m, 1)).await;
    let first = send(1, 1).unwrap();
    until(|| first.result() == Some(Outcome::Success)).await;
    m.apply(2, &cfg);
    assert!(!m.current(&first));
    assert!(send(1, 2).is_err());
    let second = send(2, 2).unwrap();
    assert_eq!(first.connection(), second.connection());
    until(|| second.result() == Some(Outcome::Success)).await;
    g.holding.store(true, SeqCst);
    let active = send(2, 3).unwrap();
    until(|| g.sent.lock().unwrap().len() == 3).await;
    let queued = send(2, 4).unwrap();
    let stopped = send(2, 5).unwrap();
    for id in 6..260 {
        send(2, id).unwrap();
    }
    assert!(send(2, 260).is_err());
    assert_eq!(stopped.cancel(), Outcome::Cancelled);
    let replacement = send(2, 261).unwrap();
    assert_eq!(active.cancel(), Outcome::Unknown);
    {
        let s = m.state.lock().unwrap();
        let j = &s.jobs[0];
        let limit = j.service(Instant::now()).unwrap();
        // The API watchdog survives root cancellation.
        j.service(limit - Duration::from_nanos(1));
        assert!(j.live());
        j.service(limit);
        assert!(!j.live());
    }
    assert_eq!(queued.result(), Some(Outcome::Disconnected));
    assert_eq!(replacement.result(), Some(Outcome::Disconnected));
    assert!(!m.current(&second));
    assert!(send(2, 6).is_err());
    g.holding.store(false, SeqCst);
    until(|| connected(&m, 1)).await;
    assert_eq!(active.result(), Some(Outcome::Unknown));
    assert_eq!(g.sent.lock().unwrap().len(), 3);
    let last = send(2, 7).unwrap();
    assert_ne!(last.connection(), active.connection());
    until(|| last.result() == Some(Outcome::Success)).await;
    assert!(!m.current(&second));
    g.holding.store(true, SeqCst);
    let in_flight = send(2, 262).unwrap();
    until(|| g.sent.lock().unwrap().len() == 5).await;
    let waiting = send(2, 263).unwrap();
    m.apply(
        3,
        &Settings {
            enabled: true,
            outputs: vec![Device {
                binding: Binding::Manual {},
                ..out.clone()
            }],
            ..Default::default()
        },
    );
    assert!(send(3, 8).is_err());
    assert_eq!(in_flight.result(), Some(Outcome::Unknown));
    assert_eq!(waiting.result(), Some(Outcome::Disconnected));
    g.holding.store(false, SeqCst);
    assert!(m.shutdown(Instant::now() + SECOND).await);
    assert_eq!(g.sent.lock().unwrap().len(), 5);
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
