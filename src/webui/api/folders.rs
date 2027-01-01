//! Closed IDs only. A stale tab must not write IDs from a different saved revision.
use super::*;
use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
};
use uuid::Uuid;

const LIMIT: usize = 2 * 1024 * 1024;
type Failure = (StatusCode, &'static str);
const BAD: Failure = (StatusCode::UNPROCESSABLE_ENTITY, "storage_invalid");
const IO: Failure = (StatusCode::SERVICE_UNAVAILABLE, "unavailable");
const INVALID: Failure = (StatusCode::BAD_REQUEST, "request");
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct View {
    version: u8,
    #[serde(deserialize_with = "Option::deserialize")]
    etag: Option<Uuid>,
    chains: Vec<Uuid>,
    triggers: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    revision: String,
}
fn parse(bytes: &[u8], disk: bool) -> Option<View> {
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    if disk {
        // A revision belongs only to a write request, even if it is empty.
        let fields: std::collections::HashMap<String, &serde_json::value::RawValue> =
            serde_json::from_slice(bytes).ok()?;
        if fields.contains_key("revision") {
            return None;
        }
    }
    let view: View = serde_json::from_slice(bytes).ok()?;
    if view.version != 1
        || view.etag.is_some_and(|id| id.is_nil())
        || (disk && view.etag.is_none())
        || disk != view.revision.is_empty()
    {
        return None;
    }
    for ids in [&view.chains, &view.triggers] {
        let mut seen = HashSet::new();
        if ids.iter().any(|id| id.is_nil() || !seen.insert(id)) {
            return None;
        }
    }
    Some(view)
}
fn error((status, reason): Failure) -> Response {
    respond(status, json!({"error":reason}))
}
pub(super) async fn read(State(api): State<Api>) -> Response {
    work(api, None).await
}
pub(super) async fn write(
    State(api): State<Api>,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    if !super::super::matches_one(&headers, header::CONTENT_TYPE, "application/json") {
        return error(INVALID);
    }
    let Some(view) = parse(&body, false) else {
        return error(INVALID);
    };
    work(api, Some(view)).await
}
async fn work(api: Api, change: Option<View>) -> Response {
    let Ok(slot) = api.readers.try_acquire_owned() else {
        return error(IO);
    };
    match tokio::task::spawn_blocking(move || {
        let _slot = slot;
        access(&api.folder, change)
    })
    .await
    .unwrap_or(Err(IO))
    {
        Ok(v) => respond(StatusCode::OK, json!(v)),
        Err(e) => error(e),
    }
}
fn access(folder: &std::path::Path, change: Option<View>) -> Result<View, Failure> {
    let path = folder.join("folder-view.json");
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(folder.join("folder-view.lock"))
        .map_err(|_| IO)?;
    let current = match File::open(&path) {
        Ok(f) => {
            let mut b = Vec::new();
            f.take((LIMIT + 1) as u64)
                .read_to_end(&mut b)
                .map_err(|_| IO)?;
            if b.len() > LIMIT {
                return Err(BAD);
            }
            parse(&b, true).ok_or(BAD)?
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => View {
            version: 1,
            etag: None,
            chains: vec![],
            triggers: vec![],
            revision: String::new(),
        },
        Err(_) => return Err(IO),
    };
    let Some(mut next) = change else {
        return Ok(current);
    };
    if next.etag != current.etag {
        return Err((StatusCode::CONFLICT, "conflict"));
    }
    let raw = crate::midi::Midi::disk(folder, &next.revision)
        .map_err(|_| (StatusCode::CONFLICT, "revision"))?;
    for (ids, valid) in [&mut next.chains, &mut next.triggers]
        .into_iter()
        .zip(raw.folder_ids())
    {
        let allowed: HashSet<_> = valid.into_iter().collect();
        ids.retain(|id| allowed.contains(id));
    }
    next.etag = Some(Uuid::new_v4());
    next.revision.clear();
    let bytes = serde_json::to_vec(&next).map_err(|_| IO)?;
    if bytes.len() > LIMIT {
        return Err(INVALID);
    }
    language::replace(folder, &path, &bytes, current.etag.is_some())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_view_strict() {
        let id = Uuid::new_v4();
        let v = json!({"version":1,"etag":id,"chains":[id],"triggers":[]});
        let valid = |v: &serde_json::Value, disk| parse(v.to_string().as_bytes(), disk).is_some();
        assert!(valid(&v, true));
        assert!(!valid(&v, false));
        for (field, value) in [
            ("extra", json!(1)),
            ("version", json!(2)),
            ("revision", json!("")),
            ("etag", json!(null)),
            ("chains", json!([id, id])),
            ("triggers", json!([Uuid::nil()])),
        ] {
            let mut bad = v.clone();
            bad[field] = value;
            assert!(!valid(&bad, true));
        }
        assert!(parse(br#"{"version":1,"version":1,"chains":[],"triggers":[],"etag":null,"revision":"a"}"#,false).is_none());
    }
}
