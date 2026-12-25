use super::*;
use futures_util::{Sink, SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use std::{future::poll_fn, pin::Pin};
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Error, Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

pub(super) type Socket = WebSocketStream<TcpStream>;
pub(super) const PROTOCOL: &str = "obswebsocket.json";

pub(super) fn transport(error: Error) -> Failure {
    match error {
        Error::Capacity(_) | Error::WriteBufferFull(_) => Failure::TooLarge,
        Error::Protocol(_) | Error::Utf8(_) => Failure::Malformed,
        _ => Failure::Transport,
    }
}

pub(super) fn message(value: Message) -> Result<Option<String>, Failure> {
    match value {
        Message::Text(text) => Ok(Some(text.to_string())),
        Message::Ping(_) | Message::Pong(_) => Ok(None),
        Message::Close(Some(frame)) => Err(Failure::Close(frame.code.into())),
        Message::Close(None) => Err(Failure::Transport),
        _ => Err(Failure::Malformed),
    }
}

async fn text(socket: &mut Socket) -> Result<String, Failure> {
    loop {
        let msg = socket
            .next()
            .await
            .ok_or(Failure::Transport)?
            .map_err(transport)?;
        if let Some(text) = message(msg)? {
            return Ok(text);
        }
    }
}

#[derive(Deserialize)]
struct Packet<T> {
    op: u8,
    d: T,
}

fn parse<T: serde::de::DeserializeOwned>(text: &str, op: u8) -> Result<T, Failure> {
    let packet: Packet<T> = serde_json::from_str(text).map_err(|_| Failure::Malformed)?;
    if packet.op != op {
        return Err(Failure::Malformed);
    }
    Ok(packet.d)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hello {
    #[serde(rename = "obsWebSocketVersion")]
    version: String,
    rpc_version: u32,
    #[serde(default, deserialize_with = "required_auth")]
    authentication: Option<Auth>,
}

fn required_auth<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Auth>, D::Error> {
    Auth::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct Auth {
    salt: String,
    challenge: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identified {
    negotiated_rpc_version: u32,
}

async fn identify(socket: &mut Socket, config: &Connection) -> Result<(), Failure> {
    let hello: Hello = parse(&text(socket).await?, 0)?;
    if !hello.version.starts_with("5.") || hello.rpc_version < 1 {
        return Err(Failure::Unsupported);
    }
    let identify = if let Some(auth) = hello.authentication {
        if auth.salt.is_empty() || auth.challenge.is_empty() {
            return Err(Failure::Malformed);
        }
        let password = config.password.clone().ok_or(Failure::PasswordRequired)?;
        let value = secret::response(config.endpoint, password, auth.salt, auth.challenge).await?;
        // Base64 contains no JSON metacharacters. Transfer the only serialized
        // copy to tungstenite, without retaining the response in a JSON tree.
        format!(
            r#"{{"op":1,"d":{{"rpcVersion":1,"eventSubscriptions":0,"authentication":"{}"}}}}"#,
            value.encoded()
        )
    } else {
        json!({"op":1,"d":{"rpcVersion":1,"eventSubscriptions":0}}).to_string()
    };
    socket
        .send(Message::text(identify))
        .await
        .map_err(transport)?;
    let result: Identified = parse(&text(socket).await?, 2)?;
    if result.negotiated_rpc_version != 1 {
        return Err(Failure::Unsupported);
    }
    Ok(())
}

pub(super) async fn connect(
    config: &Connection,
    identifying: impl FnOnce(),
) -> Result<Socket, Failure> {
    if config.password.as_ref().is_some_and(Protected::malformed) {
        return Err(Failure::InvalidBlob);
    }
    let ip = config.endpoint.ip();
    if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || config.endpoint.port() == 0
    {
        return Err(Failure::InvalidEndpoint);
    }
    let phase = Duration::from_secs(2);
    timeout(Duration::from_secs(5), async {
        let stream = timeout(phase, TcpStream::connect(config.endpoint))
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Transport)?;
        let mut request = format!("ws://{}/", config.endpoint)
            .into_client_request()
            .map_err(|_| Failure::InvalidEndpoint)?;
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", PROTOCOL.parse().unwrap());
        let limits = WebSocketConfig::default()
            .read_buffer_size(8192)
            .write_buffer_size(8192)
            .max_write_buffer_size(2 * MIB)
            .max_frame_size(Some(MIB))
            .max_message_size(Some(MIB));
        let (mut socket, _) = timeout(
            phase,
            client_async_with_config(request, stream, Some(limits)),
        )
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|e| match e {
            Error::Protocol(_) | Error::Http(_) | Error::HttpFormat(_) => Failure::Unsupported,
            _ => transport(e),
        })?;
        identifying();
        timeout(phase, identify(&mut socket, config))
            .await
            .map_err(|_| Failure::Timeout)??;
        Ok(socket)
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

pub(super) struct Frame {
    list: Option<List>,
    id: Uuid,
    kind: &'static str,
    modifying: bool,
    message: Option<Message>,
}

impl Frame {
    fn new(kind: &'static str, modifying: bool, data: Option<Value>) -> Result<Self, Failure> {
        let id = Uuid::new_v4();
        let mut body = json!({"op":6,"d":{"requestId":id,"requestType":kind}});
        if let Some(value) = data {
            body["d"]["requestData"] = value;
        }
        let text = body.to_string();
        if text.len() > MIB {
            return Err(Failure::TooLarge);
        }
        Ok(Self {
            list: None,
            id,
            kind,
            modifying,
            message: Some(Message::text(text)),
        })
    }

    pub(super) fn first(operation: &Operation) -> Result<Self, Failure> {
        match operation {
            Operation::Item {
                container,
                id,
                enabled,
            } => Self::new(
                "SetSceneItemEnabled",
                true,
                Some(json!({"sceneName":container,"sceneItemId":id,"sceneItemEnabled":enabled})),
            ),
            Operation::Mute(name, muted) => Self::new(
                "SetInputMute",
                true,
                Some(json!({"inputName":name,"inputMuted":muted})),
            ),
            Operation::ToggleMute(name) => {
                Self::new("ToggleInputMute", true, Some(json!({"inputName":name})))
            }
            Operation::Volume(name, db) => Self::new(
                "SetInputVolume",
                true,
                Some(json!({"inputName":name,"inputVolumeDb":db})),
            ),
            Operation::AdjustVolume(name, _) => {
                Self::new("GetInputVolume", false, Some(json!({"inputName":name})))
            }
            Operation::Media(name, action) => {
                let suffix = match action {
                    Media::Restart => "RESTART",
                    Media::Stop => "STOP",
                    Media::Pause => "PAUSE",
                    Media::Play => "PLAY",
                    Media::Next => "NEXT",
                    Media::Previous => "PREVIOUS",
                };
                Self::new(
                    "TriggerMediaInputAction",
                    true,
                    Some(
                        json!({"inputName":name,"mediaAction":format!("OBS_WEBSOCKET_MEDIA_INPUT_ACTION_{suffix}")}),
                    ),
                )
            }
            Operation::Output(output) => Self::new(output.request(), true, None),
            Operation::Program(name) => Self::new(
                "SetCurrentProgramScene",
                true,
                Some(json!({"sceneName":name})),
            ),
            Operation::List(list) => {
                let mut frame = Self::new(
                    list.request(),
                    false,
                    list.container().map(|name| json!({"sceneName":name})),
                )?;
                frame.list = Some(list.clone());
                Ok(frame)
            }
            Operation::ToggleItem { container, id } => Self::new(
                "GetSceneItemEnabled",
                false,
                Some(json!({"sceneName":container,"sceneItemId":id})),
            ),
        }
    }
}

#[derive(Deserialize)]
struct Status {
    result: bool,
    code: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    request_id: String,
    request_type: String,
    request_status: Status,
    response_data: Option<Box<RawValue>>,
    #[serde(skip)]
    candidates: Option<CandidateBatch>,
}

pub(super) fn response(text: &str) -> Result<(), Failure> {
    decode(text).map(drop)
}

fn decode(text: &str) -> Result<Response, Failure> {
    let r: Response = parse(text, 7)?;
    if r.request_status.result != (r.request_status.code == 100) {
        return Err(Failure::Malformed);
    }
    Ok(r)
}

async fn receive(
    socket: &mut Socket,
    frame: &Frame,
    register: Option<&Register>,
    recent: Option<&VecDeque<Uuid>>,
) -> Result<Response, Failure> {
    static PARSER: Semaphore = Semaphore::const_new(1);
    loop {
        let body = text(socket).await?;
        let id = frame.id;
        let kind = frame.kind;
        let list = frame.list.clone();
        let offload = body.len() > 8192 || list.is_some();
        let parse_reply = move || {
            let mut reply = decode(&body)?;
            if reply.request_id != id.to_string() {
                return Ok(Err(reply.request_id));
            }
            if reply.request_type != kind {
                return Err(Failure::Malformed);
            }
            if let Some(list) = list
                && reply.request_status.result
            {
                reply.candidates = reply
                    .response_data
                    .take()
                    .and_then(|data| list.parse(&data).ok());
            }
            Ok(Ok(reply))
        };
        let reply = if offload {
            let slot = PARSER.acquire().await.map_err(|_| Failure::Lost)?;
            tokio::task::spawn_blocking(move || {
                let _slot = slot;
                parse_reply()
            })
            .await
            .map_err(|_| Failure::Lost)??
        } else {
            parse_reply()?
        };
        match reply {
            Ok(reply) => {
                if let Some(r) = register {
                    r.lock().unwrap().unmatched = false;
                }
                return Ok(reply);
            }
            Err(other) => {
                if let Some(r) = register
                    && !recent.is_some_and(|ids| {
                        Uuid::parse_str(&other).is_ok_and(|id| id != frame.id && ids.contains(&id))
                    })
                {
                    r.lock().unwrap().unmatched = true;
                }
            }
        }
    }
}

// The only entry point for production request writes. apply/shutdown/cancel
// invalidate this same registration. The caller has already polled readiness.
pub(super) fn begin(
    socket: &mut Socket,
    frame: &mut Frame,
    register: &Register,
    start_by: Instant,
    until: Instant,
) -> Result<Option<Instant>, Failure> {
    let mut p = register.lock().unwrap();
    if p.reply.is_none() {
        return Ok(None);
    }
    let now = Instant::now();
    if now >= start_by {
        p.fail(Failure::Timeout);
        return Ok(None);
    }
    p.request = Some((frame.id, frame.kind));
    p.modifying = frame.modifying;
    p.stage = Stage::Started;
    // WouldBlock is accepted into tungstenite's buffer. An error may also
    // follow a partial write, so do not roll back the stage on error.
    Pin::new(socket)
        .start_send(frame.message.take().unwrap())
        .map_err(transport)?;
    Ok(Some(until.min(now + REQUEST)))
}

/// `None` means cancellation or expiry before the first byte could be offered.
async fn exchange(
    socket: &mut Socket,
    frame: &mut Frame,
    register: &Register,
    start_by: Instant,
    until: Instant,
    recent: &mut VecDeque<Uuid>,
) -> Result<Option<Response>, Failure> {
    let ready = poll_fn(|cx| Pin::new(&mut *socket).poll_ready(cx));
    match timeout_at(start_by, ready).await {
        Err(_) => {
            register.lock().unwrap().fail(Failure::Timeout);
            return Ok(None);
        }
        Ok(result) => result.map_err(transport)?,
    }
    let Some(deadline) = begin(socket, frame, register, start_by, until)? else {
        return Ok(None);
    };
    // One in-flight frame per connection. Retain only IDs, across reconnects.
    if recent.len() == 32 {
        recent.pop_front();
    }
    recent.push_back(frame.id);
    let result = timeout_at(deadline, async {
        socket.flush().await.map_err(transport)?;
        register.lock().unwrap().stage = Stage::Awaiting;
        receive(socket, frame, Some(register), Some(recent)).await
    })
    .await
    .map_err(|_| Failure::Timeout)??;
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    Ok(Some(result))
}

pub(super) async fn execute(
    socket: &mut Socket,
    job: &mut Job,
    recent: &mut VecDeque<Uuid>,
) -> Result<(), Failure> {
    let mut start_by = job.start_by;
    loop {
        let Some(reply) = exchange(
            socket,
            &mut job.first,
            &job.register,
            start_by,
            job.until,
            recent,
        )
        .await?
        else {
            return Ok(());
        };
        if !reply.request_status.result {
            job.register
                .lock()
                .unwrap()
                .finish(Outcome::Rejected(reply.request_status.code), None);
            return Ok(());
        }
        if job.first.list.is_some() && reply.candidates.is_none() {
            job.register.lock().unwrap().fail(Failure::Malformed);
            return Ok(());
        }
        if !job.first.modifying && job.first.list.is_none() {
            #[derive(Deserialize)]
            struct Enabled {
                #[serde(rename = "sceneItemEnabled")]
                enabled: bool,
            }
            let data = reply.response_data.ok_or(Failure::Malformed)?;
            let set = match &job.operation {
                Operation::ToggleItem { container, id } => {
                    let value: Enabled =
                        serde_json::from_str(data.get()).map_err(|_| Failure::Malformed)?;
                    Operation::Item {
                        container: container.clone(),
                        id: *id,
                        enabled: !value.enabled,
                    }
                }
                Operation::AdjustVolume(name, delta) => {
                    #[derive(Deserialize)]
                    struct Current {
                        #[serde(rename = "inputVolumeDb")]
                        db: f64,
                    }
                    let current: Current =
                        serde_json::from_str(data.get()).map_err(|_| Failure::Malformed)?;
                    if !current.db.is_finite() {
                        return Err(Failure::Malformed);
                    }
                    Operation::Volume(name.clone(), (current.db + delta).clamp(-100.0, 26.0))
                }
                _ => unreachable!(),
            };
            {
                let mut p = job.register.lock().unwrap();
                if p.reply.is_none() {
                    return Ok(());
                }
                p.stage = Stage::Unsent;
                p.request = None;
            }
            job.first = Frame::first(&set)?;
            start_by = job.until;
            // Let the core process already pending Stop/Restart notifications
            // before rechecking the same registration at the Set boundary.
            tokio::task::yield_now().await;
            continue;
        }
        job.register
            .lock()
            .unwrap()
            .finish(Outcome::Success, reply.candidates);
        return Ok(());
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    #[serde(skip)]
    pub info_error: Option<Failure>,
    pub obs_version: Option<String>,
    pub obs_web_socket_version: Option<String>,
    pub rpc_version: Option<u32>,
    pub available_requests: Option<Vec<String>>,
}

pub(super) async fn probe(config: Connection) -> Result<Version, Failure> {
    timeout(Duration::from_secs(8), async {
        let mut socket = connect(&config, || {}).await?;
        let mut frame = Frame::new("GetVersion", false, None)?;
        timeout(REQUEST, async {
            socket
                .send(frame.message.take().unwrap())
                .await
                .map_err(transport)?;
            let r = receive(&mut socket, &frame, None, None).await?;
            if !r.request_status.result {
                return Ok(Version {
                    info_error: Some(Failure::Status(r.request_status.code)),
                    ..Default::default()
                });
            }
            Ok(
                serde_json::from_str(r.response_data.as_ref().map_or("{}", |v| v.get()))
                    .unwrap_or_else(|_| Version {
                        info_error: Some(Failure::Malformed),
                        ..Default::default()
                    }),
            )
        })
        .await
        .map_err(|_| Failure::Timeout)?
    })
    .await
    .map_err(|_| Failure::Timeout)?
}
