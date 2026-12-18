use super::*;

struct State {
    pair: Option<Uuid>,
    final_error: Option<&'static str>,
    send_error: Option<&'static str>,
    calls: Vec<&'static str>,
    issued: usize,
}
struct Probe(Arc<Mutex<State>>);
impl Backend for Probe {
    fn inspect(&self, _: Option<Uuid>) -> Fallible<Snapshot> {
        let mut s = self.0.lock().unwrap();
        s.calls.push("inspect");
        Ok(Snapshot {
            pair: s.pair,
            ids: s.pair.into_iter().collect(),
        })
    }
    fn create(&self) -> Fallible<Uuid> {
        panic!("unexpected recreation")
    }
    fn idle(&self) -> Fallible<()> {
        let mut s = self.0.lock().unwrap();
        let last = s.calls.contains(&"initial");
        if !last {
            s.calls.push("initial");
            return Ok(());
        }
        assert_eq!(s.calls.last(), Some(&"inspect"));
        s.calls.push("final");
        s.final_error.map_or(Ok(()), Err)
    }
    fn remove(&self, id: Uuid) -> Fallible<()> {
        let mut s = self.0.lock().unwrap();
        assert_eq!(s.calls.last(), Some(&"final"));
        assert_eq!(s.pair, Some(id));
        if s.send_error == Some(cli::NOT_STARTED) {
            return Err(cli::NOT_STARTED);
        }
        s.issued += 1;
        s.calls.push("remove");
        s.pair = None;
        s.send_error.map_or(Ok(()), Err)
    }
}

async fn confirm(m: &Arc<Midi>) -> Value {
    let view = complete(m, m.loopback("/api/loopback", Some("refresh=1"), &[]), 200).await;
    assert_eq!(view["nextAction"], "remove");
    let mut req = json!({"requestId":view["requestId"],"mode":"remove","step":"prepare","dirty":false,
        "generation":view["generation"],"managementGeneration":view["managementGeneration"],"revision":view["revision"]});
    let ticket = complete(m, post(m, &req), 200).await;
    req["step"] = json!("confirm");
    req["confirmationToken"] = ticket["confirmationToken"].clone();
    req["requestId"] = ticket["requestId"].clone();
    req
}
fn post(m: &Arc<Midi>, v: &Value) -> (u16, Value) {
    m.loopback("/api/loopback/remove", None, v.to_string().as_bytes())
}
async fn open(f: &Fixture, state: &Arc<Mutex<State>>) -> Arc<Midi> {
    let m = Midi::new();
    assert!(
        m.management
            .substitute
            .set(Box::new(Probe(state.clone())))
            .is_ok()
    );
    let (cfg, _) = m.prepare(&f.dir, None, None).unwrap();
    assert!(m.activate(crate::midi::Router::prepare(&cfg).unwrap()));
    m
}
#[tokio::test]
async fn m01_r01_to_r09() {
    let _serial = API_TEST.lock().await;
    for (case, final_error, send_error, code, reason) in [
        ("R-01", None, None, 200, None),
        ("R-02", Some(CONFLICT), None, 409, Some(IN_USE)),
        ("R-03", Some(RECORD), None, 503, Some(USAGE_UNKNOWN)),
        ("R-04", Some(REFERENCED), None, 422, Some(NOT_RELEASED)),
        (
            "pre-spawn",
            None,
            Some(cli::NOT_STARTED),
            503,
            Some(cli::NOT_STARTED),
        ),
        ("R-09", None, Some(CONFLICT), 503, Some(DELETE_UNKNOWN)),
    ] {
        let f = Fixture::new();
        f.create();
        let original = f.disk();
        let mut delayed = f.tx();
        // Keep reload in the same boot interval, unlike the recreation fixture.
        delayed.journal.r.boot = clock().unwrap().1;
        delayed.journal.publish(Phase::Active).unwrap();
        let before = delayed.journal.r.clone();
        let state = Arc::new(Mutex::new(State {
            pair: before.pair,
            final_error,
            send_error,
            calls: vec![],
            issued: 0,
        }));
        let m = open(&f, &state).await;
        let ticket = confirm(&m).await;
        state.lock().unwrap().calls.clear();
        let result = complete(&m, post(&m, &ticket), code).await;
        let after = f.tx().journal.r;
        assert_eq!(f.disk().bytes, original.bytes);
        assert_ne!(after.generation, before.generation);
        let sent = case == "R-01" || case == "R-09";
        {
            let s = state.lock().unwrap();
            assert_eq!(s.issued, usize::from(sent));
            assert_eq!(
                &s.calls[..5],
                ["inspect", "inspect", "initial", "inspect", "final"]
            );
            println!(
                "{case}: {:?}, issued={}, phase={}, uncertain={}, status={code}",
                s.calls,
                s.issued,
                serde_json::to_string(&after.phase).unwrap(),
                after.uncertain
            );
        }
        if let Some(msg) = reason {
            assert_eq!(result["reason"], msg)
        }
        assert_eq!(post(&m, &ticket).0, 409);
        assert!(delayed.journal.publish(Phase::Active).is_err());
        assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
        if case == "R-01" {
            assert!(after.phase == Phase::Unmanaged);
            assert_eq!(result["availability"], "absent");
            continue;
        }
        if case == "R-09" {
            assert!(after.phase == Phase::Retiring && after.uncertain);
            assert!(!removable(&after, &f.snapshot(), false));
            continue;
        }
        let mut expected = before.clone();
        expected.generation = after.generation;
        assert_eq!(json!(after), json!(expected));
        assert_eq!(state.lock().unwrap().pair, before.pair);
        assert!(
            fs::read_dir(&f.dir)
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "evidence"))
        );
        let m = open(&f, &state).await;
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        m.loopback_channel(tx.downgrade());
        m.loopback_start();
        let end = Instant::now() + Duration::from_secs(6);
        while m.management.running() {
            assert!(Instant::now() < end);
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        assert_eq!(m.loopback("/api/loopback", None, &[]).1["owned"], true);
        assert!(rx.try_recv().is_err());
        assert_eq!(state.lock().unwrap().issued, 0);
        assert_eq!(f.tx().journal.r.generation, after.generation);
        assert_eq!(post(&m, &ticket).0, 409);
        let fresh = confirm(&m).await;
        assert_ne!(fresh["confirmationToken"], ticket["confirmationToken"]);
        {
            let mut s = state.lock().unwrap();
            s.calls.clear();
            s.final_error = None;
            s.send_error = None;
        }
        let done = complete(&m, post(&m, &fresh), 200).await;
        assert_eq!(done["phase"], "Unmanaged");
        assert_eq!(state.lock().unwrap().issued, 1);
        assert_eq!(f.disk().bytes, original.bytes);
        println!(
            "{case}: R-05 evidence retained, R-06 startup zero changes, R-07 fresh confirmation issued once, R-08 stale rejected"
        );
        assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    }
}
