//! Public release information. No configuration, credentials or Action workers.
#[cfg(test)]
mod tests;
mod wire;

use super::{Api, Bytes, Response, State, StatusCode, header, respond};
use axum::{
    http::{HeaderMap, Uri},
    response::IntoResponse,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const BOOTH: &str = "https://shimez.booth.pm/items/9451683";
const NOTES: &str = "https://github.com/shimez/ChainHub/blob/main/CHANGELOG.md";
const LIMIT: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    schema_version: u8,
    latest_version: String,
    release_date: String,
    download_url: String,
    release_notes_url: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Comparison {
    Available,
    Current,
    Ahead,
}

fn compare(installed: &str, public: &str) -> Option<Comparison> {
    if public.len() > 64 || !public.bytes().all(|x| x.is_ascii_digit() || x == b'.') {
        return None;
    }
    let public = Version::parse(public).ok()?;
    let local = Version::parse(installed).ok()?;
    Some(match local.cmp_precedence(&public) {
        Ordering::Less => Comparison::Available,
        Ordering::Equal => Comparison::Current,
        Ordering::Greater => Comparison::Ahead,
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// Gregorian civil date in Japan, independent of the Windows time zone.
fn valid_date(value: &str, checked: u64) -> bool {
    if value.len() != 10
        || !value.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = value[..4].parse::<u64>().unwrap();
    let month = value[5..7].parse::<usize>().unwrap();
    let day = value[8..].parse::<u64>().unwrap();
    if year == 0 || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leaps = |y: u64| y / 4 - y / 100 + y / 400;
    let months = [
        31,
        28 + leaps(year) - leaps(year - 1),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let ordinal =
        (year - 1) * 365 + leaps(year - 1) + months[..month - 1].iter().sum::<u64>() + day;
    day <= months[month - 1] && ordinal <= 719163 + checked.saturating_add(9 * 3600) / 86400
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    installed: String,
    latest: String,
    release_date: String,
    checked: u64,
    result: Comparison,
}
fn parse(bytes: &[u8], checked: u64) -> Option<Record> {
    if bytes.len() > LIMIT || !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let r: Release = serde_json::from_slice(bytes).ok()?;
    if r.schema_version != 1
        || r.download_url != BOOTH
        || r.release_notes_url != NOTES
        || !valid_date(&r.release_date, checked)
    {
        return None;
    }
    Some(Record {
        installed: INSTALLED.into(),
        result: compare(INSTALLED, &r.latest_version)?,
        latest: r.latest_version,
        release_date: r.release_date,
        checked,
    })
}

// A missing cache is writable. Preserve malformed and unreadable originals.
fn history(path: &Path) -> Result<Option<Record>, ()> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    let mut buf = Vec::new();
    file.take(4097).read_to_end(&mut buf).map_err(|_| ())?;
    if buf.len() > 4096 || !buf.trim_ascii_start().starts_with(b"{") {
        return Err(());
    }
    let record: Record = serde_json::from_slice(&buf).map_err(|_| ())?;
    if record.checked > now()
        || !valid_date(&record.release_date, record.checked)
        || compare(&record.installed, &record.latest) != Some(record.result)
    {
        return Err(());
    }
    Ok(Some(record))
}

fn store(path: &Path, record: &Record, active: impl Fn() -> bool) -> std::io::Result<()> {
    let tmp = path.with_file_name(format!("update-{}.tmp", uuid::Uuid::new_v4()));
    let mut f = File::create_new(&tmp)?;
    let written = f
        .write_all(&serde_json::to_vec(record)?)
        .and_then(|_| f.sync_all());
    drop(f);
    let result = written.and_then(|_| {
        if active() {
            fs::rename(&tmp, path)
        } else {
            Ok(())
        }
    });
    let _ = fs::remove_file(tmp);
    result
}

#[derive(Default, Clone, Serialize)]
struct View {
    serial: u64,
    checking: bool,
    error: Option<&'static str>,
    current: Option<Record>,
    previous: Option<Record>,
}
struct Flight {
    due: Instant,
    stop: mpsc::Sender<wire::Event>,
    result: watch::Sender<Option<View>>,
}
#[derive(Default)]
struct Shared {
    view: View,
    flight: Option<Flight>,
    stopped: bool,
    quarantined: bool,
}
#[derive(Default)]
pub(super) struct Checker(Arc<Mutex<Shared>>);

impl Drop for Checker {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Checker {
    pub(super) fn stop(&self) {
        let mut state = self.0.lock().unwrap();
        state.stopped = true;
        if let Some(f) = state.flight.take() {
            let _ = f.stop.send(wire::Event::Stop);
        }
    }
}

fn snapshot(state: &Shared) -> View {
    let mut view = state.view.clone();
    if state
        .flight
        .as_ref()
        .is_some_and(|f| Instant::now() >= f.due)
    {
        view.checking = false;
        view.error = Some("timeout");
    }
    view
}

pub(super) async fn status(State(api): State<Api>, uri: Uri) -> Response {
    if uri.query().is_some() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let view = snapshot(&api.release.0.lock().unwrap());
    if view.serial != 0 {
        return respond(StatusCode::OK, view);
    }
    api.inspect(|api| {
        let old = history(&api.folder.join("update-cache.json"))
            .ok()
            .flatten();
        let mut state = api.release.0.lock().unwrap();
        if state.view.serial == 0 {
            state.view.previous = old
        }
        respond(StatusCode::OK, snapshot(&state))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    reason: Reason,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reason {
    Open,
    Manual,
}

pub(super) async fn check(
    State(api): State<Api>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if uri.query().is_some()
        || !super::super::matches_one(&headers, header::CONTENT_TYPE, "application/json")
        || !body.trim_ascii_start().starts_with(b"{")
        || !matches!(
            serde_json::from_slice::<Request>(&body),
            Ok(Request {
                reason: Reason::Manual | Reason::Open
            })
        )
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let shared = &api.release.0;
    let (due, mut rx) = {
        let mut state = shared.lock().unwrap();
        if state.stopped {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        if state.quarantined {
            return respond(StatusCode::OK, &state.view);
        }
        if state.flight.is_none() {
            let due = Instant::now() + TIMEOUT;
            let (stop, events) = mpsc::channel();
            let (result, _) = watch::channel(None);
            let mut next = state.view.clone();
            next.serial += 1;
            next.checking = true;
            next.error = None;
            if let Some(old) = next.current.take() {
                next.previous = Some(old)
            }
            state.view = next;
            let worker = shared.clone();
            let folder = api.folder.clone();
            let notify = stop.clone();
            state.flight = Some(Flight { due, stop, result });
            if std::thread::Builder::new()
                .name("ChainHub Update".into())
                .spawn(move || run(worker, folder, due, notify, events))
                .is_err()
            {
                state.flight = None;
                state.view.checking = false;
                state.view.error = Some("failed");
                return respond(StatusCode::OK, &state.view);
            }
        }
        let f = state.flight.as_ref().unwrap();
        (f.due, f.result.subscribe())
    };
    let _ = tokio::time::timeout_at(due.into(), rx.changed()).await;
    let received = rx.borrow().clone();
    let result = received.unwrap_or_else(|| snapshot(&shared.lock().unwrap()));
    respond(StatusCode::OK, result)
}

fn run(
    shared: Arc<Mutex<Shared>>,
    folder: PathBuf,
    due: Instant,
    tx: mpsc::Sender<wire::Event>,
    rx: mpsc::Receiver<wire::Event>,
) {
    let path = folder.join("update-cache.json");
    let active = || Instant::now() < due && !shared.lock().unwrap().stopped;
    let mut lease = wire::Lease::acquire(&folder);
    let cached = history(&path);
    let result = if lease.is_some() {
        if active() {
            wire::fetch(&mut lease, due, tx, rx)
                .and_then(|bytes| parse(&bytes, now()).ok_or("invalid"))
        } else {
            Err("timeout")
        }
    } else {
        Err("busy")
    };
    if let Ok(record) = &result
        && cached.is_ok()
        && active()
    {
        let _ = store(&path, record, active);
    }
    let mut state = shared.lock().unwrap();
    if let Some(f) = state.flight.take() {
        state.quarantined = matches!(result, Err("unconfirmed"));
        let view = &mut state.view;
        view.checking = false;
        if view.previous.is_none() {
            view.previous = cached.ok().flatten()
        }
        if matches!(result, Err("unconfirmed")) {
            view.error = Some("unconfirmed")
        } else if Instant::now() >= due {
            view.error = Some("timeout")
        } else {
            match result {
                Ok(record) => view.current = Some(record),
                Err(reason) => view.error = Some(reason),
            }
        }
        f.result.send_replace(Some(view.clone()));
    }
}
