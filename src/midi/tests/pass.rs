use super::*;

#[tokio::test]
async fn original_bytes_and_notification_boundaries() {
    use windows_sys::Win32::Media::*;
    let (m, mut d, o, g) = simulated_io();
    let output_id = o.id;
    d.route = Some(Route::Full { output_id });
    let mut cfg = Settings {
        enabled: true,
        inputs: vec![d],
        outputs: vec![o],
        ..Default::default()
    };
    let filters = || {
        vec![
            (
                0,
                json!({"message":"note_off","channel":{"op":"any"},"note":{"op":"any"},"release_velocity":{"op":"any"}}),
                true,
            ),
            (
                1,
                json!({"message":"note_on","channel":{"op":"any"},"note":{"op":"any"},"velocity":{"op":"any"}}),
                false,
            ),
        ]
    };
    m.publish(1, &cfg, prepare(&routes(&cfg, filters())));
    until(|| connected(&m, 2)).await;
    let key = g.key.load(SeqCst);
    let notify = |msg, w| win::notification(msg, key, w, 0);
    let mut expected = vec![];
    for status in 0x80..=0xef {
        let short = matches!(status, 0xc0..=0xdf);
        let w = status | 0x3c00 | if short { 0 } else { 0x400000 };
        notify(MM_MIM_DATA, w | if short { 0xffff0000 } else { 0xff000000 });
        expected.push((0, w));
    }
    for w in [
        0x3c90, 0x01f1, 0x7f01f2, 0x10f3, 0xf6, 0xfa, 0xfb, 0xfc, 0xfe, 0xff,
    ] {
        g.input(w);
        expected.push((0, w));
    }
    for i in 120..=127 {
        let w = 0xb0 | (i << 8);
        g.input(w);
        expected.push((0, w));
    }
    for w in [0xf4, 0xf5, 0xf9, 0xfd, 0x40, 0x80c0, 0x801090, 0xf0] {
        g.input(w)
    }
    notify(MM_MIM_LONGDATA, 0);
    notify(MM_MIM_MOREDATA, 0xfffffff8);
    notify(MM_MIM_LONGERROR, 0);
    notify(MM_MIM_ERROR, 0x7f3090);
    for w in [0xf7, 0x7f3090] {
        g.input(w)
    }
    expected.extend([(0, 0xf8), (0, 0x7f3090)]);
    until(|| m.snapshot()["devices"][0]["thru"]["sent"] == expected.len()).await;
    let before = m.snapshot();
    let input = &before["devices"][0];
    assert_eq!(input["sysex"], 3);
    assert_eq!(input["undefined"], 4);
    assert_eq!(input["invalid"], 3);
    assert_eq!(input["driver_errors"], 2);
    assert_eq!(*g.sent.lock().unwrap(), expected);
    assert_eq!(requests(&m, 1).len(), 17);
    cfg.inputs[0].route = Some(Route::Filtered { output_id });
    m.pause();
    m.publish(2, &cfg, prepare(&routes(&cfg, filters())));
    for i in 0..2 {
        assert_eq!(
            before["devices"][i]["connection"],
            m.snapshot()["devices"][i]["connection"]
        );
    }
    for w in [0x3c90, 0x403c80, 0x7f3c90, 0xf8] {
        g.input(w)
    }
    expected.extend([(0, 0x7f3c90), (0, 0xf8)]);
    until(|| m.snapshot()["devices"][0]["thru"]["sent"] == expected.len()).await;
    assert_eq!(requests(&m, 2).len(), 2);
    assert_eq!(m.snapshot()["devices"][0]["thru"]["suppressed"], 2);
    g.code.store(1, SeqCst);
    g.input(0xf6);
    until(|| m.snapshot()["devices"][0]["thru"]["failed"] == 1).await;
    expected.push((0, 0xf6));
    assert!(m.shutdown(Instant::now() + SECOND).await);
    assert_eq!(*g.sent.lock().unwrap(), expected);
}

fn fixture() -> (Arc<Midi>, Arc<Fake>, Settings) {
    let f = Arc::new(Fake::default());
    let ports = vec![port(0, true), port(1, true), port(0, false), port(1, false)];
    let mut cfg = Settings {
        enabled: true,
        inputs: ports[..2].iter().map(device).collect(),
        outputs: ports[2..].iter().map(device).collect(),
        ..Default::default()
    };
    for d in &mut cfg.inputs {
        d.route = Some(Route::Full {
            output_id: cfg.outputs[0].id,
        });
    }
    *f.ports.lock().unwrap() = ports;
    (Midi::with(f.clone()), f, cfg)
}
#[tokio::test]
async fn merged_fifo_admission_cancel_and_cutover() {
    let (m, f, cfg) = fixture();
    let g = &f.state;
    let (tx, mut logs) = tokio::sync::mpsc::channel(8);
    m.diagnostics(tx);
    m.apply(1, &cfg);
    until(|| connected(&m, 4)).await;
    let send = |i, w| receive(g.keys.lock().unwrap()[&i], w, 0);
    let action = |id| {
        m.submit(
            Request {
                root: Uuid::nil(),
                execution: 1,
                id,
                output: cfg.outputs[0].id,
                generation: 1,
            },
            0x7fc0,
        )
    };
    g.holding.store(true, SeqCst);
    send(0, 0xfa);
    until(|| g.sent.lock().unwrap().len() == 1).await;
    send(1, 0x01c1);
    // The historical peak already includes the in-flight FA. Synchronize
    // with processing of the second input under the ledger lock.
    until(|| m.snapshot()["devices"][1]["ok"] == 1).await;
    let a = action(1).unwrap();
    let b = action(2).unwrap();
    for n in 0..253 {
        send(0, 0xb0 | (n << 8 & 0x7f00) | ((n >> 7) << 16));
    }
    until(|| m.snapshot()["devices"][2]["peak"] == CAP).await;
    assert!(action(3).is_err());
    send(1, 0xfb);
    send(1, 0xfc);
    until(|| m.snapshot()["devices"][1]["thru"]["full"] == 2).await;
    assert_eq!(m.snapshot()["action_rejected"], 1);
    assert_eq!(b.cancel(), Outcome::Cancelled);
    send(1, 0x02c1);
    until(|| m.snapshot()["devices"][1]["ok"] == 4).await;
    g.holding.store(false, SeqCst);
    until(|| m.snapshot()["devices"][2]["ok"] == CAP + 1).await;
    assert_eq!(a.result(), Some(Outcome::Success));
    let mut expected = vec![(0, 0xfa), (0, 0x01c1), (0, 0x7fc0)];
    expected.extend((0..253).map(|n| (0, 0xb0 | (n % 128) << 8 | (n / 128) << 16)));
    expected.push((0, 0x02c1));
    assert_eq!(*g.sent.lock().unwrap(), expected);
    assert!(logs.try_recv().unwrap().contains("action rejected=1"));
    assert!(logs.try_recv().unwrap().contains("pass through lost="));
    assert!(logs.try_recv().is_err());
    g.holding.store(true, SeqCst);
    send(0, 0xf8);
    until(|| g.sent.lock().unwrap().len() == CAP + 2).await;
    send(1, 0xff);
    until(|| m.snapshot()["devices"][1]["ok"] == 5).await;
    let mut next = cfg.clone();
    next.inputs[1].route = Some(Route::Full {
        output_id: cfg.outputs[1].id,
    });
    m.apply(2, &next);
    assert_eq!(m.snapshot()["devices"][1]["thru"]["stale"], 1);
    send(1, 0xf6);
    until(|| g.sent.lock().unwrap().len() == CAP + 3).await;
    g.holding.store(false, SeqCst);
    assert!(m.shutdown(Instant::now() + SECOND).await);
    expected.extend([(0, 0xf8), (1, 0xf6)]);
    assert_eq!(*g.sent.lock().unwrap(), expected);
}

#[tokio::test]
async fn input_disconnect_revokes_only_its_waiting_transfers() {
    let (m, f, cfg) = fixture();
    let g = &f.state;
    m.apply(1, &cfg);
    until(|| connected(&m, 4)).await;
    let keys = g.keys.lock().unwrap().clone();
    g.holding.store(true, SeqCst);
    receive(keys[&0], 0xfa, 0);
    until(|| g.sent.lock().unwrap().len() == 1).await;
    receive(keys[&0], 0xfc, 0);
    receive(keys[&1], 0x02c1, 0);
    until(|| m.snapshot()["devices"][2]["peak"] == 2).await;
    let action = m
        .submit(
            Request {
                root: Uuid::nil(),
                execution: 1,
                id: 1,
                generation: 1,
                output: cfg.outputs[0].id,
            },
            0x03c2,
        )
        .unwrap();
    f.ports.lock().unwrap().remove(0);
    m.changed();
    until(|| m.snapshot()["devices"][0]["thru"]["stale"] == 1).await;
    receive(keys[&0], 0xff, 0);
    g.holding.store(false, SeqCst);
    until(|| action.result() == Some(Outcome::Success)).await;
    assert!(m.shutdown(Instant::now() + SECOND).await);
    assert_eq!(
        *g.sent.lock().unwrap(),
        [(0, 0xfa), (0, 0x02c1), (0, 0x03c2)]
    );
}

#[tokio::test]
async fn stalled_thru_does_not_capture_other_output() {
    let (m, f, mut cfg) = fixture();
    let g = &f.state;
    cfg.inputs[1].route = Some(Route::Full {
        output_id: cfg.outputs[1].id,
    });
    m.apply(1, &cfg);
    until(|| connected(&m, 4)).await;
    let send = |i, w| receive(g.keys.lock().unwrap()[&i], w, 0);
    g.holding.store(true, SeqCst);
    send(0, 0xfa);
    until(|| g.sent.lock().unwrap().len() == 1).await;
    send(0, 0xfc);
    let receipt = m
        .submit(
            Request {
                root: Uuid::nil(),
                execution: 1,
                id: 1,
                output: cfg.outputs[0].id,
                generation: 1,
            },
            0x01c0,
        )
        .unwrap();
    until(|| m.snapshot()["isolated"] == 1).await;
    assert!(matches!(
        receipt.result(),
        Some(Outcome::Disconnected | Outcome::Expired)
    ));
    assert_eq!(m.snapshot()["devices"][0]["thru"]["unknown"], 1);
    assert_eq!(m.snapshot()["devices"][0]["thru"]["stale"], 1);
    for generation in 2..=4 {
        m.apply(generation, &cfg);
    }
    send(0, 0xff);
    send(1, 0x01c1);
    until(|| {
        m.snapshot()["devices"][0]["thru"]["offline"] == 1 && g.sent.lock().unwrap().len() == 2
    })
    .await;
    assert_eq!(g.opens.load(SeqCst), 4);
    assert!(!m.shutdown(Instant::now() + Duration::from_millis(40)).await);
    g.holding.store(false, SeqCst);
    assert!(m.shutdown(Instant::now() + SECOND).await);
    assert_eq!(*g.sent.lock().unwrap(), [(0, 0xfa), (1, 0x01c1)]);
}

#[tokio::test]
async fn confirmed_edges_only_and_late_cycle() {
    let (m, f, mut cfg) = fixture();
    cfg.inputs[1].route = Some(Route::Filtered {
        output_id: cfg.outputs[1].id,
    });
    for (i, p) in f.ports.lock().unwrap().iter_mut().enumerate() {
        p.endpoint = Some(Endpoint {
            pair: "pair".into(),
            side_a: i % 2 == 0,
        });
    }
    m.devices().await.unwrap();
    assert!(m.check_routes(&cfg).is_err()); // A → A → B → B → A
    cfg.inputs[1].route = Some(Route::Off {});
    m.check_routes(&cfg).unwrap();
    cfg.inputs[0].route = Some(Route::Full {
        output_id: cfg.outputs[1].id,
    });
    assert!(m.check_routes(&cfg).is_err());
    cfg.inputs[1].route = cfg.inputs[0].route;
    m.apply(1, &cfg);
    until(|| connected(&m, 4)).await;
    for i in 0..2 {
        receive(f.state.keys.lock().unwrap()[&i], 0xf8, 0)
    }
    until(|| {
        m.snapshot()["devices"][0]["thru"]["cycle"] == 1
            && m.snapshot()["devices"][1]["thru"]["sent"] == 1
    })
    .await;
    assert!(m.snapshot()["devices"][0]["cycle"].is_string());
    assert!(m.snapshot()["devices"][1]["cycle"].is_null());
    assert!(m.shutdown(Instant::now() + SECOND).await);
    assert_eq!(*f.state.sent.lock().unwrap(), [(1, 0xf8)]);
}
