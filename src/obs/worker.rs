use super::*;
use futures_util::{SinkExt, StreamExt};
use std::future::pending;
use tokio::time::{sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Retry {
    step: usize,
    invalid: Option<(Failure, u8)>,
    last: Option<(Failure, Instant, u64)>,
}

impl Retry {
    fn failure(&mut self, reason: Failure, log: impl Fn(Diagnostic)) -> State {
        let now = Instant::now();
        match &mut self.last {
            Some((previous, time, count)) if *previous == reason => {
                *count += 1;
                if now.duration_since(*time) >= Duration::from_secs(300) {
                    log(Diagnostic::Failed(reason, *count));
                    *time = now;
                    *count = 0;
                }
            }
            _ => {
                log(Diagnostic::Failed(reason, 1));
                self.last = Some((reason, now, 0));
            }
        }
        match reason {
            Failure::Close(4009 | 4010 | 4012)
            | Failure::Unsupported
            | Failure::InvalidEndpoint
            | Failure::PasswordRequired
            | Failure::InvalidBlob
            | Failure::Unprotect => {
                return State::Suspended(reason);
            }
            Failure::Malformed | Failure::TooLarge | Failure::Close(4002..=4008) => {
                let count = match self.invalid {
                    Some((previous, n)) if previous == reason => n + 1,
                    _ => 1,
                };
                self.invalid = Some((reason, count));
                if count >= 3 {
                    return State::Suspended(reason);
                }
            }
            _ => self.invalid = None,
        }
        let delay = [1, 2, 4, 8, 16, 30][self.step];
        self.step = (self.step + 1).min(5);
        State::Retrying(reason, now + Duration::from_secs(delay))
    }
}

async fn expiry(deadline: Option<Instant>) {
    match deadline {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

// Keep the in-flight future pinned across queue notifications. A wake must
// never restart a write, reset a timeout or drop a partially written frame.
async fn drive<T>(owner: &Owner, future: impl Future<Output = T>) -> T {
    tokio::pin!(future);
    loop {
        let next = owner.shared.lock().unwrap().expire();
        tokio::select! {
            result = &mut future => return result,
            _ = owner.wake.notified() => (),
            _ = expiry(next) => (),
        }
    }
}

async fn ping(socket: &mut wire::Socket) -> Result<(), Failure> {
    let nonce = Uuid::new_v4().into_bytes();
    timeout(Duration::from_secs(5), async {
        socket
            .send(Message::Ping(nonce.to_vec().into()))
            .await
            .map_err(wire::transport)?;
        loop {
            let message = socket
                .next()
                .await
                .ok_or(Failure::Transport)?
                .map_err(wire::transport)?;
            if let Message::Pong(data) = &message
                && data.as_ref() == nonce
            {
                return Ok(());
            }
            if let Some(text) = wire::message(message)? {
                wire::response(&text)?;
            }
        }
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

async fn session(
    owner: &Owner,
    socket: &mut wire::Socket,
    recent: &mut VecDeque<Uuid>,
) -> Result<(), Failure> {
    let idle = Duration::from_secs(30);
    let mut next_ping = Instant::now() + idle;
    loop {
        let job = {
            let mut s = owner.shared.lock().unwrap();
            s.expire();
            let job = s.controls.pop_front().or_else(|| s.candidate.take());
            s.active = job.as_ref().map(|j| j.register.clone());
            job
        };
        if let Some(mut job) = job {
            if let Err(error) = drive(owner, wire::execute(socket, &mut job, recent)).await {
                job.register.lock().unwrap().fail(error);
                return Err(error);
            }
            next_ping = Instant::now() + idle;
            continue;
        }
        tokio::select! {
            _ = owner.wake.notified() => continue,
            _ = sleep_until(next_ping) => drive(owner, ping(socket)).await?,
            message = socket.next() => {
                let frame = message.ok_or(Failure::Transport)?.map_err(wire::transport)?;
                if let Some(text) = wire::message(frame)? { wire::response(&text)?; }
            }
        }
        next_ping = Instant::now() + idle;
    }
}

async fn connected(
    owner: &Owner,
    rx: &mut watch::Receiver<()>,
    config: Connection,
    retry: &mut Retry,
) {
    let mut recent = VecDeque::new();
    loop {
        {
            let mut s = owner.shared.lock().unwrap();
            if rx.has_changed().unwrap_or(true) {
                return;
            }
            s.snapshot.generation += 1;
            s.snapshot.state = State::Connecting;
        }
        let attempt = rx.clone();
        let connecting = wire::connect(&config, || {
            let mut s = owner.shared.lock().unwrap();
            if !attempt.has_changed().unwrap_or(true) {
                s.snapshot.state = State::Identifying;
            }
        });
        let result = tokio::select! {
            biased;
            _ = rx.changed() => return,
            result = connecting => result,
        };
        let error = match result {
            Ok(mut socket) => {
                {
                    let mut s = owner.shared.lock().unwrap();
                    if rx.has_changed().unwrap_or(true) {
                        return;
                    }
                    s.snapshot.state = State::Ready;
                }
                if retry.last.take().is_some() {
                    (owner.log)(Diagnostic::Recovered);
                }
                let since = Instant::now();
                let reason = tokio::select! {
                    biased;
                    _ = rx.changed() => {
                        let _ = timeout(Duration::from_millis(500),socket.close(None)).await;
                        return;
                    }
                    result = session(owner, &mut socket,&mut recent) => result.unwrap_err(),
                };
                if since.elapsed() >= Duration::from_secs(30) {
                    retry.step = 0;
                }
                reason
            }
            Err(reason) => reason,
        };
        let state = retry.failure(error, &owner.log);
        {
            let mut s = owner.shared.lock().unwrap();
            if rx.has_changed().unwrap_or(true) {
                return;
            }
            s.invalidate(error);
            s.snapshot.state = state;
        }
        let State::Retrying(_, next) = state else {
            let _ = rx.changed().await;
            return;
        };
        tokio::select! {
            _ = rx.changed() => return,
            _ = sleep_until(next) => (),
        }
    }
}

struct RunGuard(Arc<Owner>);

impl Drop for RunGuard {
    fn drop(&mut self) {
        let mut s = self.0.shared.lock().unwrap();
        s.invalidate(Failure::Lost);
        s.snapshot.state = State::Stopped;
    }
}

pub(super) async fn run(owner: Arc<Owner>, mut rx: watch::Receiver<()>) {
    let _guard = RunGuard(owner.clone());
    loop {
        let connection = {
            let s = owner.shared.lock().unwrap();
            rx.borrow_and_update();
            if s.snapshot.state == State::Stopped || rx.has_changed().is_err() {
                break;
            }
            s.connection.clone()
        };
        if let Some(config) = connection {
            connected(&owner, &mut rx, config, &mut Retry::default()).await;
        } else if rx.changed().await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[tokio::test(start_paused = true)]
    async fn capped_retry_log_window_and_repeated_protocol_errors() {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let mut retry = Retry::default();
        for delay in [1, 2, 4, 8, 16, 30, 30] {
            let reason = Failure::Transport;
            let result = retry.failure(reason, |_| {
                COUNT.fetch_add(1, Ordering::Relaxed);
            });
            assert_eq!(
                result,
                State::Retrying(reason, Instant::now() + Duration::from_secs(delay))
            );
            tokio::time::advance(Duration::from_secs(delay)).await;
        }
        assert_eq!(COUNT.load(Ordering::Relaxed), 1);
        tokio::time::advance(Duration::from_secs(300)).await;
        retry.failure(Failure::Transport, |msg| {
            assert_eq!(msg, Diagnostic::Failed(Failure::Transport, 7))
        });
        for _ in 0..2 {
            assert!(matches!(
                retry.failure(Failure::Malformed, |_| {}),
                State::Retrying(..)
            ));
        }
        assert_eq!(
            retry.failure(Failure::Malformed, |_| {}),
            State::Suspended(Failure::Malformed)
        );
    }
}
