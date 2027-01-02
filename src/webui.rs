mod api;
pub(crate) use api::editor_fields;
#[cfg(test)]
mod api_tests;

use super::{Notifications, WEB_ERROR, core::Status};
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, Response},
    routing::{get, post},
};
use chainhub::startup;
use hyper::server::conn::http1;
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use std::{
    io,
    net::Ipv4Addr,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
#[cfg(test)]
use tokio::net::TcpListener;
use tokio::{sync::mpsc, task::JoinSet, time::timeout};
use windows_sys::{
    Win32::UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL},
    },
    w,
};

pub(super) struct Server {
    open: mpsc::Sender<()>,
    worker: thread::JoinHandle<()>,
}

impl Server {
    pub fn open(
        slot: &mut Option<Self>,
        gui: Arc<Notifications>,
        status: Arc<Status>,
        commands: mpsc::Sender<startup::Request>,
    ) -> io::Result<()> {
        if let Some(server) = slot {
            match server.open.try_send(()) {
                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => return Ok(()),
                Err(mpsc::error::TrySendError::Closed(_)) => {}
            }
        }
        let (open, requests) = mpsc::channel(1);
        let worker = thread::Builder::new()
            .name("ChainHub WebUI".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build()
                    .and_then(|rt| {
                        let api = api::Api::new(status, commands, startup::folder()?);
                        let result = rt.block_on(serve(requests, &gui, api.clone()));
                        api.stop_updates();
                        // A pending read-only file operation must not delay tray Exit.
                        rt.shutdown_background();
                        result
                    });
                if result.is_err() {
                    notify_error(&gui, false);
                }
            })?;
        *slot = Some(Self { open, worker });
        Ok(())
    }

    pub fn shutdown(self) {
        drop(self.open);
        // Browser launch is independent: no waiting on the shell or HTTP clients.
        let _ = self.worker.join();
    }
}

fn notify_error(gui: &Notifications, browser: bool) {
    gui.post(|hwnd| unsafe { PostMessageW(hwnd, WEB_ERROR, browser as usize, 0) != 0 });
}

fn launch(url: &str, gui: &Arc<Notifications>) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
    let target = gui.clone();
    let result = thread::Builder::new()
        .name("ChainHub Browser".into())
        .spawn(move || {
            let result = unsafe {
                ShellExecuteW(
                    ptr::null_mut(),
                    w!("open"),
                    wide.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result as isize <= 32 {
                notify_error(&target, true);
            }
            BUSY.store(false, Ordering::Release);
        });
    if result.is_err() {
        BUSY.store(false, Ordering::Release);
        notify_error(gui, true);
    }
}

struct Session {
    host: String,
    origin: String,
    bearer: String,
}

async fn serve(
    mut requests: mpsc::Receiver<()>,
    gui: &Arc<Notifications>,
    api: api::Api,
) -> io::Result<()> {
    let mut bound = None;
    for _ in 0..16 {
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.bind((Ipv4Addr::LOCALHOST, 0).into())?;
        if let Some(lease) = chainhub::config::http::management_port(socket.local_addr()?.port()) {
            bound = Some((lease, socket.listen(128)?));
            break;
        }
    }
    let (_lease, listener) =
        bound.ok_or_else(|| io::Error::other("management port unavailable"))?;
    let host = listener.local_addr()?.to_string();
    let origin = format!("http://{host}");
    let token = uuid::Uuid::new_v4();
    let url = format!("{origin}/#{token}");
    let app = router(
        Arc::new(Session {
            host,
            origin,
            bearer: format!("Bearer {token}"),
        }),
        api,
    );
    let mut clients = JoinSet::new();
    if !requests.is_closed() {
        launch(&url, gui);
    }
    loop {
        tokio::select! {
            biased;
            request = requests.recv() => {
                if request.is_none() || requests.is_closed() {
                    // Dropping the JoinSet cancels even half-open connections.
                    return Ok(());
                }
                launch(&url, gui);
            }
            _ = clients.join_next(), if !clients.is_empty() => {}
            accepted = listener.accept(), if clients.len() < 16 => {
                let (stream, _) = accepted?;
                let service = TowerToHyperService::new(app.clone());
                clients.spawn(async move {
                    let connection = http1::Builder::new()
                        .keep_alive(false)
                        .max_headers(64)
                        .max_buf_size(32 * 1024)
                        .serve_connection(TokioIo::new(stream), service);
                    let _ = timeout(Duration::from_secs(10), connection).await;
                });
            }
        }
    }
}

fn router(session: Arc<Session>, api: api::Api) -> Router {
    editor(session, api.routes(), EDITOR_JS)
}
const EDITOR_JS: &str = concat!(
    "const format = 'http_v1';\n",
    include_str!("../assets/icons/web.js"),
    include_str!("webui/app.js")
);
fn editor(session: Arc<Session>, routes: Router, app: &'static str) -> Router {
    let public = Router::new()
        .route("/", get(async || Html(include_str!("webui/entry.html"))))
        .route(
            "/favicon.png",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../assets/brand/favicon.png").as_slice(),
                )
            }),
        )
        .route(
            "/about.png",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../assets/brand/about.png").as_slice(),
                )
            }),
        )
        .route(
            "/entry.js",
            get(async || {
                script(concat!(
                    include_str!(concat!(env!("OUT_DIR"), "/entry-dictionary.js")),
                    include_str!("webui/entry.js")
                ))
            }),
        )
        .route(
            "/i18n.js",
            get(async || script(include_str!("webui/i18n.js"))),
        )
        .route(
            "/language.js",
            get(async || script(include_str!("webui/language.js"))),
        )
        .route(
            "/messages.js",
            get(async || script(include_str!("webui/messages.js"))),
        )
        .route(
            "/ja.json",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("webui/ja.json"),
                )
            }),
        )
        .route(
            "/en.json",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("webui/en.json"),
                )
            }),
        )
        .route("/app.js", get(async move || script(app)))
        .route(
            "/folders.js",
            get(async || script(include_str!("webui/folders.js"))),
        )
        .route(
            "/inputs.js",
            get(async || script(include_str!("webui/inputs.js"))),
        )
        .route(
            "/monitor.js",
            get(async || script(include_str!("webui/monitor.js"))),
        )
        .route(
            "/http.js",
            get(async || script(include_str!("webui/http.js"))),
        )
        .route(
            "/http-catalog.js",
            get(async || script(include_str!("webui/http-catalog.js"))),
        )
        .route(
            "/vlc.json",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("webui/vlc.json"),
                )
            }),
        )
        .route(
            "/keyboard.js",
            get(async || script(include_str!("webui/keyboard.js"))),
        )
        .route(
            "/routes.js",
            get(async || script(include_str!("webui/routes.js"))),
        )
        .route(
            "/values.js",
            get(async || script(include_str!("webui/values.js"))),
        )
        .route(
            "/obs.js",
            get(async || script(include_str!("webui/obs.js"))),
        )
        .route(
            "/chain-file.js",
            get(async || script(include_str!("webui/chain-file.js"))),
        )
        .route(
            "/config.js",
            get(async || script(include_str!("webui/config.js"))),
        )
        .route(
            "/osc-catalog.js",
            get(async || script(include_str!("webui/osc-catalog.js"))),
        )
        .route(
            "/osc-picker.js",
            get(async || script(include_str!("webui/osc-picker.js"))),
        )
        .route(
            "/style.css",
            get(async || {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    concat!(
                        include_str!("webui/style.css"),
                        "\n",
                        include_str!("webui/monitor.css")
                    ),
                )
            }),
        );
    let private = routes
        .route(
            "/session",
            post(async || Html(include_str!("webui/index.html"))),
        )
        .route_layer(middleware::from_fn_with_state(
            session.clone(),
            authenticate,
        ));
    public
        .merge(private)
        .layer(middleware::from_fn_with_state(session, local_only))
}
#[cfg(test)]
pub(crate) fn isolated_editor(host: String, token: uuid::Uuid, routes: Router) -> Router {
    editor(
        Arc::new(Session {
            origin: format!("http://{host}"),
            host,
            bearer: format!("Bearer {token}"),
        }),
        routes,
        EDITOR_JS,
    )
}

fn script(source: &'static str) -> impl axum::response::IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        source,
    )
}

fn matches_one(headers: &HeaderMap, name: header::HeaderName, expected: &str) -> bool {
    let mut values = headers.get_all(name).iter();
    values.next().is_some_and(|v| v == expected) && values.next().is_none()
}

async fn local_only(
    State(session): State<Arc<Session>>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let headers = request.headers();
    // Only origin-form requests are supported.
    if request.uri().authority().is_some()
        || !matches_one(headers, header::HOST, &session.host)
        || (headers.contains_key(header::ORIGIN)
            && !matches_one(headers, header::ORIGIN, &session.origin))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let post_body = matches!(
        request.uri().path(),
        api::LANGUAGE | api::CHAIN_FILE | api::FOLDERS | api::CHECK_UPDATE
    ) && request.method() == axum::http::Method::POST;
    if !post_body
        && !api::takes_body(request.uri().path())
        && (headers.contains_key(header::TRANSFER_ENCODING)
            || (headers.contains_key(header::CONTENT_LENGTH)
                && !matches_one(headers, header::CONTENT_LENGTH, "0")))
    {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let mut response = next.run(request).await;
    let out = response.headers_mut();
    out.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    out.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    out.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    out.insert(
        header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; \
             base-uri 'none'; object-src 'none'; form-action 'none'",
        ),
    );
    Ok(response)
}

async fn authenticate(
    State(session): State<Arc<Session>>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    // Browsers normally omit Origin on same-origin GET. local_only checks it
    // whenever present; require it unconditionally for POST.
    if request.method() != axum::http::Method::GET
        && !matches_one(request.headers(), header::ORIGIN, &session.origin)
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if !matches_one(request.headers(), header::AUTHORIZATION, &session.bearer) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use hyper::service::Service;

    #[tokio::test]
    async fn session_requires_local_host_origin_and_current_token() {
        let host = "127.0.0.1:54321";
        let origin = "http://127.0.0.1:54321";
        let token = "Bearer current";
        let api = api::Api::new(Status::new(|| {}), mpsc::channel(1).0, std::env::temp_dir());
        let service = TowerToHyperService::new(router(
            Arc::new(Session {
                host: host.into(),
                origin: origin.into(),
                bearer: token.into(),
            }),
            api,
        ));
        for (authority, source, auth, expected) in [
            (host, Some(origin), Some(token), 200),
            ("localhost:54321", Some(origin), Some(token), 403),
            (host, None, Some(token), 403),
            (host, Some("http://127.0.0.1:54322"), Some(token), 403),
            (host, Some(origin), None, 401),
            (host, Some(origin), Some("Bearer previous"), 401),
        ] {
            let mut req = Request::post("/session").header(header::HOST, authority);
            if let Some(value) = source {
                req = req.header(header::ORIGIN, value);
            }
            if let Some(value) = auth {
                req = req.header(header::AUTHORIZATION, value);
            }
            let response = service
                .call(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            assert!(
                !response
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
        }
    }
}
