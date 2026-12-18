use super::*;
use std::{cell::RefCell, process::Command};

// A real Windows handle without FILE_SHARE_DELETE prevents replacement while
// allowing the product to read and compare the old bytes.
struct Fault<'a> {
    f: &'a Fixture,
    case: u8,
    locked: RefCell<Option<fs::File>>,
}
impl Backend for Fault<'_> {
    fn inspect(&self, old: Option<Uuid>) -> Fallible<Snapshot> {
        self.f.os.inspect(old)
    }
    fn idle(&self) -> Fallible<()> {
        Ok(())
    }
    fn create(&self) -> Fallible<Uuid> {
        let id = self.f.os.create()?;
        if self.case == 2 {
            self.locked.replace(Some(
                store::open(&self.f.dir.join(journal::NAME), false).unwrap(),
            ));
        }
        if self.case == 7 {
            let path = self.f.dir.join("config.json");
            let mut bytes = fs::read(&path).unwrap();
            bytes.extend_from_slice(b"\n  ");
            fs::write(path, bytes).unwrap();
        }
        Ok(id)
    }
    fn remove(&self, id: Uuid) -> Fallible<()> {
        self.f.os.remove(id)?;
        Err(CONFLICT)
    }
}
#[test]
fn interrupted_writer() {
    let Ok(dir) = std::env::var("CH5B_CHILD_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
    assert!(Uuid::parse_str(dir.file_name().unwrap().to_str().unwrap()).is_ok());
    let case = fs::read(dir.join("fault")).unwrap()[0];
    let f = Fixture {
        dir,
        os: Fake::default(),
        stop: false.into(),
    };
    // Only the parent owns cleanup. Exit without running destructors.
    let f = std::mem::ManuallyDrop::new(f);
    if case >= 4 {
        f.create();
        if case != 6 {
            f.bind();
            f.os.pair.set(None)
        }
    }
    let d = f.disk();
    let fault = Fault {
        f: &f,
        case,
        locked: RefCell::new(None),
    };
    let mut tx = f.tx();
    tx.backend = &fault;
    f.os.creates.set(0);
    let original = d.revision.clone();
    match case {
        1..=4 | 7 => {
            if case == 1 {
                fs::create_dir(f.dir.join(journal::NAME)).unwrap()
            }
            if case == 3 {
                f.os.lost.set(true)
            }
            if case == 4 {
                fault.locked.replace(Some(
                    store::open(&f.dir.join("config.json"), false).unwrap(),
                ));
            }
            assert!(tx.create(&d, &f.snapshot(), case < 4, (500, 11)).is_err());
        }
        5 => {
            let id = f.os.create().unwrap();
            let bytes = rewrite(&d, &tx.journal.r, id).unwrap();
            tx.journal.r.response = Some(id);
            tx.journal.r.next = Some(startup::revision(&bytes).unwrap());
            tx.journal.publish(Phase::Pending).unwrap();
            store::save(&f.dir, &d, &bytes, Inject::None, || Ok(())).unwrap();
        }
        6 => assert!(tx.remove(&d, &f.snapshot(), false).is_err()),
        _ => panic!(),
    }
    let disk = f.disk();
    assert_eq!(original == disk.revision, !matches!(case, 5 | 7));
    let proof = json!({"case":case,"child":std::process::id(),"original":original,"disk":disk.revision,
        "creates":f.os.creates.get(),"deletes":f.os.deletes.get(),"observed":f.os.pair.get()});
    fs::write(f.dir.join("proof"), proof.to_string()).unwrap();
    std::process::exit(37)
}
#[test]
fn b07_f1_through_f7_cross_process() {
    for case in 1u8..=7 {
        let f = Fixture::new();
        fs::write(f.dir.join("fault"), [case]).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!(
                    "{}::interrupted_writer",
                    module_path!().split_once("::").unwrap().1
                ),
            ])
            .env("CH5B_CHILD_DIR", &f.dir)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(37));
        let v: Value = serde_json::from_slice(&fs::read(f.dir.join("proof")).unwrap()).unwrap();
        println!("reader={} {v}", std::process::id());
        assert_eq!(v["creates"], u8::from(case != 1 && case != 6));
        assert_eq!(v["deletes"], u8::from(case == 6));
        f.os.pair
            .set(serde_json::from_value(v["observed"].clone()).unwrap());
        let d = f.disk();
        assert_eq!(v["disk"], d.revision);
        if case == 1 {
            assert!(Journal::load(&f.dir).is_err());
            continue;
        }
        let mut t = f.tx();
        let before = t.journal.r.generation;
        println!(
            "F{case} before={}",
            serde_json::to_string(&t.journal.r).unwrap()
        );
        match case {
            2 => {
                assert!(t.journal.r.phase == Phase::Creating);
                t.journal.recover_response().unwrap();
                t.finish(&d, &f.snapshot()).unwrap();
            }
            3 => {
                assert!(t.journal.r.phase == Phase::Creating);
                assert!(t.journal.recover_response().is_err());
                assert!(t.remove(&d, &f.snapshot(), false).is_err());
            }
            4 | 5 => {
                assert!(t.journal.r.phase == Phase::Pending);
                assert!(
                    t.finish(
                        &d,
                        &Snapshot {
                            pair: None,
                            ids: vec![]
                        }
                    )
                    .is_err()
                );
                assert_eq!(t.finish(&d, &f.snapshot()).is_ok(), case == 5);
            }
            6 => {
                assert!(t.journal.r.phase == Phase::Retiring && t.journal.r.uncertain);
                assert!(t.remove(&d, &f.snapshot(), false).is_err());
            }
            7 => {
                assert!(t.journal.r.phase == Phase::Verifying);
                assert!(t.finish(&d, &f.snapshot()).is_err());
            }
            _ => unreachable!(),
        }
        let after = f.tx().journal.r;
        println!("F{case} after={}", serde_json::to_string(&after).unwrap());
        assert_eq!(after.generation != before, matches!(case, 2 | 5));
        assert_eq!(after.phase == Phase::Active, matches!(case, 2 | 5));
        assert_eq!(f.disk().bytes, d.bytes);
        assert_eq!(f.os.creates.get() + f.os.deletes.get(), 0);
    }
}
