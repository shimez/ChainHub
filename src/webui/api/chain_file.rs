use super::*;
use axum::extract::Request;
use chainhub::config::chain_file::{self, MAX_BYTES};
use futures_util::StreamExt;
use std::time::Duration;
use tokio::{sync::OwnedSemaphorePermit, time::timeout};

const RECEIVE: Duration = Duration::from_secs(3);

fn error(status: StatusCode, code: &str, path: &str) -> Response {
    respond(
        status,
        json!({"error":"chain_file","code":code,"path":path}),
    )
}

async fn receive(req: Request) -> Result<Vec<u8>, Response> {
    let large = || error(StatusCode::PAYLOAD_TOO_LARGE, "size", "$");
    if req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(large());
    }
    let mut stream = req.into_body().into_data_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|_| error(StatusCode::BAD_REQUEST, "receive", "$"))?;
        if data.len() > MAX_BYTES - bytes.len() {
            return Err(large());
        }
        bytes.extend_from_slice(&data);
    }
    Ok(bytes)
}

async fn worker(
    permit: OwnedSemaphorePermit,
    work: impl FnOnce() -> Response + Send + 'static,
) -> Response {
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .unwrap_or_else(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "worker", "$"))
}

pub(super) async fn inspect(State(api): State<Api>, req: Request) -> Response {
    let pair = req
        .extensions()
        .get::<KeyboardV1>()
        .is_some_and(|cap| cap.0.pair());
    let modern = req
        .extensions()
        .get::<KeyboardV1>()
        .is_some_and(|cap| cap.0.http());
    let output = req
        .extensions()
        .get::<KeyboardV1>()
        .is_some_and(|cap| cap.0.output());
    if !super::super::matches_one(req.headers(), header::CONTENT_TYPE, "application/json")
        || req.headers().contains_key(header::CONTENT_ENCODING)
    {
        return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "media_type", "$");
    }
    // Acquire before polling the body. Keep the permit in the blocking task
    // even when the connection future is dropped during inspection.
    let Ok(permit) = api.file_checks.try_acquire_owned() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "busy", "$");
    };
    let bytes = match timeout(RECEIVE, receive(req)).await {
        Err(_) => return error(StatusCode::REQUEST_TIMEOUT, "timeout", "$"),
        Ok(Err(e)) => return e,
        Ok(Ok(body)) => body,
    };
    worker(permit, move || {
        match if pair {
            chain_file::inspect(&bytes)
        } else if modern {
            chain_file::inspect_http(&bytes)
        } else {
            chain_file::inspect_for(&bytes, output)
        } {
            Ok(data) => ([(header::CONTENT_TYPE, "application/json")], data).into_response(),
            Err(e) => {
                let status = match e.code {
                    "size" | "normalized_size" => StatusCode::PAYLOAD_TOO_LARGE,
                    "utf8" | "json" | "format" | "format_version" => StatusCode::BAD_REQUEST,
                    "serialize" => StatusCode::INTERNAL_SERVER_ERROR,
                    _ => StatusCode::UNPROCESSABLE_ENTITY,
                };
                error(status, e.code, &e.path)
            }
        }
    })
    .await
}

#[cfg(test)]
#[tokio::test]
async fn detached_worker_keeps_permit_until_exit() {
    let slots = Arc::new(Semaphore::new(1));
    let (started, ready) = oneshot::channel();
    let (finish, wait) = std::sync::mpsc::channel();
    let task = tokio::spawn(worker(
        slots.clone().try_acquire_owned().unwrap(),
        move || {
            started.send(()).unwrap();
            wait.recv_timeout(RECEIVE).unwrap();
            StatusCode::OK.into_response()
        },
    ));
    ready.await.unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert_eq!(slots.available_permits(), 0);
    finish.send(()).unwrap();
    let _recovered = timeout(RECEIVE, slots.acquire()).await.unwrap().unwrap();
}

#[cfg(test)]
#[tokio::test]
async fn tcp_disconnect_releases_receiver() {
    use crate::webui::{TokioIo, TowerToHyperService, http1, isolated_editor};
    use tokio::net::{TcpListener, TcpStream};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let token = uuid::Uuid::new_v4();
    let api = Api::new(Status::new(|| {}), mpsc::channel(1).0, PathBuf::new());
    let slots = api.file_checks.clone();
    let app = isolated_editor(addr.to_string(), token, api.routes());
    let client = TcpStream::connect(addr).await.unwrap();
    let (stream, _) = listener.accept().await.unwrap();
    drop(listener);
    let server = tokio::spawn(
        http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(stream), TowerToHyperService::new(app)),
    );
    let partial = format!(
        "POST {CHAIN_FILE} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 500\r\n\r\n{{"
    );
    client.writable().await.unwrap();
    assert_eq!(client.try_write(partial.as_bytes()).unwrap(), partial.len());
    timeout(RECEIVE, async {
        while slots.available_permits() != 1 {
            tokio::task::yield_now().await;
        }
        drop(client);
        let _disconnected = server.await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!(slots.available_permits(), 2);
}
