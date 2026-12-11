use chainhub::{
    config::{Endpoint, Interface, Receive},
    osc::Message,
    transport::{Receiver, Sender},
};
use std::{
    net::{Ipv4Addr, UdpSocket},
    time::Duration,
};

#[tokio::test]
async fn actual_destinations_and_exclusive_switch() {
    let a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = UdpSocket::bind("127.0.0.1:0").unwrap();
    let endpoint = |s: &UdpSocket| Endpoint {
        ip: Ipv4Addr::LOCALHOST,
        port: s.local_addr().unwrap().port().try_into().unwrap(),
    };
    let default = endpoint(&a);
    let other = endpoint(&b);
    let sender = Sender::new().await.unwrap();
    for (id, target, unexpected, current, overridden) in [
        (1, &a, &b, &default, None),
        (2, &b, &a, &default, Some(&other)),
        (3, &b, &a, &other, None),
    ] {
        target
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        sender
            .send(
                &Message {
                    address: "/x".into(),
                    arguments: vec![chainhub::value::Value::Int32(id)],
                },
                current,
                overridden,
            )
            .await
            .unwrap();
        let mut buf = [0; 64];
        let (n, _) = target.recv_from(&mut buf).unwrap();
        let mut expected = *b"/x\0\0,i\0\0\0\0\0\0";
        expected[8..].copy_from_slice(&id.to_be_bytes());
        assert_eq!(&buf[..n], expected);
        unexpected
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        assert!(matches!(
            unexpected.recv_from(&mut buf).unwrap_err().kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ));
    }
    let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = probe.local_addr().unwrap();
    drop(probe);
    let local = Receive {
        interface: Interface::LocalOnly,
        port: addr.port().try_into().unwrap(),
    };
    let mut rx = Receiver::new(local.clone()).unwrap();
    for mode in [
        Interface::LocalOnly,
        Interface::AllInterfaces,
        Interface::LocalOnly,
    ] {
        rx.rebind(Receive {
            interface: mode,
            ..local.clone()
        })
        .unwrap();
        assert!(Receiver::new(local.clone()).is_err());
        b.send_to(b"route", addr).unwrap();
        let mut buf = [0; 8];
        let (n, _) = tokio::time::timeout(Duration::from_secs(1), rx.recv(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf[..n], b"route");
    }
    assert!(
        rx.rebind(Receive {
            port: default.port,
            ..local
        })
        .is_err()
    );
    b.send_to(b"old", addr).unwrap();
    let mut buf = [0; 8];
    let (n, _) = tokio::time::timeout(Duration::from_secs(1), rx.recv(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf[..n], b"old");
}

/// Set CHAINHUB_TEST_LAN_IP to an IPv4 address assigned to this machine.
/// Optional CHAINHUB_TEST_PEER makes this a joint, numbered OSC route test.
#[tokio::test]
#[ignore = "requires selected LAN adapter; external peer optional"]
async fn numbered_route_matrix() {
    use chainhub::osc::decode;
    use chainhub::value::Value;
    use std::net::SocketAddr;
    let lan: Ipv4Addr = std::env::var("CHAINHUB_TEST_LAN_IP")
        .unwrap()
        .parse()
        .unwrap();
    let peer = std::env::var("CHAINHUB_TEST_PEER")
        .ok()
        .map(|s| s.parse::<Ipv4Addr>().unwrap());
    let port = std::env::var("CHAINHUB_TEST_PORT")
        .unwrap_or_else(|_| "39124".into())
        .parse::<u16>()
        .unwrap();
    let settings = Receive {
        interface: Interface::AllInterfaces,
        port: port.try_into().unwrap(),
    };
    let mut rx = Receiver::new(settings.clone()).unwrap();
    let mut buf = [0; 64];
    let mut peer_source = None;
    let mut last_number = 0;
    let clock = std::time::Instant::now();
    // Bracket both negative intervals with a positive on the same LAN route.
    for (i, mode) in [
        Interface::AllInterfaces,
        Interface::LocalOnly,
        Interface::AllInterfaces,
        Interface::LocalOnly,
        Interface::AllInterfaces,
    ]
    .into_iter()
    .enumerate()
    {
        rx.rebind(Receive {
            interface: mode,
            ..settings.clone()
        })
        .unwrap();
        println!("interval={i} mode={mode:?} port={port}");
        for ip in [Ipv4Addr::LOCALHOST, lan] {
            let sender = UdpSocket::bind((ip, 0)).unwrap();
            let mut packet = *b"/x\0\0,i\0\0\0\0\0\0";
            packet[11] = (i * 2 + usize::from(ip == lan)) as u8;
            sender.send_to(&packet, (ip, port)).unwrap();
            let read = tokio::time::timeout(Duration::from_millis(300), async {
                loop {
                    let (n, src) = rx.recv(&mut buf).await.unwrap();
                    if src == sender.local_addr().unwrap() {
                        return buf[..n].to_vec();
                    }
                }
            })
            .await;
            if mode == Interface::AllInterfaces || ip.is_loopback() {
                assert_eq!(read.unwrap(), packet)
            } else {
                assert!(read.is_err())
            }
            println!(
                "sent={} target={ip} packet={packet:?}",
                sender.local_addr().unwrap()
            );
        }
        if let Some(peer) = peer {
            let end = tokio::time::Instant::now() + Duration::from_secs(3);
            let start = clock.elapsed();
            let mut observed = Vec::new();
            while let Ok(received) = tokio::time::timeout_at(end, rx.recv(&mut buf)).await {
                let (n, SocketAddr::V4(src)) = received.unwrap() else {
                    panic!("expected IPv4")
                };
                if *src.ip() == peer
                    && let Ok(msg) = decode(&buf[..n])
                    && msg.address == "/x"
                    && let [Value::Int32(number)] = msg.arguments.as_slice()
                {
                    assert_eq!(peer_source.get_or_insert(src), &src);
                    assert!(
                        *number > last_number,
                        "sequence reset, duplicate or reordering"
                    );
                    last_number = *number;
                    observed.push(*number);
                }
            }
            println!(
                "interval={i} elapsed={start:?}..{:?} source={peer_source:?} seq={observed:?}",
                clock.elapsed()
            );
            assert_eq!(!observed.is_empty(), mode == Interface::AllInterfaces);
        }
    }
}
