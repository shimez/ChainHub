use super::*;
use std::cell::Cell;
mod boundaries;
mod removal;
static API_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[test]
#[ignore = "Run Trial, Full, Trial in order with a shared isolated folder UUID"]
fn v03_cross_edition_evidence() {
    let id = Uuid::parse_str(&std::env::var("CHAINHUB_TEST_PROFILE_ID").unwrap()).unwrap();
    let dir = std::env::temp_dir().join(format!("ChainHub-test-{id}"));
    #[cfg(feature = "trial")]
    if !dir.exists() {
        fs::create_dir(&dir).unwrap();
        startup::load(&dir).unwrap();
        let fake = Fake::default();
        let mut tx = Transaction {
            journal: Journal::load(&dir).unwrap(),
            backend: &fake,
            stop: &AtomicBool::new(false),
        };
        tx.create(
            &Disk::load(&dir).unwrap(),
            &fake.inspect(None).unwrap(),
            true,
            (200, 10),
        )
        .unwrap();
        tx.journal.preserve().unwrap();
    }
    let j = Journal::load(&dir).unwrap();
    assert!(j.r.phase == Phase::Active && j.r.pair.is_some() && j.r.pair == j.r.response);
    compatible(&j.r, &Disk::load(&dir).unwrap()).unwrap();
    let bytes = fs::read(dir.join(journal::NAME)).unwrap();
    let proof = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "evidence"))
        .unwrap();
    assert_eq!(bytes, fs::read(proof.path()).unwrap());
    println!(
        "V03 {} Active {} generation={} seal+evidence={}",
        crate::EDITION,
        j.r.pair.unwrap(),
        j.r.generation,
        startup::revision(&bytes).unwrap()
    );
}

#[tokio::test]
#[ignore = "Isolated config; read-only MIDI Services and WinRT discovery"]
async fn real_settings_read_only() {
    let f = Fixture::new();
    let midi = Midi::new();
    let (config, _) = midi.prepare(&f.dir, None, None).unwrap();
    assert!(midi.activate(crate::midi::Router::prepare(&config).unwrap()));
    let (code, accepted) = midi.loopback("/api/loopback", Some("refresh=1"), &[]);
    assert_eq!(code, 202);
    let query = format!("operationId={}", accepted["operationId"].as_str().unwrap());
    let result = tokio::time::timeout(Duration::from_secs(42), async {
        loop {
            let (code, v) = midi.loopback("/api/loopback", Some(&query), &[]);
            if code != 202 {
                assert_eq!(code, 200, "{v}");
                break v;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    println!(
        "read-only: tools={} phase={} availability={}",
        result["tools"], result["phase"], result["availability"]
    );
    assert_eq!(result["phase"], "Unmanaged");
    assert!(!recorded(&f.dir));
    assert!(midi.shutdown(Instant::now() + Duration::from_secs(2)).await);
}

#[derive(Default)]
struct Fake {
    pair: Cell<Option<Uuid>>,
    creates: Cell<usize>,
    deletes: Cell<usize>,
    lost: Cell<bool>,
    held: Cell<bool>,
}
impl Backend for Fake {
    fn inspect(&self, _: Option<Uuid>) -> Fallible<Snapshot> {
        if self.held.get() {
            return Err(CONFLICT);
        }
        Ok(Snapshot {
            pair: self.pair.get(),
            ids: self.pair.get().into_iter().collect(),
        })
    }
    fn create(&self) -> Fallible<Uuid> {
        assert!(self.pair.get().is_none());
        self.creates.set(self.creates.get() + 1);
        let id = Uuid::new_v4();
        self.pair.set(Some(id));
        if self.lost.get() {
            return Err(CONFLICT);
        }
        Ok(id)
    }
    fn idle(&self) -> Fallible<()> {
        Ok(())
    }
    fn remove(&self, id: Uuid) -> Fallible<()> {
        assert_eq!(self.pair.take(), Some(id));
        self.deletes.set(self.deletes.get() + 1);
        Ok(())
    }
}
struct Fixture {
    dir: PathBuf,
    os: Fake,
    stop: AtomicBool,
}
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        startup::load(&dir).unwrap();
        Self {
            dir,
            os: Fake::default(),
            stop: false.into(),
        }
    }
    fn tx(&self) -> Transaction<'_> {
        Transaction {
            journal: Journal::load(&self.dir).unwrap(),
            backend: &self.os,
            stop: &self.stop,
        }
    }
    fn disk(&self) -> Disk {
        Disk::load(&self.dir).unwrap()
    }
    fn snapshot(&self) -> Snapshot {
        self.os.inspect(None).unwrap()
    }
    fn create(&self) {
        self.tx()
            .create(&self.disk(), &self.snapshot(), true, (200, 10))
            .unwrap();
        assert!(self.tx().journal.r.phase == Phase::Active)
    }
    fn bind(&self) {
        let old = self.disk();
        let mut d: Value = serde_json::from_slice(&old.bytes).unwrap();
        let id = Uuid::new_v4();
        let bind = |input| json!({"kind":"winrt","endpoint_id":endpoint(true,input),"identity":{"kind":"loopback","transport":TRANSPORT,"side":"A","association":self.os.pair.get()}});
        d["midi"] = json!({"enabled":false,"inputs":[{"id":Uuid::new_v4(),"name":"input","binding":bind(true),"route":{"mode":"filtered","output_id":id}}],"outputs":[{"id":id,"name":"output","binding":bind(false)}],"default_output_id":id});
        fs::write(
            self.dir.join("config.json"),
            serde_json::to_vec_pretty(&d).unwrap(),
        )
        .unwrap();
        saved(&self.dir, &old, &self.disk().revision);
        assert_eq!(self.tx().journal.r.targets.len(), 2);
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn b02_b03_b05_b06_only_changed_boot_and_exact_bindings() {
    let f = Fixture::new();
    f.create();
    let original = f.os.pair.get();
    assert!(
        f.tx()
            .create(&f.disk(), &f.snapshot(), true, (200, 10))
            .is_err()
    );
    f.bind();
    let d = f.disk();
    f.os.pair.set(None);
    for stamp in [(300, 10), (20000, 0), (100, 11)] {
        assert!(f.tx().create(&d, &f.snapshot(), false, stamp).is_err());
    }
    assert_eq!(f.os.creates.get(), 1);
    f.tx().create(&d, &f.snapshot(), false, (500, 11)).unwrap();
    let updated = f.disk();
    let after = f.os.pair.get();
    assert_ne!(original, after);
    let mut expected: Value = serde_json::from_slice(&d.bytes).unwrap();
    for kind in ["inputs", "outputs"] {
        expected["midi"][kind][0]["binding"]["identity"]["association"] = json!(after)
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&updated.bytes).unwrap(),
        expected
    );
    assert!(compatible(&f.tx().journal.r, &updated).is_ok());
    assert_eq!(f.os.creates.get(), 2);
}
#[test]
fn f1_f3_f7_no_request_on_conflict_no_adoption_on_lost_response() {
    let f = Fixture::new();
    let mut stale = f.tx();
    let d = f.disk();
    fs::create_dir(f.dir.join(journal::NAME)).unwrap();
    assert!(stale.create(&d, &f.snapshot(), true, (1, 1)).is_err());
    assert_eq!(f.os.creates.get(), 0);
    fs::remove_dir(f.dir.join(journal::NAME)).unwrap();
    f.os.lost.set(true);
    assert!(f.tx().create(&d, &f.snapshot(), true, (2, 1)).is_err());
    let mut restart = f.tx();
    assert!(restart.journal.r.phase == Phase::Creating);
    assert!(restart.finish(&d, &f.snapshot()).is_err());
    assert!(restart.remove(&d, &f.snapshot(), false).is_err());
    assert!(stale.journal.publish(Phase::Unmanaged).is_err());
    assert_eq!(f.os.deletes.get(), 0);
    assert_eq!(f.os.creates.get(), 1);
    assert_eq!(f.disk().bytes, d.bytes);
}
#[test]
fn f4_f5_pending_never_overwrites_and_only_completes_exact_new_revision() {
    let f = Fixture::new();
    f.create();
    f.bind();
    let d = f.disk();
    let mut t = f.tx();
    let id = Uuid::new_v4();
    f.os.pair.set(Some(id));
    let bytes = rewrite(&d, &t.journal.r, id).unwrap();
    t.journal.r.response = Some(id);
    t.journal.r.next = Some(startup::revision(&bytes).unwrap());
    t.journal.publish(Phase::Pending).unwrap();
    assert!(f.tx().finish(&d, &f.snapshot()).is_err());
    assert_eq!(f.disk().bytes, d.bytes);
    fs::write(f.dir.join("config.json"), &bytes).unwrap();
    let before = f.disk();
    f.tx().finish(&before, &f.snapshot()).unwrap();
    assert_eq!(f.disk().bytes, bytes);
    assert_eq!(f.tx().journal.r.pair, Some(id));
}
#[test]
fn f6_m03_absent_only_never_reissues_and_fences_old_state() {
    for phase in [
        Phase::Creating,
        Phase::Verifying,
        Phase::Pending,
        Phase::Retiring,
        Phase::Active,
    ] {
        let f = Fixture::new();
        f.create();
        let mut delayed = f.tx();
        delayed.journal.publish(phase).unwrap();
        assert!(f.tx().remove(&f.disk(), &f.snapshot(), true).is_err());
        f.os.pair.set(None);
        f.tx().remove(&f.disk(), &f.snapshot(), true).unwrap();
        assert_eq!(f.os.deletes.get(), 0);
        assert!(delayed.journal.publish(Phase::Active).is_err());
        assert!(f.tx().journal.r.phase == Phase::Unmanaged);
        assert!(
            fs::read_dir(&f.dir)
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "evidence"))
        );
    }
}
#[test]
fn b08_b09_b13_only_owned_pair_and_bound_scope() {
    let f = Fixture::new();
    f.create();
    let other = Fixture::new();
    fs::copy(f.dir.join(journal::NAME), other.dir.join(journal::NAME)).unwrap();
    assert!(Journal::load(&other.dir).is_err());
    let owned = f.os.pair.replace(Some(Uuid::new_v4()));
    assert!(f.tx().remove(&f.disk(), &f.snapshot(), false).is_err());
    f.os.pair.set(owned);
    f.tx().remove(&f.disk(), &f.snapshot(), false).unwrap();
    assert_eq!(f.os.deletes.get(), 1);
    assert!(f.tx().journal.r.phase == Phase::Unmanaged);
}

#[test]
fn f2_only_sealed_response_and_live_match_can_resume() {
    let f = Fixture::new();
    let mut t = f.tx();
    t.journal.r.operation = Uuid::new_v4();
    t.journal.r.revision = f.disk().revision;
    t.journal.r.uncertain = true;
    t.journal.publish(Phase::Creating).unwrap();
    assert!(f.tx().journal.recover_response().is_err());
    let id = f.os.create().unwrap();
    t.journal.r.response = Some(id);
    t.journal.r.uncertain = false;
    t.journal.r.phase = Phase::Verifying;
    t.journal.preserve_response().unwrap();
    let mut restart = f.tx();
    restart.journal.recover_response().unwrap();
    f.os.pair.set(Some(Uuid::new_v4()));
    assert!(restart.finish(&f.disk(), &f.snapshot()).is_err());
    f.os.pair.set(Some(id));
    restart.finish(&f.disk(), &f.snapshot()).unwrap();
    assert_eq!(f.tx().journal.r.pair, Some(id));
    assert_eq!(f.os.creates.get(), 1)
}

#[test]
fn b03_b05_reject_concurrent_inventory_and_modified_evidence() {
    let f = Fixture::new();
    let old = Uuid::new_v4();
    let new = Uuid::new_v4();
    let mut t = f.tx();
    t.journal.r.operation = Uuid::new_v4();
    t.journal.r.response = Some(new);
    t.journal.r.before = vec![old];
    let d = f.disk();
    t.journal.r.revision = d.revision.clone();
    t.journal.publish(Phase::Verifying).unwrap();
    for ids in [
        vec![new],
        vec![old, new, Uuid::new_v4()],
        vec![old, Uuid::new_v4()],
    ] {
        assert!(
            t.finish(
                &d,
                &Snapshot {
                    pair: Some(new),
                    ids
                }
            )
            .is_err()
        );
    }
    assert!(f.tx().journal.r.phase == Phase::Verifying);
    let file = f.dir.join(journal::NAME);
    let mut v: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    v["version"] = json!(2);
    fs::write(&file, v.to_string()).unwrap();
    assert!(Journal::load(&f.dir).is_err());
    v["version"] = json!(1);
    v["record"]["response"] = json!(old);
    fs::write(&file, v.to_string()).unwrap();
    assert!(Journal::load(&f.dir).is_err());
    assert_eq!(f.disk().bytes, d.bytes);
}

async fn complete(m: &Arc<Midi>, accepted: (u16, Value), expected: u16) -> Value {
    assert_eq!(accepted.0, 202);
    let query = format!(
        "operationId={}",
        accepted.1["operationId"].as_str().unwrap()
    );
    let end = Instant::now() + Duration::from_secs(6);
    loop {
        let (code, v) = m.loopback("/api/loopback", Some(&query), &[]);
        if code != 202 {
            assert_eq!(code, expected, "{v}");
            return v;
        }
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(10)).await
    }
}

#[tokio::test]
async fn b09_b12_m03_read_only_fences_and_held_release() {
    let _serial = API_TEST.lock().await;
    let m = Midi::new();
    let f = Fixture::new();
    m.simulate_loopback();
    let (cfg, _) = m.prepare(&f.dir, None, None).unwrap();
    assert!(m.activate(crate::midi::Router::prepare(&cfg).unwrap()));
    let refresh = || m.loopback("/api/loopback", Some("refresh=1"), &[]);
    let post = |v: &Value| m.loopback("/api/loopback/remove", None, v.to_string().as_bytes());
    let d = f.disk();
    for phase in [
        Phase::Creating,
        Phase::Verifying,
        Phase::Pending,
        Phase::Active,
        Phase::Retiring,
    ] {
        let mut delayed = f.tx();
        delayed.journal.r.operation = Uuid::new_v4();
        delayed.journal.r.revision = d.revision.clone();
        delayed.journal.r.uncertain = true;
        delayed.journal.r.boot = u64::MAX;
        delayed.journal.publish(phase).unwrap();
        let held = complete(&m, refresh(), 200).await;
        assert_eq!(held["nextAction"], "refresh");
        assert_eq!(held["owned"], false);
        delayed.journal.check().unwrap();
        delayed.journal.r.uncertain = false;
        delayed.journal.publish(phase).unwrap();
        let view = complete(&m, refresh(), 200).await;
        assert_eq!(view["nextAction"], "releaseAbsent");
        delayed.journal.check().unwrap();
        let mut request = json!({"requestId":view["requestId"],"mode":"releaseAbsent","step":"prepare","dirty":false,
            "generation":view["generation"],"managementGeneration":view["managementGeneration"],"revision":view["revision"]});
        for key in ["revision", "generation", "managementGeneration"] {
            let mut stale = request.clone();
            stale[key] = if key == "generation" {
                json!(99)
            } else {
                json!(Uuid::new_v4())
            };
            complete(&m, post(&stale), 409).await;
            request["requestId"] = complete(&m, refresh(), 200).await["requestId"].clone();
        }
        let ticket = complete(&m, post(&request), 200).await;
        delayed.journal.check().unwrap();
        request["step"] = json!("confirm");
        request["confirmationToken"] = ticket["confirmationToken"].clone();
        request["requestId"] = ticket["requestId"].clone();
        let done = complete(&m, post(&request), 200).await;
        assert_eq!(done["phase"], "Unmanaged");
        assert_eq!(done["availability"], "absent");
        assert_ne!(done["managementGeneration"], view["managementGeneration"]);
        assert_eq!(post(&request).0, 409);
        assert!(delayed.journal.publish(Phase::Active).is_err());
        assert_eq!(complete(&m, refresh(), 200).await["phase"], "Unmanaged");
        assert_eq!(d.bytes, f.disk().bytes);
        println!(
            "{} -> {}: read-only, uncertain held, stale rejected, released without OS request",
            view["phase"], done["phase"]
        );
    }
    assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    // Run serially with the API cases: the global management mutex deliberately
    // rejects simultaneous sessions, including isolated test profiles.
    let m = Midi::new();
    let f = Fixture::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let (entered, ready) = std::sync::mpsc::channel();
    m.simulate_unavailable(entered, rx);
    let (cfg, _) = m.prepare(&f.dir, None, None).unwrap();
    assert!(m.activate(crate::midi::Router::prepare(&cfg).unwrap()));
    let a = m.loopback("/api/loopback", Some("refresh=1"), &[]);
    assert_eq!(a.0, 202);
    ready
        .recv_timeout(Duration::from_secs(3))
        .expect("mock inspect not reached");
    let b = m.loopback("/api/loopback", Some("refresh=1"), &[]);
    assert_eq!(b.0, 202);
    assert_eq!(a.1["operationId"], b.1["operationId"]);
    assert_eq!(b.1["stage"], "busy");
    assert_eq!(m.snapshot()["owners"], 0);
    assert_eq!(m.inspect("config", &[], Instant::now()).0, 200);
    tx.send(()).unwrap();
    let held = complete(&m, a, 503).await;
    assert_eq!(held["tools"], "missing");
    assert!(!recorded(&f.dir));
    assert!(m.shutdown(Instant::now() + Duration::from_secs(2)).await);
    println!(
        "B01/B14 missing Tools: concurrent status and config readable; refresh joined one worker; no journal"
    );
}
