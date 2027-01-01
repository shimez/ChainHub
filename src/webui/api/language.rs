//! Per-Windows-user UI preference. Never touches configuration or the core.
use super::*;
use axum::http::HeaderMap;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use uuid::Uuid;

#[derive(Deserialize, Serialize, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum Language {
    Ja,
    En,
}

#[derive(Deserialize, Serialize, Copy, Clone)]
#[serde(rename_all = "UPPERCASE")]
enum Layout {
    Jis,
    Ascii,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    #[serde(deserialize_with = "Option::deserialize")]
    language: Option<Language>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<Layout>,
    etag: Uuid,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Selection {
    Language {
        language: Language,
        etag: serde_json::Value,
    },
    Layout {
        layout: Layout,
        etag: serde_json::Value,
    },
}

type Failure = (StatusCode, &'static str);
const IO: Failure = (StatusCode::SERVICE_UNAVAILABLE, "unavailable");
const BAD: Failure = (StatusCode::UNPROCESSABLE_ENTITY, "storage_invalid");
const UNKNOWN: Failure = (StatusCode::SERVICE_UNAVAILABLE, "outcome_unknown");
const INVALID: Failure = (StatusCode::BAD_REQUEST, "request");
fn error((status, reason): Failure) -> Response {
    respond(status, json!({"error":reason}))
}

pub(super) async fn read(State(api): State<Api>) -> Response {
    work(api, None).await
}
pub(super) async fn write(State(api): State<Api>, headers: HeaderMap, body: Bytes) -> Response {
    let mut values = headers.get_all(header::CONTENT_TYPE).iter();
    if !values
        .next()
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"application/json"))
        || values.next().is_some()
    {
        return error((StatusCode::UNSUPPORTED_MEDIA_TYPE, "content_type"));
    }
    let Ok(change) = serde_json::from_slice::<Selection>(&body) else {
        return error(INVALID);
    };
    let (language, layout, etag) = match change {
        Selection::Language { language, etag } => (Some(language), None, etag),
        Selection::Layout { layout, etag } => (None, Some(layout), etag),
    };
    // Required even for the first write; only explicit null means "absent".
    let expected = match etag {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) if Uuid::parse_str(&s).is_ok_and(|id| id.to_string() == s) => {
            Some(s)
        }
        _ => return error(INVALID),
    };
    work(api, Some((language, layout, expected))).await
}
type Change = Option<(Option<Language>, Option<Layout>, Option<String>)>;
async fn work(api: Api, change: Change) -> Response {
    let Ok(slot) = api.preferences.try_acquire_owned() else {
        return error(IO);
    };
    let panic_result = if change.is_some() { UNKNOWN } else { IO };
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        access(&api.folder, change)
    })
    .await
    .unwrap_or(Err(panic_result))
    {
        Ok(value) => respond(StatusCode::OK, value),
        Err(e) => error(e),
    }
}
fn load(path: &Path) -> Result<Option<Stored>, Failure> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    let mut bytes = Vec::new();
    file.take(1025).read_to_end(&mut bytes).map_err(|_| IO)?;
    if bytes.len() > 1024 {
        return Err(BAD);
    }
    let saved: Stored = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
    if saved.version != 1 || (saved.language.is_none() && saved.layout.is_none()) {
        return Err(BAD);
    }
    Ok(Some(saved))
}
fn access(folder: &Path, change: Change) -> Result<serde_json::Value, Failure> {
    let path = folder.join("ui-preferences.json");
    if change.is_none() && !path.try_exists().map_err(|_| IO)? {
        return Ok(json!({"language":null,"etag":null}));
    }
    fs::create_dir_all(folder).map_err(|_| IO)?;
    // A nonblocking exclusive handle serializes cooperating Full/Trial processes.
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(folder.join("ui-preferences.lock"))
        .map_err(|_| IO)?;
    let mut current = load(&path)?;
    if let Some((language, layout, expected)) = change {
        if current.as_ref().map(|s| s.etag.to_string()) != expected {
            return Err((StatusCode::CONFLICT, "conflict"));
        }
        let next = Stored {
            version: 1,
            language: language.or_else(|| current.as_ref()?.language),
            layout: layout.or_else(|| current.as_ref()?.layout),
            etag: Uuid::new_v4(),
        };
        replace(
            folder,
            &path,
            &serde_json::to_vec(&next).map_err(|_| IO)?,
            current.is_some(),
        )?;
        current = Some(next);
    }
    let mut view = json!({"language":current.as_ref().and_then(|s|s.language),"etag":current.as_ref().map(|s|s.etag)});
    if let Some(layout) = current.and_then(|s| s.layout) {
        view["layout"] = json!(layout);
    }
    Ok(view)
}
pub(super) fn replace(
    folder: &Path,
    path: &Path,
    data: &[u8],
    existing: bool,
) -> Result<(), Failure> {
    let temp = folder.join(format!("ui-{}.tmp", Uuid::new_v4()));
    let mut file = File::create_new(&temp).map_err(|_| IO)?;
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| {
        if existing {
            fs::rename(&temp, path)
        } else {
            // MoveFileW never overwrites a concurrent first creation.
            use std::os::windows::ffi::OsStrExt;
            let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
            let (from, to) = (wide(&temp), wide(path));
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr())
            } == 0
            {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    });
    if let Err(e) = result {
        let _ = fs::remove_file(temp);
        return Err(if e.kind() == io::ErrorKind::AlreadyExists {
            (StatusCode::CONFLICT, "conflict")
        } else {
            IO
        });
    }
    Ok(())
}
