//! Fixed destination only. No URL, header, payload or credentials from the caller.
use super::{Instant, LIMIT, Path, mpsc};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::Mutex,
    time::Duration,
};
use windows_sys::{
    Win32::{Foundation::*, Networking::WinHttp::*, System::Threading::CreateMutexW},
    w,
};

type H = *mut c_void;
type Result<T> = std::result::Result<T, &'static str>;
const HOST: &str = "raw.githubusercontent.com";
const PATH: &str = "/shimez/ChainHub/main/update.json";
const END: u32 = WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING;
const SENT: u32 = WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE;
const HEAD: u32 = WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE;
const DATA: u32 = WINHTTP_CALLBACK_STATUS_READ_COMPLETE;
const ERR: u32 = WINHTTP_CALLBACK_STATUS_REQUEST_ERROR;
const TLS: u32 = WINHTTP_CALLBACK_STATUS_SECURE_FAILURE;

// Existence of the named handle excludes a concurrent Full/Trial process,
// including when the cache directory is read-only. Never wait for ownership.
pub(super) struct Lease(H);
impl Lease {
    pub(super) fn acquire(folder: &Path) -> Option<Self> {
        use sha2::{Digest, Sha256};
        let id = Sha256::digest(folder.as_os_str().as_encoded_bytes());
        let name = wide(&format!(
            "Global\\ChainHub.Update.{:x}",
            u128::from_le_bytes(id[..16].try_into().unwrap())
        ));
        unsafe {
            let h = CreateMutexW(null(), 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            let lease = Self(h);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return None;
            }
            Some(lease)
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(super) enum Event {
    Stop,
    Io(u32, u32),
}
// Exactly one active request. The callback never dereferences application
// pointers and the sender is retained until the final HANDLE_CLOSING event.
static SINK: Mutex<Option<(usize, mpsc::Sender<Event>)>> = Mutex::new(None);
#[link(name = "winhttp")]
unsafe extern "system" {
    // Failure sentinel -1 cannot be represented as a Rust function pointer.
    #[link_name = "WinHttpSetStatusCallback"]
    fn install(h: H, f: WINHTTP_STATUS_CALLBACK, flags: u32, reserved: usize) -> usize;
}
unsafe extern "system" fn callback(h: H, _: usize, status: u32, data: H, len: u32) {
    let value =
        if status == ERR && !data.is_null() && len as usize >= size_of::<WINHTTP_ASYNC_RESULT>() {
            unsafe { data.cast::<WINHTTP_ASYNC_RESULT>().read_unaligned().dwError }
        } else {
            len
        };
    if let Ok(sink) = SINK.lock()
        && let Some((request, tx)) = &*sink
        && *request == h as usize
    {
        let _ = tx.send(Event::Io(status, value));
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn error(code: u32) -> &'static str {
    match code {
        ERROR_WINHTTP_NAME_NOT_RESOLVED => "dns",
        ERROR_WINHTTP_TIMEOUT => "timeout",
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CERT_REVOKED => "tls",
        ERROR_WINHTTP_HEADER_SIZE_OVERFLOW => "size",
        _ => "network",
    }
}
fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        Err(error(unsafe { GetLastError() }))
    } else {
        Ok(())
    }
}
fn option(h: H, k: u32, v: u32) -> Result<()> {
    check(unsafe { WinHttpSetOption(h, k, (&v as *const u32).cast(), 4) })
}
fn header(h: H, field: u32) -> Result<Option<String>> {
    let mut index = 0;
    let mut value = None;
    loop {
        let mut buf = [0u16; 64];
        let mut size = size_of_val(&buf) as u32;
        if unsafe {
            WinHttpQueryHeaders(
                h,
                field,
                null(),
                buf.as_mut_ptr().cast(),
                &mut size,
                &mut index,
            )
        } == 0
        {
            return if unsafe { GetLastError() } == ERROR_WINHTTP_HEADER_NOT_FOUND {
                Ok(value)
            } else {
                Err("headers")
            };
        }
        if value.is_some() || size > 128 {
            return Err("headers");
        }
        value = Some(String::from_utf16(&buf[..size as usize / 2]).map_err(|_| "headers")?);
        // Status is a pseudo-field, not an enumerable response header.
        if field == WINHTTP_QUERY_STATUS_CODE {
            return Ok(value);
        }
    }
}
fn expected(
    length: Option<String>,
    transfer: Option<String>,
    encoding: Option<String>,
) -> Result<Option<usize>> {
    if encoding.is_some()
        || transfer.is_some_and(|s| !s.eq_ignore_ascii_case("chunked") || length.is_some())
    {
        return Err("headers");
    }
    length
        .map(|s| {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err("headers");
            }
            let n = s.parse().map_err(|_| "headers")?;
            if n > LIMIT { Err("size") } else { Ok(n) }
        })
        .transpose()
}

#[derive(Default)]
struct Handles {
    session: H,
    connection: H,
    request: H,
}
impl Handles {
    fn open(&mut self) -> Result<()> {
        unsafe {
            self.session = WinHttpOpen(
                w!("ChainHub"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                WINHTTP_FLAG_ASYNC,
            );
            if self.session.is_null() {
                return Err("network");
            }
            check(WinHttpSetTimeouts(self.session, 2000, 2000, 2000, 2000))?;
            option(self.session, WINHTTP_OPTION_CONNECT_RETRIES, 1)?;
            self.connection = WinHttpConnect(self.session, wide(HOST).as_ptr(), 443, 0);
            if self.connection.is_null() {
                return Err("network");
            }
            self.request = WinHttpOpenRequest(
                self.connection,
                w!("GET"),
                wide(PATH).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            );
            let q = self.request;
            if q.is_null() {
                return Err("network");
            }
            option(
                q,
                WINHTTP_OPTION_DISABLE_FEATURE,
                WINHTTP_DISABLE_AUTHENTICATION
                    | WINHTTP_DISABLE_COOKIES
                    | WINHTTP_DISABLE_REDIRECTS
                    | WINHTTP_DISABLE_KEEP_ALIVE,
            )?;
            option(
                q,
                WINHTTP_OPTION_AUTOLOGON_POLICY,
                WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
            )?;
            option(q, WINHTTP_OPTION_MAX_RESPONSE_DRAIN_SIZE, 0)?;
            option(q, WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, 16384)?;
            option(
                q,
                WINHTTP_OPTION_ENABLE_FEATURE,
                WINHTTP_ENABLE_SSL_REVOCATION,
            )?;
            let context = 1usize;
            check(WinHttpSetOption(
                q,
                WINHTTP_OPTION_CONTEXT_VALUE,
                (&context as *const usize).cast(),
                size_of::<usize>() as u32,
            ))?;
            if install(q, Some(callback), END | SENT | HEAD | DATA | ERR | TLS, 0) == usize::MAX {
                return Err("network");
            }
        }
        Ok(())
    }
}
fn close(h: H) -> bool {
    h.is_null() || unsafe { WinHttpCloseHandle(h) != 0 }
}
fn wait(rx: &mpsc::Receiver<Event>, due: Instant, want: u32) -> Result<u32> {
    let event = rx
        .recv_timeout(due.saturating_duration_since(Instant::now()))
        .map_err(|_| "timeout")?;
    if Instant::now() >= due {
        return Err("timeout");
    }
    match event {
        Event::Stop => Err("stopped"),
        Event::Io(ERR, n) => Err(error(n)),
        Event::Io(TLS, _) => Err("tls"),
        Event::Io(k, n) if k == want => Ok(n),
        _ => Err("network"),
    }
}
fn exchange(q: H, rx: &mpsc::Receiver<Event>, due: Instant, buffer: *mut u8) -> Result<Vec<u8>> {
    if Instant::now() >= due || rx.try_recv().is_ok() {
        return Err("stopped");
    }
    check(unsafe { WinHttpSendRequest(q, null(), 0, null(), 0, 0, 1) })?;
    wait(rx, due, SENT)?;
    check(unsafe { WinHttpReceiveResponse(q, null_mut()) })?;
    wait(rx, due, HEAD)?;
    if header(q, WINHTTP_QUERY_STATUS_CODE)?.as_deref() != Some("200") {
        return Err("http");
    }
    let declared = expected(
        header(q, WINHTTP_QUERY_CONTENT_LENGTH)?,
        header(q, WINHTTP_QUERY_TRANSFER_ENCODING)?,
        header(q, WINHTTP_QUERY_CONTENT_ENCODING)?,
    )?;
    let mut body = Vec::new();
    loop {
        if Instant::now() >= due {
            return Err("timeout");
        }
        check(unsafe { WinHttpReadData(q, buffer.cast(), LIMIT as u32, null_mut()) })?;
        let n = wait(rx, due, DATA)? as usize;
        if n > LIMIT - body.len() {
            return Err("size");
        }
        if n == 0 {
            if declared.is_some_and(|n| n != body.len()) {
                return Err("length");
            }
            return Ok(body);
        }
        // READ_COMPLETE has returned ownership of this part of the buffer.
        body.extend_from_slice(unsafe { std::slice::from_raw_parts(buffer, n) });
    }
}
pub(super) fn fetch(
    lease: &mut Option<Lease>,
    due: Instant,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
) -> Result<Vec<u8>> {
    // Unit and existing browser fixture tests never contact the public service.
    if cfg!(test) {
        return Err("network");
    }
    let mut h = Handles::default();
    let mut result = Err("network");
    let closed = if h.open().is_ok() {
        *SINK.lock().unwrap() = Some((h.request as usize, tx));
        let buffer = Box::into_raw(Box::new([0u8; LIMIT]));
        result = exchange(h.request, &rx, due, buffer.cast());
        let until = Instant::now() + Duration::from_secs(2);
        let mut ended = false;
        if close(h.request) {
            while let Ok(event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                if matches!(event, Event::Io(END, _)) {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            *SINK.lock().unwrap() = None;
            unsafe { drop(Box::from_raw(buffer)) }
        }
        ended
    } else {
        close(h.request)
    };
    if !(closed & close(h.connection) & close(h.session)) {
        // Unknown ownership: retain both the OS exclusion and any outstanding
        // read buffer until process exit. Never reuse a possibly live slot.
        std::mem::forget(lease.take());
        return Err("unconfirmed");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_framing_and_errors() {
        assert_eq!(expected(Some("8192".into()), None, None), Ok(Some(8192)));
        for bad in ["8193", "-1", "1,1", " 8", ""] {
            assert!(expected(Some(bad.into()), None, None).is_err())
        }
        assert!(expected(None, None, Some("gzip".into())).is_err());
        assert!(expected(Some("1".into()), Some("chunked".into()), None).is_err());
        assert!(expected(None, Some("chunked".into()), None).is_ok());
        assert_eq!(error(ERROR_WINHTTP_NAME_NOT_RESOLVED), "dns");
        assert_eq!(error(ERROR_WINHTTP_CANNOT_CONNECT), "network");
        assert_eq!(error(ERROR_WINHTTP_SECURE_FAILURE), "tls");
        assert_eq!(error(ERROR_WINHTTP_TIMEOUT), "timeout");
    }
    #[test]
    fn late_completions_are_ignored() {
        let (tx, rx) = mpsc::channel();
        let due = Instant::now();
        tx.send(Event::Io(DATA, 32)).unwrap();
        assert_eq!(wait(&rx, due, DATA), Err("timeout"));
        tx.send(Event::Stop).unwrap();
        assert_eq!(
            wait(&rx, Instant::now() + Duration::from_secs(1), DATA),
            Err("stopped")
        );
    }
}
