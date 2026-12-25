use chainhub::{
    config::{Action, RawConfig, ValidatedConfig, http::*},
    value::Value,
};
use serde_json::{Value as J, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
fn setup(port: u16, method: &str, auth: J, ms: u32, body: J) -> ValidatedConfig {
    let mut v = json!(RawConfig::default());
    let id = Uuid::new_v4();
    v["http"] = json!({"enabled":true,"approvals":[],"profiles":[{"id":id,"name":"Local","origin":format!("http://127.0.0.1:{port}"),"auth":auth}]});
    v["chains"] = json!([{"id":Uuid::new_v4(),"name":"test","retrigger":"ignore","actions":[
        {"kind":"http_request","profile_id":id,"method":method,"path":"/manual","timeout_ms":ms,"body":body,
        "query":[{"name":"k","value":{"source":"input_argument","index":1}},{"name":"k","value":{"source":"fixed","value":{"type":"bool","value":true}}}],
        "headers":[{"name":"X-Check","value":"ok"}]}]}]);
    let mut r = RawConfig::from_json(&v.to_string()).unwrap();
    if auth["kind"] != "none" {
        r.http.profiles[0]
            .edit_secret(
                None,
                SecretEdit::Replace(serde_json::from_value(json!("test-only")).unwrap()),
            )
            .unwrap();
    }
    r.confirm_http(id).unwrap();
    r.validate().unwrap()
}
fn request(c: &ValidatedConfig) -> &Request {
    let Action::HttpRequest(r) = &c.config().chains[0].actions[0] else {
        panic!()
    };
    r
}
fn submit(pool: &Arc<Pool>, c: &ValidatedConfig, i: u64) -> Result<Ticket, Failure> {
    let key = Key {
        root: c.config().chains[0].id(),
        session: Uuid::new_v4(),
        generation: 1,
        serial: i,
        wait: i,
    };
    pool.submit(
        key,
        c,
        request(c),
        &[Value::String("雪 +%&/?".into()), Value::Int32(64)],
        None,
    )
}
fn read(s: &mut TcpStream) -> String {
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut received = vec![];
    loop {
        let mut bytes = [0; 1024];
        let n = s.read(&mut bytes).unwrap();
        assert!(n > 0);
        received.extend_from_slice(&bytes[..n]);
        if let Some(end) = received.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = std::str::from_utf8(&received[..end])
                .unwrap()
                .to_ascii_lowercase();
            let len = header
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap();
            if received.len() >= end + 4 + len {
                break;
            }
        }
    }
    String::from_utf8(received).unwrap()
}
async fn done(t: &Ticket, p: &Pool) -> Outcome {
    tokio::time::timeout(Duration::from_secs(4),async{
        loop{
            if let Some(o)=t.poll(){assert_eq!(Some(o),t.poll());return o}
            tokio::select!{_=p.changed.notified()=>{},_=tokio::time::sleep_until(t.deadline().into())=>{}}
        }
    }).await.unwrap()
}
fn listener() -> (TcpListener, u16) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    (l, port)
}
fn accept(l: &TcpListener) -> TcpStream {
    l.set_nonblocking(true).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                return s;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(1))
            }
            Err(e) => panic!("expected loopback connection: {e}"),
        }
    }
}
async fn drain(p: &Pool) {
    p.drain(Instant::now() + Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(p.active(), 0)
}
#[tokio::test]
async fn windows_transport_and_admission() {
    let (l, port) = listener();
    let p = Arc::new(Pool::default());
    for (method, auth, line) in [
        ("GET", json!({"kind":"none"}), ""),
        (
            "POST",
            json!({"kind":"basic","username":""}),
            "Authorization: Basic OnRlc3Qtb25seQ==",
        ),
        (
            "PUT",
            json!({"kind":"basic","username":"u"}),
            "Authorization: Basic dTp0ZXN0LW9ubHk=",
        ),
        (
            "PATCH",
            json!({"kind":"bearer"}),
            "Authorization: Bearer test-only",
        ),
        (
            "DELETE",
            json!({"kind":"api_key","header":"X-Key"}),
            "X-Key: test-only",
        ),
    ] {
        let body = match method {
            "GET" => J::Null,
            "POST" => json!({"kind":"text","value":{"source":"input_argument","index":1}}),
            _ => {
                json!({"kind":"json","root":{"object":[{"name":"db","node":{"value":{"source":"input_argument","index":2,"convert":{"kind":"linear","from":"int32","to":"int32","in_min":0,"in_max":127,"out_start":0,"out_end":256}}}},{"name":"label","node":{"value":{"source":"input_argument","index":1}}}]}})
            }
        };
        let c = setup(port, method, auth, 3000, body);
        let t = submit(&p, &c, 1).unwrap();
        let mut s = accept(&l);
        let req = read(&mut s);
        assert!(req.starts_with(&format!(
            "{method} /manual?k=%E9%9B%AA%20%2B%25%26%2F%3F&k=true HTTP/1.1\r\n"
        )));
        assert!(req.contains("X-Check: ok\r\n"));
        if line.is_empty() {
            assert!(!req.contains("Authorization:"))
        } else {
            assert!(req.contains(line))
        }
        let data = req.split_once("\r\n\r\n").unwrap().1;
        match method {
            "GET" => assert!(data.is_empty()),
            "POST" => assert_eq!(data, "雪 +%&/?"),
            _ => assert_eq!(
                serde_json::from_str::<J>(data).unwrap(),
                json!({"db":129,"label":"雪 +%&/?"})
            ),
        }
        s.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\na")
            .unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
        assert!(t.poll().is_none());
        s.write_all(b"b").unwrap();
        assert_eq!(done(&t, &p).await.result, Ok(201));
        drain(&p).await;
    }
    let config = |ms| setup(port, "GET", json!({"kind":"none"}), ms, J::Null);
    let c = config(3000);
    let lease = management_port(port).unwrap();
    assert!(matches!(submit(&p, &c, 2), Err(Failure::Permission)));
    drop(lease);
    let mut tickets = vec![];
    let mut peers = vec![];
    for i in 0..4 {
        tickets.push(submit(&p, &c, i).unwrap());
        let mut s = accept(&l);
        read(&mut s);
        peers.push(s);
    }
    assert_eq!(p.active(), 4);
    assert!(management_port(port).is_none());
    assert!(matches!(submit(&p, &c, 5), Err(Failure::Busy)));
    for t in tickets {
        assert_eq!(t.cancel().result, Err(Failure::Cancelled));
        assert_eq!(t.cancel(), t.poll().unwrap());
    }
    drain(&p).await;
    drop(peers);
    for (reply, expected) in [
        (
            "302 Found\r\nLocation: /redirected\r\nContent-Length: 0",
            Err(Failure::Status(302)),
        ),
        (
            "401 Unauthorized\r\nWWW-Authenticate: Basic\r\nContent-Length: 0",
            Err(Failure::Status(401)),
        ),
        ("503 Busy\r\nContent-Length: 0", Err(Failure::Status(503))),
        (
            "408 Request Timeout\r\nContent-Length: 0",
            Err(Failure::Status(408)),
        ),
        ("200 OK\r\nContent-Length: 65537", Err(Failure::Size)),
        ("204 No Content", Ok(204)),
    ] {
        let t = submit(&p, &c, 6).unwrap();
        let mut s = accept(&l);
        assert!(read(&mut s).starts_with("GET /manual?"));
        write!(s, "HTTP/1.1 {reply}\r\nConnection: close\r\n\r\n").unwrap();
        assert_eq!(done(&t, &p).await.result, expected);
        drain(&p).await;
    }
    for n in [65536, 65537] {
        let t = submit(&p, &c, 7).unwrap();
        let mut s = accept(&l);
        read(&mut s);
        write!(
            s,
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{n:x}\r\n"
        )
        .unwrap();
        s.write_all(&vec![b'x'; n]).unwrap();
        s.write_all(b"\r\n0\r\n\r\n").unwrap();
        assert_eq!(
            done(&t, &p).await.result,
            if n == 65536 {
                Ok(200)
            } else {
                Err(Failure::Size)
            }
        );
        drain(&p).await;
    }
    let t = submit(&p, &c, 7).unwrap();
    let mut s = accept(&l);
    read(&mut s);
    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nab")
        .unwrap();
    drop(s);
    assert!(done(&t, &p).await.result.is_err());
    drain(&p).await;
    for partial in [false, true] {
        let t = submit(&p, &config(200), 8).unwrap();
        let mut s = accept(&l);
        read(&mut s);
        if partial {
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\na")
                .unwrap();
            tokio::time::sleep(Duration::from_millis(90)).await;
            s.write_all(b"b").unwrap();
        }
        let o = done(&t, &p).await;
        assert_eq!(o.result, Err(Failure::Timeout));
        assert!(o.elapsed >= Duration::from_millis(200));
        let _ = s.write_all(b"cdefgh");
        drain(&p).await;
        assert_eq!(t.poll(), Some(o));
    }
    let key = Key {
        root: c.config().chains[0].id(),
        session: Uuid::new_v4(),
        generation: 2,
        serial: 11,
        wait: 7,
    };
    for (args, reason) in [
        (vec![], Failure::Invalid),
        (vec![Value::String(" ".repeat(4096))], Failure::Size),
    ] {
        let t = p.submit(key, &c, request(&c), &args, None).unwrap();
        let out = done(&t, &p).await;
        assert!(!out.started);
        assert_eq!(out.result, Err(reason));
        drain(&p).await;
    }
    assert!(matches!(
        p.submit(key, &c, &request(&c).clone(), &[], None),
        Err(Failure::Permission)
    ));
    l.set_nonblocking(true).unwrap();
    assert!(l.accept().is_err());
}

#[test]
fn obs_status_allowlist() {
    use chainhub::{config::FailurePolicy, obs::Outcome::Rejected};
    for n in [204, 205, 207, 300, 400, 403, 500, 600, 607, 701, 703] {
        assert!(FailurePolicy(false).continues(Rejected(n).failure_class()))
    }
    for n in [0, 10, 100, 203, 206, 208, 399, 499, 608, 704, u32::MAX] {
        assert!(!FailurePolicy(false).continues(Rejected(n).failure_class()))
    }
}
