use chainhub::config::http::{Failure, Pool, management_port};
use std::{
    io::Read,
    net::TcpListener,
    sync::Arc,
    time::{Duration, Instant},
};

#[tokio::test]
async fn probe_connects_without_http_and_respects_management_and_tls() {
    let pool = Arc::new(Pool::default());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let url = format!("http://{address}");
    let lease = management_port(address.port()).unwrap();
    assert_eq!(pool.probe(url.clone()).await, Err(Failure::Permission));
    drop(lease);
    assert_eq!(pool.probe(format!("{url}/")).await, Err(Failure::Invalid));
    pool.probe(url).await.unwrap();
    let (mut peer, _) = server.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    assert_eq!(peer.read(&mut [0; 100]).unwrap(), 0);
    let thread = std::thread::spawn(move || {
        let (mut peer, _) = server.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut bytes = [0; 3];
        peer.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes[..2], [22, 3]);
    });
    assert_eq!(
        pool.probe(format!("https://{address}")).await,
        Err(Failure::Connect)
    );
    thread.join().unwrap();
    pool.drain(Instant::now() + Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(pool.diagnostic()["active"], 0);
    assert_eq!(pool.diagnostic()["suppressed"], false);
}
