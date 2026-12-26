use super::*;
use crate::midi::{Router, Step};

#[tokio::test]
async fn keyboard_coexists_with_midi_osc_and_obs() {
    for mode in ["full", "filtered"] {
        let mut f = Fixture::new().await;
        let (midi, input, out, g) = crate::midi::simulated_io();
        f.config["midi"] =
            json!({"enabled":true,"inputs":[input],"outputs":[out],"default_output_id":out.id});
        f.config["midi"]["inputs"][0]["route"] = json!({"mode":mode,"output_id":out.id});
        f.config["keyboard"] = json!({"enabled":true});
        f.config["log_mode"] = json!(if mode == "full" { "debug" } else { "normal" });
        let child = f.chain(
            "/child",
            "ignore",
            json!([{"kind":"obs","operation":"pause_record"},marker("/done")]),
        );
        let root=f.chain("/root","restart",json!([{"kind":"loop","count":fixed("int32",json!(2)),
            "actions":[{"kind":"osc","address":"/index","arguments":[{"source":"loop_index"}]}]},
            {"kind":"call_chain","chain_id":child},{"kind":"osc","address":"/missing","arguments":[arg(1)]},marker("/unexpected")]));
        let other = f.chain("/other", "ignore", json!([marker("/other")]));
        let rows = f.config["triggers"].as_array_mut().unwrap();
        rows.push(
            json!({"id":Uuid::new_v4(),"name":"private-hotkey-marker","enabled":true,"chain_id":root,
            "match":{"mode":"keyboard","key":"K","modifiers":[]}}),
        );
        rows.push(json!({"id":Uuid::new_v4(),"name":"midi","enabled":true,"chain_id":other,
            "match":{"mode":"midi","input_id":input.id,"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}}}));
        f.save();
        let mut status = Status::new(|| {});
        Arc::get_mut(&mut status).unwrap().midi = midi;
        let (exit, mut stop) = watch::channel(false);
        let (_tray, mut halt) = mpsc::channel(1);
        let (_tx, rx) = mpsc::channel(1);
        let core = run_in(f.folder.clone(), &status, &mut stop, &mut halt, rx);
        let driver = async {
            let mut peer = f.peer(&status).await;
            until(|| status.midi.snapshot()["owners"] == 2).await;
            let owner = status.keyboard.begin(1).unwrap();
            status.keyboard.simulate_press(b'K');
            g.input(0x01c0);
            f.output("/other").await;
            f.trigger("/other", vec![]).await;
            f.output("/other").await;
            assert!(status.keyboard.end(owner));
            status.keyboard.simulate_press(b'Z');
            status.keyboard.simulate_press(b'K');
            for i in 1..=2 {
                let mut buf = [0; 128];
                let n = f.udp.recv(&mut buf).await.unwrap();
                let msg = osc::decode(&buf[..n]).unwrap();
                assert_eq!(msg.address, "/index");
                assert_eq!(msg.arguments, [Value::Int32(i)]);
            }
            let request = read(&mut peer).await;
            assert!(!request.to_string().contains("private-hotkey-marker"));
            respond(&mut peer, &request, 100, json!({})).await;
            f.output("/done").await;
            until(|| status.snapshot().active == 0).await;
            f.trigger("/other", vec![]).await;
            f.output("/other").await;
            let expected = usize::from(mode == "full");
            until(|| g.sent.lock().unwrap().len() >= expected).await;
            assert_eq!(g.sent.lock().unwrap().len(), expected);
            assert_eq!(
                status.midi.snapshot()["devices"][0]["thru"]["suppressed"],
                1 - expected
            );
            exit.send_replace(true);
        };
        timeout(Duration::from_secs(8), async { tokio::join!(core, driver) })
            .await
            .unwrap()
            .0
            .unwrap();
        let log = fs::read_to_string(f.folder.join("logs/chainhub.log")).unwrap();
        assert!(log.contains("argument 1 does not exist (0 arguments)"));
        for marker in ["private-hotkey-marker", "vkCode", "dwExtraInfo", "scanCode"] {
            assert!(!log.contains(marker));
            assert!(!status.keyboard.snapshot().to_string().contains(marker));
        }
    }
}
#[cfg(feature = "trial")]
use std::sync::atomic::Ordering::SeqCst;

fn at(offset: i64) {
    #[cfg(feature = "trial")]
    crate::trial::boundary(offset);
    #[cfg(not(feature = "trial"))]
    let _ = offset;
}

fn candidate(m: &crate::midi::Midi, e: &mut Engine<'_>, log: &mut Log) {
    loop {
        match m.step(1) {
            Step::Continue => (),
            Step::Idle => panic!("missing candidate"),
            Step::Request(id, args, len) => {
                e.request(id, Rc::from(&args.map(Value::Int32)[..len]), log);
                return;
            }
        }
    }
}

#[tokio::test]
async fn c01_queued_osc_and_midi_candidates() {
    let mut f = Fixture::new().await;
    let (m, input, _, g) = crate::midi::simulated_io();
    f.config["obs"]["enabled"] = json!(false);
    f.config["midi"]["enabled"] = json!(true);
    f.config["midi"]["inputs"] = json!([input]);
    for _ in 0..2 {
        let root = f.chain("/both", "restart", json!([marker("/continued")]));
        f.config["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"hit","enabled":true,"chain_id":root,
            "match":{"mode":"midi","input_id":input.id,"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}}}));
    }
    f.save();
    let (cfg, _) = m.prepare(&f.folder, None, None).unwrap();
    assert!(m.activate(Router::prepare(&cfg).unwrap()));
    timeout(
        Duration::from_secs(3),
        until(|| m.snapshot()["devices"][0]["state"] == "接続済み"),
    )
    .await
    .unwrap();
    let mut log = Log::open(f.folder.join("logs"), |_| {}).unwrap();
    for midi in [false, true] {
        for offsets in [[-1, -1], [0, 0], [1, 1], [-1, 0]] {
            at(-100);
            let mut e = Engine::new(&cfg);
            let mut d = Dispatch::new(
                &cfg,
                osc::Message {
                    address: "/both".into(),
                    arguments: vec![],
                },
            );
            if midi {
                g.input(0x01c0)
            } else {
                while !d.scanned {
                    assert!(!d.step(&cfg, &mut e, &mut log));
                }
                assert_eq!(d.targets.len(), 2);
            }
            for offset in offsets {
                at(offset);
                if midi {
                    candidate(&m, &mut e, &mut log);
                } else {
                    d.step(&cfg, &mut e, &mut log);
                }
            }
            let expected = offsets
                .iter()
                .filter(|&&x| !cfg!(feature = "trial") || x < 0)
                .count();
            assert_eq!(e.sequence().1, expected as u64);
            at(2);
            let mut sent = 0;
            while e.has_ready() {
                e.step(
                    Instant::now(),
                    || false,
                    |_, _| {
                        sent += 1;
                        Ok(())
                    },
                    &mut log,
                )
            }
            assert_eq!(sent, expected);
            println!(
                "C01 {} midi={midi} offsets={offsets:?} admitted and completed={sent}",
                crate::EDITION
            );
        }
    }
    // One accepted root, one in the cursor, two waiting. Neither old suffix
    // may restart the live root after Learn (including across Trial expiry).
    at(-1);
    let mut e = Engine::new(&cfg);
    e.admission = m.admission();
    g.input(0x01c0);
    g.input(0x01c0);
    candidate(&m, &mut e, &mut log);
    assert_eq!(e.sequence().1, 1);
    e.admission.transition();
    at(0);
    e.admission.transition();
    for _ in 0..2 {
        assert!(matches!(m.step(1), Step::Continue))
    }
    assert!(matches!(m.step(1), Step::Idle));
    assert_eq!(e.sequence().1, 1);
    assert_eq!(m.snapshot()["trigger_lost"], 0);
    assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    assert!(log.finish(Duration::from_secs(2)));
}

#[tokio::test]
async fn c04_match_before_admission_shared_fifo() {
    for mode in ["full", "filtered"] {
        let mut f = Fixture::new().await;
        let (m, input, out, g) = crate::midi::simulated_io();
        f.config["obs"]["enabled"] = json!(false);
        f.config["midi"] =
            json!({"enabled":true,"inputs":[input],"outputs":[out],"default_output_id":out.id});
        f.config["midi"]["inputs"][0]["route"] = json!({"mode":mode,"output_id":out.id});
        let root = f.chain(
            "/root",
            "restart",
            json!([{"kind":"midi","message":"program_change","output":{"mode":"default"},
             "channel":fixed("int32",json!(1)),"program":fixed("int32",json!(42))}]),
        );
        f.config["triggers"].as_array_mut().unwrap().push(json!({"id":Uuid::new_v4(),"name":"hit","enabled":true,"chain_id":root,
            "match":{"mode":"midi","input_id":input.id,"message":"program_change","channel":{"op":"any"},"program":{"op":"any"}}}));
        f.save();
        let (cfg, _) = m.prepare(&f.folder, None, None).unwrap();
        assert!(m.activate(Router::prepare(&cfg).unwrap()));
        timeout(
            Duration::from_secs(3),
            until(|| m.snapshot()["owners"] == 2),
        )
        .await
        .unwrap();
        let mut log = Log::open(f.folder.join("logs"), |_| {}).unwrap();
        let (_tx, rx) = mpsc::channel(1);
        let life = Lifecycle::new(f.folder.clone(), rx);
        let mut e = Engine::new(&cfg);
        e.attach_obs(life.obs.clone(), 1);
        e.midi = Some(m.clone());
        at(-1);
        g.input(0x01c0);
        candidate(&m, &mut e, &mut log);
        g.input(0x03d0);
        at(0);
        e.step(Instant::now(), || false, |_, _| unreachable!(), &mut log);
        g.input(0x02c0);
        g.input(0x04d0);
        timeout(Duration::from_secs(2), async {
            while !e.finish_midi(&mut log) {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
        candidate(&m, &mut e, &mut log);
        assert_eq!(e.sequence().1, if cfg!(feature = "trial") { 1 } else { 2 });
        let expected = if mode == "full" {
            vec![0x01c0, 0x03d0, 0x2ac0, 0x02c0, 0x04d0]
        } else {
            vec![0x03d0, 0x2ac0, 0x04d0]
        };
        let forwards = expected.len() - 1;
        timeout(
            Duration::from_secs(2),
            until(|| m.snapshot()["devices"][0]["thru"]["sent"] == forwards),
        )
        .await
        .unwrap();
        assert_eq!(
            g.sent
                .lock()
                .unwrap()
                .iter()
                .map(|x| x.1)
                .collect::<Vec<_>>(),
            expected
        );
        let state = m.snapshot();
        assert_eq!(state["trigger_lost"], 0);
        assert_eq!(
            state["devices"][0]["thru"]["suppressed"],
            if mode == "filtered" { 2 } else { 0 }
        );
        println!(
            "C04 {mode}: {expected:x?}, starts={}, flow={}",
            e.sequence().1,
            state["devices"][0]["thru"]
        );
        if mode == "filtered" {
            for _ in 0..257 {
                g.input(0x01c0)
            }
            let state = m.snapshot();
            assert_eq!(state["trigger_lost"], 1);
            assert_eq!(state["devices"][0]["thru"]["suppressed"], 259);
            assert_eq!(g.sent.lock().unwrap().len(), 3);
        }
        assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
        assert!(log.finish(Duration::from_secs(2)));
    }
}

#[cfg(feature = "trial")]
#[tokio::test]
async fn c02_c03_pending_obs_and_midi_survive() {
    for mode in ["restart", "ignore"] {
        let mut f = Fixture::new().await;
        let (m, _, out, g) = crate::midi::simulated_io();
        f.config["midi"]["enabled"] = json!(true);
        f.config["midi"]["outputs"] = json!([out]);
        f.chain(
            "/go",
            mode,
            json!([{"kind":"obs","operation":"pause_record"},
            {"kind":"midi","message":"program_change","output":{"mode":"device","output_id":out.id},
            "channel":fixed("int32",json!(1)),"program":arg(1)},marker("/done")]),
        );
        f.save();
        let status = Status::new(|| {});
        let (_tx, rx) = mpsc::channel(1);
        let mut life = Lifecycle::new(f.folder.clone(), rx);
        let mut log = Log::open(f.folder.join("logs"), |_| {}).unwrap();
        let (cfg, _) = m.prepare(&f.folder, None, None).unwrap();
        assert!(m.activate(Router::prepare(&cfg).unwrap()));
        let cfg = life.applied(&status, &mut log, cfg);
        timeout(Duration::from_secs(6), async {
            let mut peer = f.peer(&status).await;
            until(|| m.snapshot()["owners"] == 1).await;
            let mut e = Engine::new(&cfg);
            e.attach_obs(life.obs.clone(), 1);
            e.midi = Some(m.clone());
            let id = cfg.config().chains[0].id();
            at(-1);
            e.request(id, Rc::from([Value::Int32(42)]), &mut log);
            e.step(Instant::now(), || false, |_, _| unreachable!(), &mut log);
            let req = read(&mut peer).await;
            at(0);
            e.request(id, Rc::from([]), &mut log);
            assert!(e.has_obs() && !e.has_ready());
            respond(&mut peer, &req, 100, json!({})).await;
            let completion = e.next_obs().await;
            e.finish_obs(completion, &mut log);
            g.holding.store(true, SeqCst);
            e.step(Instant::now(), || false, |_, _| unreachable!(), &mut log);
            until(|| !g.sent.lock().unwrap().is_empty()).await;
            let deadline = e.deadline().unwrap();
            e.request(id, Rc::from([]), &mut log);
            g.holding.store(false, SeqCst);
            assert_eq!(e.deadline(), Some(deadline));
            assert_eq!(e.sequence().1, 1);
            while !e.finish_midi(&mut log) {
                tokio::task::yield_now().await
            }
            let mut sent = false;
            e.step(
                Instant::now(),
                || false,
                |bytes, _| {
                    assert_eq!(osc::decode(bytes).unwrap().address, "/done");
                    sent = true;
                    Ok(())
                },
                &mut log,
            );
            assert!(sent);
            assert_eq!(*g.sent.lock().unwrap(), [(0, 0x2ac0)]);
            println!("C02/C03 {mode}: OBS -> MIDI -> OSC, original completion once");
        })
        .await
        .unwrap();
        assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
        assert!(log.finish(Duration::from_secs(2)));
    }
}
