//! One owner per occupied slot. WinHTTP async callback pointers expire on
//! return: only the context number, handle value, event and scalar are copied.
use super::{render::Payload, runtime::Control, *};
use std::{
    ffi::c_void,
    mem::ManuallyDrop,
    ptr::{null, null_mut},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};
type H = *mut c_void;
const END: u32 = WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING;
const SENT: u32 = WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE;
const HEAD: u32 = WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE;
const DATA: u32 = WINHTTP_CALLBACK_STATUS_READ_COMPLETE;
const ERR: u32 = WINHTTP_CALLBACK_STATUS_REQUEST_ERROR;
const TLS: u32 = WINHTTP_CALLBACK_STATUS_SECURE_FAILURE;
pub(super) enum Event {
    Stop,
    Io(usize, u32, u32),
}
impl Event {
    pub(super) fn tls_error(&self) -> bool {
        matches!(self, Self::Io(_, TLS, _))
    }
}
// The error sentinel -1 is not a Rust function pointer.
#[link(name = "winhttp")]
unsafe extern "system" {
    #[link_name = "WinHttpSetStatusCallback"]
    fn install(h: H, f: WINHTTP_STATUS_CALLBACK, flags: u32, reserved: usize) -> usize;
}
unsafe extern "system" fn callback(h: H, id: usize, status: u32, p: H, n: u32) {
    let value = if status == ERR && !p.is_null() && n as usize >= size_of::<WINHTTP_ASYNC_RESULT>()
    {
        unsafe { p.cast::<WINHTTP_ASYNC_RESULT>().read_unaligned().dwError }
    } else {
        n
    };
    runtime::notify(id, Event::Io(h as usize, status, value));
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn error(code: u32) -> Failure {
    match code {
        ERROR_WINHTTP_CANNOT_CONNECT => Failure::Connect,
        ERROR_WINHTTP_CONNECTION_ERROR => Failure::Transport,
        ERROR_WINHTTP_TIMEOUT => Failure::Timeout,
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_INVALID_CERT => Failure::Tls,
        ERROR_WINHTTP_HEADER_SIZE_OVERFLOW | ERROR_WINHTTP_RESPONSE_DRAIN_OVERFLOW => Failure::Size,
        _ => Failure::Internal,
    }
}
fn check(ok: i32) -> Result<(), Failure> {
    if ok == 0 {
        Err(error(unsafe { GetLastError() }))
    } else {
        Ok(())
    }
}
fn option(h: H, k: u32, v: u32) -> Result<(), Failure> {
    check(unsafe { WinHttpSetOption(h, k, (&v as *const u32).cast(), 4) })
}
#[derive(Default)]
struct Handles {
    session: H,
    connection: H,
    request: H,
}
impl Handles {
    fn open(&mut self, c: &Control, p: &Profile, m: Method, path: &str) -> Result<(), Failure> {
        let tls = p.origin.starts_with("https://");
        let port = p.port().ok_or(Failure::Permission)?;
        let verb = match m {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        };
        unsafe {
            self.session = WinHttpOpen(
                wide("ChainHub").as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                WINHTTP_FLAG_ASYNC,
            );
            if self.session.is_null() {
                return Err(Failure::Internal);
            }
            option(self.session, WINHTTP_OPTION_CONNECT_RETRIES, 1)?;
            self.connection = WinHttpConnect(self.session, wide("127.0.0.1").as_ptr(), port, 0);
            if self.connection.is_null() {
                return Err(Failure::Internal);
            }
            self.request = WinHttpOpenRequest(
                self.connection,
                wide(verb).as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_ESCAPE_DISABLE | if tls { WINHTTP_FLAG_SECURE } else { 0 },
            );
            let q = self.request;
            if q.is_null() {
                return Err(Failure::Internal);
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
            if tls {
                option(
                    q,
                    WINHTTP_OPTION_ENABLE_FEATURE,
                    WINHTTP_ENABLE_SSL_REVOCATION,
                )?
            }
            check(WinHttpSetOption(
                q,
                WINHTTP_OPTION_CONTEXT_VALUE,
                (&c.id as *const usize).cast(),
                size_of::<usize>() as u32,
            ))?;
            if install(q, Some(callback), END | SENT | HEAD | DATA | ERR | TLS, 0) == usize::MAX {
                return Err(Failure::Internal);
            }
        }
        Ok(())
    }
}
fn close(h: H) -> bool {
    h.is_null() || unsafe { WinHttpCloseHandle(h) != 0 }
}

fn single_header(q: H, field: u32) -> Result<Option<String>, Failure> {
    let mut index = 0;
    let mut value = None;
    loop {
        let mut buf = [0u16; 64];
        let mut size = size_of_val(&buf) as u32;
        if unsafe {
            WinHttpQueryHeaders(
                q,
                field,
                null(),
                buf.as_mut_ptr().cast(),
                &mut size,
                &mut index,
            )
        } == 0
        {
            if unsafe { GetLastError() } == ERROR_WINHTTP_HEADER_NOT_FOUND {
                return Ok(value);
            }
            return Err(Failure::Invalid);
        }
        if value.is_some() || size > 128 {
            return Err(Failure::Invalid);
        }
        value = Some(String::from_utf16(&buf[..size as usize / 2]).map_err(|_| Failure::Invalid)?);
    }
}
fn headers(q: H) -> Result<(u16, Option<usize>), Failure> {
    let mut code = 0u32;
    let mut len = 4;
    check(unsafe {
        WinHttpQueryHeaders(
            q,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut code as *mut u32).cast(),
            &mut len,
            null_mut(),
        )
    })?;
    if !(200..=599).contains(&code) {
        return Err(Failure::Invalid);
    }
    let length = single_header(q, WINHTTP_QUERY_CONTENT_LENGTH)?;
    let transfer = single_header(q, WINHTTP_QUERY_TRANSFER_ENCODING)?;
    if transfer.is_some_and(|s| !s.eq_ignore_ascii_case("chunked") || length.is_some()) {
        return Err(Failure::Invalid);
    }
    let expected = if let Some(n) = length {
        if !n.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Failure::Invalid);
        }
        let n = n.parse::<usize>().map_err(|_| Failure::Invalid)?;
        if n > 65536 {
            return Err(Failure::Size);
        }
        Some(n)
    } else {
        None
    };
    Ok((
        code as u16,
        if matches!(code, 204 | 304) {
            Some(0)
        } else {
            expected
        },
    ))
}
struct Exchange<'a> {
    control: &'a Control,
    rx: &'a mpsc::Receiver<Event>,
    q: H,
}
impl Exchange<'_> {
    fn wait(&self, want: u32) -> Result<u32, Failure> {
        self.control.check()?;
        let event = self
            .rx
            .recv_timeout(self.control.due.saturating_duration_since(Instant::now()))
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => Failure::Timeout,
                _ => Failure::Internal,
            })?;
        self.control.check()?;
        match event {
            Event::Stop => Err(Failure::Cancelled),
            Event::Io(h, _, _) if h != self.q as usize => Err(Failure::Internal),
            Event::Io(_, TLS, _) => Err(Failure::Tls),
            Event::Io(_, ERR, n) => Err(error(n)),
            Event::Io(_, kind, n) if kind == want => Ok(n),
            _ => Err(Failure::Internal),
        }
    }
    fn execute(&self, p: &Payload, buf: *mut u8) -> Result<u16, Failure> {
        let len = p.body.len() as u32;
        let data = if len == 0 {
            null()
        } else {
            p.body.as_ptr().cast()
        };
        let h = if p.headers.len() == 1 {
            null()
        } else {
            p.headers.as_ptr()
        };
        self.control.start()?;
        check(unsafe {
            WinHttpSendRequest(
                self.q,
                h,
                (p.headers.len() - 1) as u32,
                data,
                len,
                len,
                self.control.id,
            )
        })?;
        self.wait(SENT)?;
        check(unsafe { WinHttpReceiveResponse(self.q, null_mut()) })?;
        self.wait(HEAD)?;
        let (code, expected) = headers(self.q)?;
        let mut received = 0;
        loop {
            self.control.check()?;
            check(unsafe { WinHttpReadData(self.q, buf.cast(), 8192, null_mut()) })?;
            let n = self.wait(DATA)? as usize;
            received += n;
            if n > 8192 || received > 65536 {
                return Err(Failure::Size);
            }
            if n == 0 {
                if expected.is_some_and(|n| n != received) {
                    return Err(Failure::Invalid);
                }
                return if code < 300 {
                    Ok(code)
                } else {
                    Err(Failure::Status(code))
                };
            }
        }
    }
}
/// False means quarantine. Never deallocate memory still owned by WinHTTP.
pub(super) fn run(
    c: &Control,
    rx: mpsc::Receiver<Event>,
    p: &Profile,
    m: Method,
    payload: Payload,
) -> Result<bool, Failure> {
    let mut handles = Handles::default();
    if let Err(e) = handles.open(c, p, m, &payload.target) {
        c.complete(Err(e));
        return Ok(close(handles.request) && close(handles.connection) && close(handles.session));
    }
    let mut keep = ManuallyDrop::new(payload);
    let buffer = Box::into_raw(Box::new([0u8; 8192]));
    let q = handles.request;
    let outcome = Exchange {
        control: c,
        rx: &rx,
        q,
    }
    .execute(&keep, buffer.cast());
    c.complete(outcome);
    if !close(q) {
        return Ok(false);
    }
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Event::Io(h, END, _)) if h == q as usize => break,
            Ok(_) => continue,
            Err(_) => return Ok(false),
        }
    }
    // HANDLE_CLOSING is the final request notification; no callback reads
    // these allocations. The read buffer has no Rust references during I/O.
    unsafe {
        drop(Box::from_raw(buffer));
        ManuallyDrop::drop(&mut keep)
    }
    Ok(close(handles.connection) && close(handles.session))
}
