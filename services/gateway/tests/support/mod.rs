// Each test file uses a different part of these helpers, so every file sees the rest as unused.
#![allow(dead_code)]
#![cfg(test)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use common::auth::{
    AccessClaims, AccessTokenSigner, INTERNAL_AUTH_HEADER, InternalKey, Jwks, Role, StepUpClaims,
};
use common::events::Clock;
use gateway::config::{Config, Origins};
use gateway::domain::routes::Upstream;
use gateway::{App, Deps, build_app};
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub mod logs;
pub mod nats;

/// Longest a test waits for anything that should happen at once.
pub const WAIT: Duration = Duration::from_secs(10);
pub const START_UNIX: i64 = 1_800_000_000;

/// A clock that only moves when the test says so.
pub struct ManualClock(Mutex<OffsetDateTime>);

impl ManualClock {
    pub fn new() -> Self {
        Self(Mutex::new(
            OffsetDateTime::from_unix_timestamp(START_UNIX).unwrap(),
        ))
    }

    pub fn advance(&self, seconds: i64) {
        *self.0.lock().unwrap() += TimeDuration::seconds(seconds);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

pub fn internal_key() -> InternalKey {
    InternalKey::from_base64(&base64::engine::general_purpose::STANDARD.encode([9u8; 32])).unwrap()
}

/// Signs access tokens like identity does.
pub struct Signer {
    signer: AccessTokenSigner,
    clock: Arc<ManualClock>,
}

#[derive(Debug, Clone, Copy)]
pub struct Person {
    pub user: Uuid,
    pub session: Uuid,
    pub device: Uuid,
}

impl Person {
    pub fn new() -> Self {
        Self {
            user: Uuid::now_v7(),
            session: Uuid::now_v7(),
            device: Uuid::now_v7(),
        }
    }

    /// The same user on another device.
    pub fn other_device(&self) -> Self {
        Self {
            user: self.user,
            session: Uuid::now_v7(),
            device: Uuid::now_v7(),
        }
    }
}

impl Signer {
    pub fn new(seed: u8, clock: Arc<ManualClock>) -> Self {
        Self {
            signer: AccessTokenSigner::from_seed([seed; 32]),
            clock,
        }
    }

    pub fn jwks(&self) -> Jwks {
        self.signer.jwks()
    }

    pub fn claims(&self, person: Person, roles: Vec<Role>) -> AccessClaims {
        AccessClaims::issue(
            self.clock.now(),
            person.user,
            person.session,
            person.device,
            roles,
            vec![],
            Uuid::now_v7(),
        )
    }

    pub fn token(&self, person: Person) -> String {
        self.token_for(&self.claims(person, vec![Role::Learner]))
    }

    pub fn token_for(&self, claims: &AccessClaims) -> String {
        self.signer.sign(claims).unwrap()
    }

    /// The token of a staff member who has passed the second factor.
    pub fn staff_token(&self, person: Person, role: Role) -> String {
        let mut claims = self.claims(person, vec![role]);
        claims.mfa = true;
        self.token_for(&claims)
    }

    pub fn step_up_token(&self, person: Person) -> String {
        self.signer
            .sign_step_up(&StepUpClaims::issue(
                self.clock.now(),
                person.user,
                person.session,
            ))
            .unwrap()
    }
}

/// What a fake service saw.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub method: Method,
    pub path_and_query: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Recorded {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    pub fn headers_named(&self, name: &str) -> Vec<String> {
        self.headers
            .get_all(name)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_owned))
            .collect()
    }
}

type Responder = Box<dyn Fn(&Recorded) -> Response + Send + Sync>;

struct FakeState {
    requests: Mutex<Vec<Recorded>>,
    responder: Mutex<Option<Responder>>,
    jwks: Mutex<Option<Jwks>>,
    revoked: Mutex<Option<Vec<Value>>>,
    jwks_calls: AtomicUsize,
    list_calls: AtomicUsize,
    bad_service_calls: AtomicUsize,
    key: InternalKey,
    clock: Arc<ManualClock>,
}

/// A small service on a port of its own that records what it receives. With `jwks` and
/// `revoked` set it also answers the two internal calls of identity.
pub struct Fake {
    pub addr: SocketAddr,
    state: Arc<FakeState>,
    task: JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn fake_handler(State(state): State<Arc<FakeState>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = body
        .collect()
        .await
        .map(|c| c.to_bytes())
        .unwrap_or_default();
    let recorded = Recorded {
        method: parts.method,
        path_and_query: parts
            .uri
            .path_and_query()
            .map_or_else(String::new, |value| value.as_str().to_owned()),
        headers: parts.headers,
        body: bytes,
    };
    let path = recorded
        .path_and_query
        .split('?')
        .next()
        .unwrap_or_default();
    if matches!(path, "/internal/v1/jwks" | "/internal/v1/sessions/revoked")
        && let Some(token) = recorded.header(INTERNAL_AUTH_HEADER)
        && let Ok(claims) = state.key.verify(&token, state.clock.now())
        && claims.is_service_only()
        && claims.iss == "gateway"
    {
        return internal_answer(&state, path);
    }
    if path.starts_with("/internal/") {
        state.bad_service_calls.fetch_add(1, Ordering::SeqCst);
    }
    let answer = state
        .responder
        .lock()
        .unwrap()
        .as_ref()
        .map(|responder| responder(&recorded));
    state.requests.lock().unwrap().push(recorded);
    answer.unwrap_or_else(|| {
        (
            StatusCode::OK,
            [("content-type", "application/json")],
            r#"{"ok":true}"#,
        )
            .into_response()
    })
}

fn internal_answer(state: &FakeState, path: &str) -> Response {
    if path.ends_with("jwks") {
        state.jwks_calls.fetch_add(1, Ordering::SeqCst);
        return match state.jwks.lock().unwrap().as_ref() {
            Some(jwks) => axum::Json(jwks).into_response(),
            None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    }
    state.list_calls.fetch_add(1, Ordering::SeqCst);
    match state.revoked.lock().unwrap().as_ref() {
        Some(items) => axum::Json(json!({"items": items})).into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

impl Fake {
    pub async fn start(clock: Arc<ManualClock>) -> Self {
        let state = Arc::new(FakeState {
            requests: Mutex::new(Vec::new()),
            responder: Mutex::new(None),
            jwks: Mutex::new(None),
            revoked: Mutex::new(None),
            jwks_calls: AtomicUsize::new(0),
            list_calls: AtomicUsize::new(0),
            bad_service_calls: AtomicUsize::new(0),
            key: internal_key(),
            clock,
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = Router::new()
            .fallback(fake_handler)
            .with_state(state.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Self { addr, state, task }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.state.requests.lock().unwrap().clone()
    }

    pub fn last(&self) -> Recorded {
        self.requests().pop().expect("the fake got no request")
    }

    pub fn set_responder(&self, responder: impl Fn(&Recorded) -> Response + Send + Sync + 'static) {
        *self.state.responder.lock().unwrap() = Some(Box::new(responder));
    }

    pub fn set_jwks(&self, jwks: Option<Jwks>) {
        *self.state.jwks.lock().unwrap() = jwks;
    }

    /// `Some(list)` makes the revoked-sessions call answer; `None` makes it fail.
    pub fn set_revoked(&self, items: Option<Vec<Value>>) {
        *self.state.revoked.lock().unwrap() = items;
    }

    pub fn jwks_calls(&self) -> usize {
        self.state.jwks_calls.load(Ordering::SeqCst)
    }

    pub fn list_calls(&self) -> usize {
        self.state.list_calls.load(Ordering::SeqCst)
    }

    /// Calls to an `/internal/` path that did not carry the gateway's service token.
    pub fn bad_internal_calls(&self) -> usize {
        self.state.bad_service_calls.load(Ordering::SeqCst)
    }
}

pub fn revoked_item(person: Person, seconds_ago: i64, clock: &ManualClock) -> Value {
    let at = clock.now() - TimeDuration::seconds(seconds_ago);
    json!({
        "session_id": person.session,
        "user_id": person.user,
        "device_id": person.device,
        "revoked_at": at.format(&time::format_description::well_known::Rfc3339).unwrap(),
    })
}

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub bytes: Bytes,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }

    /// Asserts the reply is a problem with a trace id equal to the header, and returns its code.
    pub fn assert_problem(&self, status: u16) -> String {
        assert_eq!(self.status, status, "{}", self.text());
        assert_eq!(
            self.header("content-type").as_deref(),
            Some("application/problem+json"),
            "{}",
            self.text()
        );
        let body = self.json();
        let trace = self.header("x-trace-id").expect("no X-Trace-Id header");
        assert_eq!(body["trace_id"], trace);
        body["code"].as_str().unwrap_or_default().to_owned()
    }
}

pub struct Req {
    method: Method,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<Bytes>,
}

pub fn get(path: &str) -> Req {
    Req::new(Method::GET, path)
}

pub fn post(path: &str) -> Req {
    Req::new(Method::POST, path)
}

pub fn put(path: &str) -> Req {
    Req::new(Method::PUT, path)
}

pub fn delete(path: &str) -> Req {
    Req::new(Method::DELETE, path)
}

impl Req {
    pub fn new(method: Method, path: &str) -> Self {
        Self {
            method,
            path: path.to_owned(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn bearer(self, token: &str) -> Self {
        self.header("authorization", &format!("Bearer {token}"))
    }

    pub fn cookie(self, name: &str, value: &str) -> Self {
        self.header("cookie", &format!("{name}={value}"))
    }

    /// The headers the web app sends on a write.
    pub fn web(self) -> Self {
        self.header("x-requested-with", "ielts-web")
            .header("origin", "http://127.0.0.1:5173")
    }

    pub fn body(mut self, bytes: impl Into<Bytes>) -> Self {
        self.body = Some(bytes.into());
        self
    }

    pub fn json(self, value: &Value) -> Self {
        self.header("content-type", "application/json")
            .body(value.to_string())
    }

    fn into_http(self) -> axum::http::Request<Full<Bytes>> {
        let mut builder = axum::http::Request::builder()
            .method(self.method)
            .uri(&self.path);
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        builder
            .body(Full::new(self.body.unwrap_or_default()))
            .unwrap()
    }
}

pub type HttpClient = Client<HttpConnector, Full<Bytes>>;

pub fn http_client() -> HttpClient {
    Client::builder(TokioExecutor::new()).build(HttpConnector::new())
}

/// A request with a path that the HTTP library would refuse to build, written by hand.
pub async fn raw_request(
    addr: SocketAddr,
    method: &str,
    target: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut head = format!("{method} {target} HTTP/1.1\r\nHost: gateway\r\nConnection: close\r\n");
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut data = Vec::new();
    tokio::time::timeout(WAIT, stream.read_to_end(&mut data))
        .await
        .expect("no answer to a raw request")
        .unwrap();
    let split = data
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("no end of headers");
    let head_text = String::from_utf8_lossy(&data[..split]).into_owned();
    let mut lines = head_text.lines();
    let status: u16 = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .expect("no status line");
    let mut headers = HeaderMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && let (Ok(name), Ok(value)) = (
                axum::http::HeaderName::from_bytes(name.trim().as_bytes()),
                axum::http::HeaderValue::from_str(value.trim()),
            )
        {
            headers.append(name, value);
        }
    }
    Reply {
        status,
        headers,
        bytes: Bytes::copy_from_slice(&data[split + 4..]),
    }
}

/// The gateway under test with a fake service behind every route group.
pub struct Harness {
    pub app: App,
    pub addr: SocketAddr,
    pub clock: Arc<ManualClock>,
    pub signer: Signer,
    pub identity: Fake,
    pub content: Fake,
    pub practice: Fake,
    pub learning: Fake,
    pub ai_media: Fake,
    nats: Option<(String, String)>,
    client: HttpClient,
    server: JoinHandle<()>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

pub struct Options {
    pub configure: Box<dyn FnOnce(&mut Config)>,
    pub identity_jwks: bool,
    pub identity_list: bool,
    /// Sessions the identity fake lists as revoked, with how many seconds ago.
    pub revoked: Vec<(Person, i64)>,
    /// Broker URL and subject prefix, when the test needs events.
    pub nats: Option<(String, String)>,
}

impl Options {
    pub fn healthy() -> Self {
        Self {
            configure: Box::new(|_| {}),
            identity_jwks: true,
            identity_list: true,
            revoked: Vec::new(),
            nats: None,
        }
    }

    pub fn with_nats(mut self) -> Self {
        self.nats = Some(nats::Broker::new_prefix());
        self
    }

    pub fn revoked(mut self, person: Person, seconds_ago: i64) -> Self {
        self.revoked.push((person, seconds_ago));
        self
    }

    pub fn with(mut self, configure: impl FnOnce(&mut Config) + 'static) -> Self {
        self.configure = Box::new(configure);
        self
    }

    pub fn identity_list_down(mut self) -> Self {
        self.identity_list = false;
        self
    }

    pub fn identity_keys_down(mut self) -> Self {
        self.identity_jwks = false;
        self
    }
}

impl Harness {
    pub async fn start() -> Self {
        Self::start_with(Options::healthy()).await
    }

    pub async fn start_with(options: Options) -> Self {
        let clock = Arc::new(ManualClock::new());
        let signer = Signer::new(1, clock.clone());
        let identity = Fake::start(clock.clone()).await;
        let (content, practice, learning, ai_media) = (
            Fake::start(clock.clone()).await,
            Fake::start(clock.clone()).await,
            Fake::start(clock.clone()).await,
            Fake::start(clock.clone()).await,
        );
        identity.set_jwks(options.identity_jwks.then(|| signer.jwks()));
        identity.set_revoked(options.identity_list.then(|| {
            options
                .revoked
                .iter()
                .map(|(person, ago)| revoked_item(*person, *ago, &clock))
                .collect()
        }));
        let mut config = Config::new(internal_key(), Origins::Loopback);
        config.set_url(Upstream::Identity, Some(identity.url()));
        config.set_url(Upstream::Content, Some(content.url()));
        config.set_url(Upstream::Practice, Some(practice.url()));
        config.set_url(Upstream::Learning, Some(learning.url()));
        config.set_url(Upstream::AiMedia, Some(ai_media.url()));
        config.timeouts.retry_interval = Duration::from_millis(40);
        config.timeouts.total = Duration::from_secs(5);
        config.client_ip_header = Some(axum::http::HeaderName::from_static("x-test-ip"));
        if let Some((url, prefix)) = &options.nats {
            config.nats_url = Some(url.clone());
            config.subject_prefix = Some(prefix.clone());
        }
        (options.configure)(&mut config);
        let app = build_app(
            config,
            Deps {
                clock: clock.clone(),
            },
        )
        .await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = app.router();
        let server = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        Self {
            nats: options.nats.clone(),
            app,
            addr,
            clock,
            signer,
            identity,
            content,
            practice,
            learning,
            ai_media,
            client: http_client(),
            server,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// A publisher on the subjects this gateway listens to (needs `Options::with_nats`).
    pub async fn broker(&self) -> nats::Broker {
        let (url, prefix) = self.nats.clone().expect("the test did not ask for NATS");
        nats::Broker::connect(&url, &prefix, self.clock.clone()).await
    }

    pub async fn send(&self, request: Req) -> Reply {
        let mut request = request;
        request.path = self.url(&request.path);
        let response = tokio::time::timeout(WAIT, self.client.request(request.into_http()))
            .await
            .expect("the gateway did not answer in time")
            .expect("request failed");
        let (parts, body) = response.into_parts();
        let bytes = tokio::time::timeout(WAIT, body.collect())
            .await
            .expect("the body did not end in time")
            .expect("body failed")
            .to_bytes();
        Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            bytes,
        }
    }

    pub async fn raw(&self, method: &str, target: &str, extra: &[(&str, &str)]) -> Reply {
        raw_request(self.addr, method, target, extra).await
    }

    /// A signed-in request for `person`.
    pub fn as_person(&self, request: Req, person: Person) -> Req {
        request.bearer(&self.signer.token(person))
    }

    /// A request of an admin who has passed the second factor.
    pub fn as_admin(&self, request: Req, person: Person) -> Req {
        request.bearer(&self.signer.staff_token(person, Role::Admin))
    }

    pub async fn open_stream(&self, request: Req) -> Stream {
        let mut request = request;
        request.path = self.url(&request.path);
        let response = tokio::time::timeout(WAIT, self.client.request(request.into_http()))
            .await
            .expect("the stream did not open in time")
            .expect("request failed");
        let (parts, body) = response.into_parts();
        Stream {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: Body::new(body),
            buffer: String::new(),
        }
    }

    /// Request counts of the five fakes: identity, content, practice, learning, ai-media.
    pub fn counts(&self) -> [usize; 5] {
        [
            self.identity.requests().len(),
            self.content.requests().len(),
            self.practice.requests().len(),
            self.learning.requests().len(),
            self.ai_media.requests().len(),
        ]
    }

    /// Waits until the identity fake has been asked for the revoked list and the gateway took it.
    pub async fn wait_for_list(&self) {
        assert!(
            self.app.wait_for_revocation_list(WAIT).await,
            "the revoked list was never loaded"
        );
    }
}

/// One event of the stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub id: String,
    pub name: String,
    pub data: Value,
}

/// An open event stream.
pub struct Stream {
    pub status: u16,
    pub headers: HeaderMap,
    body: Body,
    buffer: String,
}

pub enum Piece {
    Event(Event),
    Comment(String),
    Closed,
}

impl Stream {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }

    /// The next frame (event or comment), or `Closed` when the stream ended.
    pub async fn next_piece(&mut self, limit: Duration) -> Piece {
        loop {
            if let Some(end) = self.buffer.find("\n\n") {
                let frame: String = self.buffer.drain(..end + 2).collect();
                return parse_frame(frame.trim_end_matches('\n'));
            }
            match tokio::time::timeout(limit, self.body.frame()).await {
                Err(_) => panic!("nothing arrived on the stream in {limit:?}"),
                Ok(None | Some(Err(_))) => return Piece::Closed,
                Ok(Some(Ok(frame))) => {
                    if let Some(data) = frame.data_ref() {
                        self.buffer.push_str(&String::from_utf8_lossy(data));
                    }
                }
            }
        }
    }

    /// The next piece of the body as it arrives (for plain streamed answers).
    pub async fn read_chunk(&mut self) -> Option<Bytes> {
        loop {
            let frame = tokio::time::timeout(WAIT, self.body.frame())
                .await
                .expect("the body stalled")?
                .ok()?;
            if let Ok(data) = frame.into_data() {
                return Some(data);
            }
        }
    }

    /// The next real event; comments (heartbeats) are skipped.
    pub async fn next_event(&mut self) -> Event {
        loop {
            match self.next_piece(WAIT).await {
                Piece::Event(event) => return event,
                Piece::Comment(_) => {}
                Piece::Closed => panic!("the stream was closed"),
            }
        }
    }

    /// True when nothing but comments arrives for `quiet`.
    pub async fn stays_quiet(&mut self, quiet: Duration) -> bool {
        loop {
            let waited = tokio::time::timeout(quiet, self.next_frame_text()).await;
            match waited {
                Err(_) => return true,
                Ok(Piece::Comment(_)) => {}
                Ok(_) => return false,
            }
        }
    }

    async fn next_frame_text(&mut self) -> Piece {
        loop {
            if let Some(end) = self.buffer.find("\n\n") {
                let frame: String = self.buffer.drain(..end + 2).collect();
                return parse_frame(frame.trim_end_matches('\n'));
            }
            match self.body.frame().await {
                None | Some(Err(_)) => return Piece::Closed,
                Some(Ok(frame)) => {
                    if let Some(data) = frame.data_ref() {
                        self.buffer.push_str(&String::from_utf8_lossy(data));
                    }
                }
            }
        }
    }

    /// True when the server ended the stream.
    pub async fn is_closed(&mut self) -> bool {
        loop {
            match self.next_piece(WAIT).await {
                Piece::Closed => return true,
                Piece::Event(_) => return false,
                Piece::Comment(_) => {}
            }
        }
    }
}

fn parse_frame(frame: &str) -> Piece {
    if frame.starts_with(':') {
        return Piece::Comment(frame.to_owned());
    }
    let mut fields: HashMap<&str, &str> = HashMap::new();
    for line in frame.lines() {
        if let Some((name, value)) = line.split_once(": ") {
            fields.insert(name, value);
        }
    }
    Piece::Event(Event {
        id: fields.get("id").copied().unwrap_or_default().to_owned(),
        name: fields.get("event").copied().unwrap_or_default().to_owned(),
        data: serde_json::from_str(fields.get("data").copied().unwrap_or("null")).unwrap(),
    })
}

/// Tries `attempt` until it says `true`, for at most [`WAIT`]. For things that happen in the
/// background and have no signal to wait on.
pub async fn eventually<F, Fut>(what: &str, mut attempt: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        if attempt().await {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "gave up waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
