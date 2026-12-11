use chainhub::{
    osc::{MAX_DATAGRAM, Message, decode, encode},
    value::{FiniteF32, Value},
};

#[test]
fn known_wire_examples() {
    let f = |n| Value::Float32(FiniteF32::new(n).unwrap());
    for (packet, args) in [
        (&b"/x\0\0,\0\0\0"[..], vec![]),
        (
            &b"/x\0\0,i\0\0\xff\xff\xff\x85"[..],
            vec![Value::Int32(-123)],
        ),
        (
            &b"/x\0\0,fsTF\0\0\0\x3f\xa0\0\0\xe9\x9b\xaa\0"[..],
            vec![
                f(1.25),
                Value::String("雪".into()),
                Value::Bool(true),
                Value::Bool(false),
            ],
        ),
        (&b"/x\0\0,f\0\0\x80\0\0\0"[..], vec![f(-0.0)]),
    ] {
        let expected = Message {
            address: "/x".into(),
            arguments: args,
        };
        assert_eq!(decode(packet).unwrap(), expected);
        assert_eq!(encode(&expected).unwrap(), packet);
        assert_eq!(encode(&decode(packet).unwrap()).unwrap(), packet);
    }
}

#[test]
fn reject_whole_invalid_datagram() {
    for packet in [
        &b""[..],
        b"#bundle\0\0\0\0\0\0\0\0\0",
        b"/x\0",
        b"/xxx",
        b"/x\0X,\0\0\0",
        b"x\0\0\0,\0\0\0",
        b"/x\0\0\0\0\0\0",
        b"/x\0\0zf\0\0\0\0\0\0",
        b"/x\0\0,i\0X\0\0\0\0",
        b"/x\0\0,h\0\0\0\0\0\0\0\0\0\0",
        b"/x\0\0,[\0\0",
        b"/x\0\0,i\0\0",
        b"/x\0\0,s\0\0abcd",
        b"/x\0\0,s\0\0\xff\0\0\0",
        b"/x\0\0,s\0\0a\0\0X",
        b"/x\0\0,T\0\0\0\0\0\0",
        b"/x\0\0,Tf\0\x7f\xc0\0\0",
        b"/x\0\0,f\0\0\x7f\x80\0\0",
        b"/x\0\0,f\0\0\xff\x80\0\0",
    ] {
        assert!(decode(packet).is_err(), "{packet:?}");
    }
}

#[test]
fn size_boundary_and_invalid_outgoing_strings() {
    let mut packet = b"/x\0\0,s\0\0".to_vec();
    packet.resize(65_503, b'z');
    packet.push(0);
    let m = decode(&packet).unwrap();
    assert_eq!(encode(&m).unwrap(), packet);
    packet.extend([0; 4]);
    assert!(packet.len() > MAX_DATAGRAM && decode(&packet).is_err());
    for bad in ["z".repeat(MAX_DATAGRAM), "a\0b".into()] {
        assert!(
            encode(&Message {
                address: "/x".into(),
                arguments: vec![Value::String(bad)]
            })
            .is_err()
        );
    }
}
