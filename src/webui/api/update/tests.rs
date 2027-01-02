use super::*;
use serde_json::json;
use uuid::Uuid;

fn fixture() -> String {
    json!({"schema_version":1,"latest_version":"1.6.10","release_date":"2024-02-29","download_url":BOOTH,"release_notes_url":NOTES}).to_string()
}

#[test]
fn precedence_and_strict_public_version() {
    use Comparison::*;
    for (local, public, expected) in [
        ("1.6.9", "1.6.10", Available),
        ("1.6.0", "1.6.0", Current),
        ("1.6.0", "1.5.9", Ahead),
        ("1.6.0-rc.2", "1.6.0", Available),
        ("1.6.0+dev", "1.6.0", Current),
    ] {
        assert_eq!(compare(local, public), Some(expected));
    }
    assert_eq!(INSTALLED, env!("CARGO_PKG_VERSION"));
    for v in [
        "v1.2.3",
        "1.2",
        "1.2.03",
        " 1.2.3",
        "1.2.3 ",
        "1.2.3-beta",
        "1.2.3+test",
        "18446744073709551616.2.3",
        "１.0.0",
        &"1".repeat(65),
    ] {
        assert_eq!(compare(INSTALLED, v), None);
    }
    assert_eq!(compare("bad", "1.0.0"), None);
}
#[test]
fn jst_boundary_and_calendar() {
    assert!(!valid_date("1970-01-02", 53999));
    assert!(valid_date("1970-01-02", 54000));
    assert!(valid_date("2000-02-29", now()));
    for date in [
        "2023-02-29",
        "1900-02-29",
        "2024-04-31",
        "2024-00-01",
        "2024-01-00",
        "9999-12-31",
        "2024-1-1",
        "0000-01-01",
    ] {
        assert!(!valid_date(date, now()));
    }
}
#[test]
fn document_is_bounded_and_closed() {
    for n in [8191, 8192, 8193] {
        let mut doc = fixture().into_bytes();
        doc.resize(n, b' ');
        assert_eq!(parse(&doc, now()).is_some(), n <= 8192);
    }
    let s = fixture();
    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
    for key in v.as_object().unwrap().keys() {
        let mut doc = v.clone();
        doc.as_object_mut().unwrap().remove(key);
        assert!(parse(doc.to_string().as_bytes(), now()).is_none());
        doc[key] = json!(false);
        assert!(parse(doc.to_string().as_bytes(), now()).is_none());
        assert!(
            parse(
                format!("{{\"{key}\":{},{}", v[key], &s[1..]).as_bytes(),
                now()
            )
            .is_none()
        );
    }
    for doc in [
        s.replace("\"schema_version\":1", "\"schema_version\":2"),
        s.replace('{', "{\"extra\":1,"),
        s.clone() + "{}",
        s.replace(NOTES, "<script>"),
        s.replace("2024-02-29", "9999-01-01"),
        s.replace("1.6.10", "<b>"),
        json!([1, "1.6.10", "2024-02-29", BOOTH, NOTES]).to_string(),
    ] {
        assert!(parse(doc.as_bytes(), now()).is_none());
    }
    assert!(parse(&[0xff], now()).is_none());
    for url in [NOTES, BOOTH] {
        for bad in [
            url.replace("https://", "http://"),
            url.replace("https://", "https://user@"),
            format!("{url}?dl"),
            format!("{url}#"),
            format!("{url}/"),
            url.replacen(".", "%2E", 1),
            url.replace("pm/", "pm:443/").replace("com/", "com:443/"),
            url.replace("pm/", "pm.invalid/")
                .replace("com/", "com.invalid/"),
        ] {
            assert_ne!(url, bad);
            assert!(parse(s.replace(url, &bad).as_bytes(), now()).is_none());
        }
    }
}
#[test]
fn history_is_only_a_previous_observation() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let path = dir.join("update-cache.json");
    let mut record = parse(fixture().as_bytes(), now()).unwrap();
    record.installed = "1.5.0".into();
    assert!(history(&path).unwrap().is_none());
    store(&path, &record, || false).unwrap();
    assert!(!path.exists());
    store(&path, &record, || true).unwrap();
    assert_eq!(history(&path).unwrap().unwrap().installed, "1.5.0");
    assert!(!fs::read_to_string(&path).unwrap().contains("https"));
    record.result = Comparison::Current;
    store(&path, &record, || true).unwrap();
    assert!(history(&path).is_err());
    for invalid in [b"broken".to_vec(), vec![b' '; 4097]] {
        fs::write(&path, &invalid).unwrap();
        assert!(history(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), invalid);
    }
    fs::remove_dir_all(dir).unwrap();
    assert!(store(&path, &record, || true).is_err());
}
#[test]
fn user_exclusion_and_shutdown() {
    let path = PathBuf::from(Uuid::new_v4().to_string());
    let first = wire::Lease::acquire(&path).unwrap();
    assert!(wire::Lease::acquire(&path).is_none());
    drop(first);
    assert!(wire::Lease::acquire(&path).is_some());
    let checker = Checker::default();
    let (stop, rx) = mpsc::channel();
    let (result, _) = watch::channel(None);
    checker.0.lock().unwrap().flight = Some(Flight {
        due: Instant::now(),
        stop,
        result,
    });
    assert_eq!(snapshot(&checker.0.lock().unwrap()).error, Some("timeout"));
    checker.stop();
    assert!(matches!(rx.try_recv(), Ok(wire::Event::Stop)));
    assert!(checker.0.lock().unwrap().flight.is_none());
}
