use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::HeaderMap;
use reqwest::{Client, Method, StatusCode};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use writer::config::Config;
use writer::crdt;
use writer::{build_app, build_state, spawn_background_tasks};
use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact, Update};

const B64: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;
const WAIT: Duration = Duration::from_secs(5);

struct TestServer {
    base: String,
    ws_base: String,
    data_dir: PathBuf,
    shutdown: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    _dir: TempDir,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

async fn start_server() -> TestServer {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = Config::for_tests(dir.path().to_path_buf());
    let state = build_state(config).await.expect("build state");
    spawn_background_tasks(state.clone());
    let app = build_app(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = shutdown_rx.await;
        })
        .await;
    });
    TestServer {
        base: format!("http://{addr}"),
        ws_base: format!("ws://{addr}"),
        data_dir: dir.path().to_path_buf(),
        shutdown: Some(shutdown_tx),
        task,
        _dir: dir,
    }
}

#[derive(Clone)]
struct Browser {
    client: Client,
    jar: Arc<Jar>,
    base: String,
    ws_base: String,
}

impl Browser {
    fn anonymous(server: &TestServer) -> Self {
        let jar = Arc::new(Jar::default());
        let client = Client::builder()
            .cookie_provider(jar.clone())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client");
        Self {
            client,
            jar,
            base: server.base.clone(),
            ws_base: server.ws_base.clone(),
        }
    }

    async fn new(server: &TestServer, fingerprint: &str) -> Self {
        let browser = Self::anonymous(server);
        let (status, body, headers) = browser
            .send(
                Method::POST,
                "/api/identity",
                Some(json!({ "fingerprint": fingerprint })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "identify failed: {body}");
        let name = body["anonName"].as_str().expect("anonName");
        assert!(name.starts_with("Anon"), "unexpected anon name: {name}");
        let set_cookie = headers
            .get("set-cookie")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        assert!(set_cookie.contains("wr_id="));
        browser
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value, HeaderMap) {
        let mut request = self
            .client
            .request(method, format!("{}{}", self.base, path));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.expect("request");
        let status = response.status();
        let headers = response.headers().clone();
        let text = response.text().await.expect("body");
        let value = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, value, headers)
    }

    async fn get(&self, path: &str) -> (StatusCode, Value, HeaderMap) {
        self.send(Method::GET, path, None).await
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value, HeaderMap) {
        self.send(Method::POST, path, Some(body)).await
    }

    async fn patch(&self, path: &str, body: Value) -> (StatusCode, Value, HeaderMap) {
        self.send(Method::PATCH, path, Some(body)).await
    }

    async fn delete(&self, path: &str, body: Option<Value>) -> (StatusCode, Value, HeaderMap) {
        self.send(Method::DELETE, path, body).await
    }

    async fn create_article(&self, body: Value) -> Value {
        let (status, value, _) = self.post("/api/articles", body).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "create article failed: {value}"
        );
        value
    }

    async fn upload(
        &self,
        path: &str,
        field: &str,
        filename: &str,
        bytes: Vec<u8>,
        mime: &str,
    ) -> (StatusCode, Value) {
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(filename.to_string())
            .mime_str(mime)
            .expect("mime");
        let form = reqwest::multipart::Form::new().part(field.to_string(), part);
        let response = self
            .client
            .post(format!("{}{}", self.base, path))
            .multipart(form)
            .send()
            .await
            .expect("upload request");
        let status = response.status();
        let text = response.text().await.expect("upload body");
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        (status, value)
    }

    fn ws_request(&self, path: &str) -> tokio_tungstenite::tungstenite::http::Request<()> {
        let url = reqwest::Url::parse(&format!("{}{}", self.base, path)).expect("url");
        let mut request = format!("{}{}", self.ws_base, path)
            .into_client_request()
            .expect("ws request");
        if let Some(cookies) = self.jar.cookies(&url) {
            request.headers_mut().insert("cookie", cookies);
        }
        request
    }

    async fn connect_ws(&self, path: &str) -> WsStream {
        let request = self.ws_request(path);
        let (ws, _) = connect_async(request).await.expect("ws connect");
        ws
    }

    async fn sse(&self, path: &str) -> SseReader {
        let response = self
            .client
            .get(format!("{}{}", self.base, path))
            .send()
            .await
            .expect("sse request");
        assert_eq!(response.status(), StatusCode::OK, "SSE connect failed");
        SseReader {
            response,
            buffer: String::new(),
            ended: false,
        }
    }

    async fn raw_get(&self, path: &str) -> reqwest::Response {
        self.client
            .get(format!("{}{}", self.base, path))
            .send()
            .await
            .expect("raw get")
    }
}

type WsStream = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn ws_next(ws: &mut WsStream, wait: Duration) -> Option<Value> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        match timeout(remaining, ws.next()).await {
            Ok(Some(Ok(WsMessage::Text(text)))) => {
                if let Ok(value) = serde_json::from_str(text.as_str()) {
                    return Some(value);
                }
            }
            Ok(Some(Ok(WsMessage::Ping(_)))) | Ok(Some(Ok(WsMessage::Pong(_)))) => continue,
            Ok(Some(Ok(WsMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) | Err(_) => {
                return None
            }
            _ => continue,
        }
    }
}

async fn ws_event_of_type(ws: &mut WsStream, event_type: &str, wait: Duration) -> Value {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for WS event '{event_type}'"
        );
        let Some(event) = ws_next(ws, remaining).await else {
            panic!("WS closed while waiting for '{event_type}'");
        };
        if event["type"] == event_type {
            return event;
        }
    }
}

async fn ws_expect_closed(ws: &mut WsStream, wait: Duration) {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remaining.is_zero(), "WS did not close in time");
        match timeout(remaining, ws.next()).await {
            Ok(Some(Ok(WsMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return,
            Ok(Some(Ok(_))) => continue,
            Err(_) => panic!("WS did not close in time"),
        }
    }
}

async fn ws_send(ws: &mut WsStream, value: Value) {
    ws.send(WsMessage::Text(value.to_string().into()))
        .await
        .expect("ws send");
}

async fn ws_send_snapshot(ws: &mut WsStream, markdown: &str, text: &str) {
    ws_send(
        ws,
        json!({ "type": "snapshot", "markdown": markdown, "text": text }),
    )
    .await;
}

struct SseReader {
    response: reqwest::Response,
    buffer: String,
    ended: bool,
}

impl SseReader {
    fn take_event(&mut self) -> Option<Value> {
        loop {
            let index = self.buffer.find("\n\n")?;
            let raw: String = self.buffer.drain(..index + 2).collect();
            let mut data_lines = Vec::new();
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("data:") {
                    data_lines.push(rest.trim_start().to_string());
                }
            }
            if data_lines.is_empty() {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(&data_lines.join("\n")) {
                return Some(value);
            }
        }
    }

    async fn next_event(&mut self, wait: Duration) -> Option<Value> {
        loop {
            if let Some(event) = self.take_event() {
                return Some(event);
            }
            if self.ended {
                return None;
            }
            match timeout(wait, self.response.chunk()).await {
                Ok(Ok(Some(bytes))) => {
                    self.buffer.push_str(&String::from_utf8_lossy(&bytes));
                }
                Ok(Ok(None)) => {
                    self.ended = true;
                    return self.take_event();
                }
                Ok(Err(_)) | Err(_) => return None,
            }
        }
    }

    async fn event_of_type(&mut self, event_type: &str, wait: Duration) -> Value {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for SSE event '{event_type}'"
            );
            let Some(event) = self.next_event(remaining).await else {
                panic!("SSE closed while waiting for '{event_type}'");
            };
            if event["type"] == event_type {
                return event;
            }
        }
    }

    async fn expect_closed(&mut self, wait: Duration) {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(!remaining.is_zero(), "SSE stream did not close in time");
            if self.next_event(remaining).await.is_none() {
                return;
            }
        }
    }
}

fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut image = image::RgbImage::new(width, height);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        *pixel = image::Rgb([(x * 37 % 256) as u8, (y * 53 % 256) as u8, 120]);
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode png");
    bytes.into_inner()
}

fn fp(label: &str) -> String {
    let mut out = String::new();
    for byte in label.bytes().cycle().take(32) {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

// ---------------------------------------------------------------------------
// Yjs helpers for protocol tests
// ---------------------------------------------------------------------------

struct YrsClient {
    doc: Doc,
}

impl YrsClient {
    fn new() -> Self {
        Self { doc: Doc::new() }
    }

    fn text(&self) -> String {
        let text = self.doc.get_or_insert_text("board");
        text.get_string(&self.doc.transact())
    }

    fn append_update(&mut self, value: &str) -> String {
        let before: StateVector = self.doc.transact().state_vector();
        let len = self.text().encode_utf16().count() as u32;
        {
            let text = self.doc.get_or_insert_text("board");
            let mut txn = self.doc.transact_mut();
            text.insert(&mut txn, len, value);
        }
        let update = self.doc.transact().encode_diff_v1(&before);
        B64.encode(update)
    }

    fn apply_b64(&mut self, value: &str) {
        let bytes = B64.decode(value).expect("base64");
        let update = Update::decode_v1(&bytes).expect("decode update");
        self.doc
            .transact_mut()
            .apply_update(update)
            .expect("apply update");
    }
}

fn yrs_doc_from_state(bytes: &[u8]) -> Doc {
    crdt::doc_from_state(bytes).expect("yrs doc from state")
}

fn yrs_text(doc: &Doc) -> String {
    let text = doc.get_or_insert_text("board");
    text.get_string(&doc.transact())
}

// ---------------------------------------------------------------------------
// Shell, assets, security headers
// ---------------------------------------------------------------------------

#[tokio::test]
async fn shell_redirects_and_security_headers() {
    let server = start_server().await;
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let root = client
        .get(format!("{}/", server.base))
        .send()
        .await
        .unwrap();
    assert!(root.status().is_redirection());
    assert_eq!(root.headers().get("location").unwrap(), "/main");

    let new_page = client
        .get(format!("{}/new", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(new_page.status(), StatusCode::OK);
    assert!(new_page
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let csp = new_page
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(csp.contains("default-src 'self'"));
    assert_eq!(
        new_page.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(new_page.headers().get("x-frame-options").unwrap(), "DENY");
    let html = new_page.text().await.unwrap();
    assert!(html.contains("noindex, nofollow"));
    assert!(html.contains("新建文档 · Writer"));

    let api_missing = client
        .get(format!("{}/api/does-not-exist", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(api_missing.status(), StatusCode::NOT_FOUND);
    let body: Value = api_missing.json().await.unwrap();
    assert_eq!(body["error"], "not_found");

    let asset_missing = client
        .get(format!("{}/assets/missing.js", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(asset_missing.status(), StatusCode::NOT_FOUND);

    let health: Value = client
        .get(format!("{}/api/health", server.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["status"], "ok");
}

// ---------------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------------

#[tokio::test]
async fn identity_is_stable_and_assigned_from_fingerprint() {
    let server = start_server().await;
    let fingerprint_a = fp("browser-a");
    let fingerprint_b = fp("browser-b");

    let anonymous = Browser::anonymous(&server);
    let (status, body, _) = anonymous.get("/api/articles/main").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "identity_required");

    let a = Browser::new(&server, &fingerprint_a).await;
    let (_, first, _) = a
        .post("/api/identity", json!({ "fingerprint": fingerprint_a }))
        .await;
    let name = first["anonName"].as_str().unwrap().to_string();
    let number = first["anonNumber"].as_i64().unwrap();
    assert!((0..10_000).contains(&number));
    assert_eq!(name, format!("Anon{number:04}"));

    let same_fp = Browser::anonymous(&server);
    let (status, body, _) = same_fp
        .post("/api/identity", json!({ "fingerprint": fingerprint_a }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["anonName"], name);
    assert_eq!(body["anonNumber"], number);

    let other = Browser::new(&server, &fingerprint_b).await;
    let (_, state, _) = other.get("/api/articles/main").await;
    assert_ne!(state["me"]["anonNumber"], number);
    assert_ne!(state["me"]["anonName"], name);

    let (status, body, _) = same_fp
        .post("/api/identity", json!({ "fingerprint": fingerprint_b }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["anonNumber"], number);

    for bad in [
        "short",
        "zzzz-zzzz-zzzz-zzz!",
        "0123456789abcde",
        "has spaces in fingerprint",
    ] {
        let (status, body, _) = anonymous
            .post("/api/identity", json!({ "fingerprint": bad }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "fingerprint {bad}");
        assert_eq!(body["error"], "invalid_fingerprint");
    }
}

// ---------------------------------------------------------------------------
// /main ownership + settings (lock, indexable)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn main_article_can_be_claimed_and_owner_controls_settings() {
    let server = start_server().await;
    let alice = Browser::new(&server, &fp("alice")).await;
    let bob = Browser::new(&server, &fp("bob")).await;

    let (status, state, _) = alice.get("/api/articles/main").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["slug"], "main");
    assert_eq!(state["article"]["visibility"], "public");
    assert_eq!(state["article"]["locked"], false);
    assert_eq!(state["article"]["indexable"], true);
    assert_eq!(state["article"]["isOwner"], false);
    assert_eq!(state["article"]["ownerless"], true);
    assert_eq!(state["article"]["isMember"], true);
    assert_eq!(state["article"]["canEdit"], true);
    assert_eq!(state["document"]["markdown"], "");
    assert_eq!(state["document"]["text"], "");

    let (status, claimed, headers) = alice.post("/api/articles/main/claim", json!({})).await;
    assert_eq!(status, StatusCode::OK, "claim failed: {claimed}");
    assert_eq!(claimed["article"]["isOwner"], true);
    assert_eq!(claimed["article"]["ownerless"], false);
    let cookie = headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.starts_with("wr_o_main="));
    assert!(cookie.contains("HttpOnly"));

    let (status, body, _) = bob.post("/api/articles/main/claim", json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "already_owned");

    let (_, bob_state, _) = bob.get("/api/articles/main").await;
    assert_eq!(bob_state["article"]["isOwner"], false);
    assert_eq!(bob_state["article"]["canEdit"], true);

    let (status, body, _) = bob
        .patch("/api/articles/main", json!({ "locked": true }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "owner_only");
    let (status, body, _) = bob
        .delete("/api/articles/main", Some(json!({ "confirm": "main" })))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "owner_only");

    let (status, body, _) = alice
        .patch(
            "/api/articles/main",
            json!({ "locked": true, "indexable": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "patch failed: {body}");
    assert_eq!(body["article"]["locked"], true);
    assert_eq!(body["article"]["indexable"], false);
    assert_eq!(body["article"]["isOwner"], true);

    let (status, body, _) = alice.patch("/api/articles/main", json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "empty_patch");
    let (status, body, _) = alice
        .patch("/api/articles/main", json!({ "visibility": "secret" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_visibility");
}

// ---------------------------------------------------------------------------
// Creation, slugs, private PINs, rate limiting, PIN rotation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn article_creation_private_rules_and_rate_limit() {
    let server = start_server().await;
    let owner = Browser::new(&server, &fp("creator")).await;
    let visitor = Browser::new(&server, &fp("visitor")).await;
    let brute = Browser::new(&server, &fp("brute")).await;

    let created = owner.create_article(json!({ "slug": "newarticle" })).await;
    assert_eq!(created["article"]["slug"], "newarticle");
    assert_eq!(created["article"]["isOwner"], true);
    assert_eq!(created["article"]["canEdit"], true);
    assert_eq!(created["article"]["visibility"], "public");
    assert_eq!(created["article"]["indexable"], true);
    assert_eq!(created["article"]["ownerless"], false);
    assert_eq!(created["article"]["isMember"], false);

    let (status, body, _) = visitor
        .post("/api/articles", json!({ "slug": "newarticle" }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "slug_taken");

    let too_long = "a".repeat(49);
    for bad in [
        "a",
        "Bad",
        "-abc",
        "abc-",
        "a--b",
        "a_b",
        "abc!",
        too_long.as_str(),
    ] {
        let (status, body, _) = owner.post("/api/articles", json!({ "slug": bad })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "slug {bad}");
        assert_eq!(body["error"], "invalid_slug", "slug {bad}");
    }
    for reserved in ["new", "api", "assets", "health"] {
        let (status, body, _) = owner
            .post("/api/articles", json!({ "slug": reserved }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "reserved {reserved}");
        assert_eq!(body["error"], "reserved_slug", "reserved {reserved}");
    }

    let auto1 = owner.create_article(json!({})).await;
    let auto2 = owner.create_article(json!({ "slug": "  " })).await;
    let slug1 = auto1["article"]["slug"].as_str().unwrap();
    let slug2 = auto2["article"]["slug"].as_str().unwrap();
    assert_ne!(slug1, slug2);
    for slug in [slug1, slug2] {
        assert!(slug.len() <= 48);
        assert!(slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
    }

    let (status, body, _) = owner
        .post(
            "/api/articles",
            json!({ "slug": "no-pin", "visibility": "private" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_pin");
    let (status, body, _) = owner
        .post(
            "/api/articles",
            json!({ "slug": "bad-pin", "visibility": "private", "pin": "12ab" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_pin");
    let (status, body, _) = owner
        .post(
            "/api/articles",
            json!({ "slug": "public-pin", "visibility": "public", "pin": "1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "pin_not_allowed");

    let private = owner
        .create_article(json!({ "slug": "diary", "visibility": "private", "pin": "0421" }))
        .await;
    assert_eq!(private["article"]["visibility"], "private");
    assert_eq!(private["article"]["indexable"], false);

    let (status, state, _) = owner.get("/api/articles/diary").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["isOwner"], true);
    let (status, body, _) = visitor.get("/api/articles/diary").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "password_required");
    assert_eq!(body["requiresPassword"], true);

    let (status, state, _) = visitor.get("/api/articles/newarticle").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["isOwner"], false);
    assert_eq!(state["article"]["isMember"], true);
    assert_eq!(state["article"]["canEdit"], true);

    let (status, body, _) = visitor.get("/api/articles/missing-article").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found");

    // Unlock: wrong format, wrong PIN, correct PIN; then rotation revokes access.
    let (status, body, _) = visitor
        .post("/api/articles/diary/unlock", json!({ "pin": "12" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_pin_format");
    let (status, body, _) = visitor
        .post("/api/articles/diary/unlock", json!({ "pin": "0000" }))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "invalid_pin");
    let (status, _, headers) = visitor
        .post("/api/articles/diary/unlock", json!({ "pin": "0421" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.starts_with("wr_p_"));
    assert!(cookie.contains("HttpOnly"));
    let (status, state, _) = visitor.get("/api/articles/diary").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["isMember"], true);
    assert_eq!(state["article"]["canEdit"], true);

    let (status, body, _) = owner
        .patch(
            "/api/articles/diary",
            json!({ "visibility": "private", "pin": "1357" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "rotate failed: {body}");
    let (status, body, _) = visitor.get("/api/articles/diary").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "password_required");
    let (status, _, _) = visitor
        .post("/api/articles/diary/unlock", json!({ "pin": "1357" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = visitor.get("/api/articles/diary").await;
    assert_eq!(status, StatusCode::OK);

    // Brute-force protection.
    owner
        .create_article(json!({ "slug": "brute-room", "visibility": "private", "pin": "7777" }))
        .await;
    for attempt in 0..5 {
        let (status, body, _) = brute
            .post("/api/articles/brute-room/unlock", json!({ "pin": "0000" }))
            .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "attempt {attempt}: {body}"
        );
    }
    let (status, body, _) = brute
        .post("/api/articles/brute-room/unlock", json!({ "pin": "7777" }))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"], "too_many_attempts");
    assert!(body["retryAfterSecs"].as_u64().unwrap() > 0);

    // Visibility transitions.
    owner.create_article(json!({ "slug": "toggle-room" })).await;
    let (status, body, _) = owner
        .patch(
            "/api/articles/toggle-room",
            json!({ "visibility": "private" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "pin_required");
    let (status, body, _) = owner
        .patch(
            "/api/articles/toggle-room",
            json!({ "visibility": "public", "pin": "1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "pin_not_allowed");
    owner
        .patch(
            "/api/articles/toggle-room",
            json!({ "visibility": "private", "pin": "1234" }),
        )
        .await;
    let (status, _, _) = visitor.get("/api/articles/toggle-room").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    owner
        .patch(
            "/api/articles/toggle-room",
            json!({ "visibility": "public" }),
        )
        .await;
    let (status, state, _) = visitor.get("/api/articles/toggle-room").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["visibility"], "public");
}

// ---------------------------------------------------------------------------
// Lock semantics with realtime editing permissions
// ---------------------------------------------------------------------------

#[tokio::test]
async fn lock_restricts_editing_to_existing_members_and_owner() {
    let server = start_server().await;
    let owner = Browser::new(&server, &fp("lock-owner")).await;
    let member = Browser::new(&server, &fp("lock-member")).await;
    let newcomer = Browser::new(&server, &fp("lock-newcomer")).await;

    owner.create_article(json!({ "slug": "locked-room" })).await;
    let (status, state, _) = member.get("/api/articles/locked-room").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["isMember"], true);

    owner
        .patch("/api/articles/locked-room", json!({ "locked": true }))
        .await;

    let (_, state, _) = newcomer.get("/api/articles/locked-room").await;
    assert_eq!(state["article"]["isMember"], false);
    assert_eq!(state["article"]["canEdit"], false);

    // Newcomer can connect WS read-only and receives live updates, but the
    // server rejects document updates from them.
    let mut newcomer_ws = newcomer.connect_ws("/api/articles/locked-room/ws").await;
    let _sync = ws_event_of_type(&mut newcomer_ws, "sync_state", WAIT).await;
    ws_send(
        &mut newcomer_ws,
        json!({ "type": "update", "update": YrsClient::new().append_update("nope") }),
    )
    .await;
    let error = ws_event_of_type(&mut newcomer_ws, "error", WAIT).await;
    assert_eq!(error["code"], "read_only");

    // Existing member edits successfully; the read-only newcomer sees the update.
    let mut member_client = YrsClient::new();
    let mut member_ws = member.connect_ws("/api/articles/locked-room/ws").await;
    let sync = ws_event_of_type(&mut member_ws, "sync_state", WAIT).await;
    member_client.apply_b64(sync["update"].as_str().unwrap());

    let member_update = member_client.append_update("member writes while locked");
    ws_send(
        &mut member_ws,
        json!({ "type": "update", "update": member_update }),
    )
    .await;
    let relayed = ws_event_of_type(&mut newcomer_ws, "doc_update", WAIT).await;
    assert_eq!(relayed["update"], member_update);

    // Owner can also edit while locked via WS.
    let mut owner_ws = owner.connect_ws("/api/articles/locked-room/ws").await;
    let sync = ws_event_of_type(&mut owner_ws, "sync_state", WAIT).await;
    let mut owner_client = YrsClient::new();
    owner_client.apply_b64(sync["update"].as_str().unwrap());
    assert_eq!(owner_client.text(), "member writes while locked");
    let owner_update = owner_client.append_update(" + owner");
    ws_send(
        &mut owner_ws,
        json!({ "type": "update", "update": owner_update }),
    )
    .await;
    let relayed = ws_event_of_type(&mut member_ws, "doc_update", WAIT).await;
    member_client.apply_b64(relayed["update"].as_str().unwrap());
    assert_eq!(member_client.text(), "member writes while locked + owner");

    // Lock does not change anything for the existing member, even after refetch.
    let (_, state, _) = member.get("/api/articles/locked-room").await;
    assert_eq!(state["article"]["canEdit"], true);

    // Unlock: the newcomer becomes a member on next state fetch and can edit.
    let (status, _, _) = owner
        .patch("/api/articles/locked-room", json!({ "locked": false }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let updated = ws_event_of_type(&mut newcomer_ws, "article_updated", WAIT).await;
    assert_eq!(updated["article"]["locked"], false);
    let (_, state, _) = newcomer.get("/api/articles/locked-room").await;
    assert_eq!(state["article"]["isMember"], true);
    assert_eq!(state["article"]["canEdit"], true);
    drop((newcomer_ws, member_ws, owner_ws));

    // Private + locked: PIN holders can view but only existing members edit.
    owner
        .create_article(json!({ "slug": "private-locked", "visibility": "private", "pin": "1111" }))
        .await;
    owner
        .patch("/api/articles/private-locked", json!({ "locked": true }))
        .await;
    let (status, _, _) = member
        .post(
            "/api/articles/private-locked/unlock",
            json!({ "pin": "1111" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, state, _) = member.get("/api/articles/private-locked").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["locked"], true);
    assert_eq!(state["article"]["isMember"], false);
    assert_eq!(state["article"]["canEdit"], false);

    let mut private_ws = member.connect_ws("/api/articles/private-locked/ws").await;
    let _sync = ws_event_of_type(&mut private_ws, "sync_state", WAIT).await;
    ws_send(
        &mut private_ws,
        json!({ "type": "update", "update": YrsClient::new().append_update("x") }),
    )
    .await;
    let error = ws_event_of_type(&mut private_ws, "error", WAIT).await;
    assert_eq!(error["code"], "read_only");

    owner
        .patch("/api/articles/private-locked", json!({ "locked": false }))
        .await;
    let (_, state, _) = member.get("/api/articles/private-locked").await;
    assert_eq!(state["article"]["isMember"], true);
    assert_eq!(state["article"]["canEdit"], true);
}

// ---------------------------------------------------------------------------
// CRDT sync + SSE + awareness + snapshot/export/SEO + revocation + delete
// ---------------------------------------------------------------------------

#[tokio::test]
async fn realtime_crdt_sync_awareness_snapshot_export_seo_revocation_and_delete() {
    let server = start_server().await;
    let owner = Browser::new(&server, &fp("rt-owner")).await;
    let member = Browser::new(&server, &fp("rt-member")).await;

    owner.create_article(json!({ "slug": "live-doc" })).await;
    let (_, state, _) = member.get("/api/articles/live-doc").await;
    assert_eq!(state["article"]["canEdit"], true);

    // Member connects over WS and receives the empty document state.
    let mut member_ws = member.connect_ws("/api/articles/live-doc/ws").await;
    let sync = ws_event_of_type(&mut member_ws, "sync_state", WAIT).await;
    let mut member_doc = YrsClient::new();
    member_doc.apply_b64(sync["update"].as_str().unwrap());
    assert_eq!(member_doc.text(), "");

    // Owner opens an SSE stream; member sees online count grow.
    let mut owner_sse = owner.sse("/api/articles/live-doc/events").await;
    let sync_sse = owner_sse.event_of_type("sync_state", WAIT).await;
    assert!(sync_sse["update"].is_string());

    // Member types "Hello": server merges and relays to SSE.
    let update1 = member_doc.append_update("Hello");
    ws_send(
        &mut member_ws,
        json!({ "type": "update", "update": update1 }),
    )
    .await;
    let sse_update = owner_sse.event_of_type("doc_update", WAIT).await;
    assert_eq!(sse_update["update"], update1);

    // Owner connects over WS and syncs the merged document.
    let mut owner_ws = owner.connect_ws("/api/articles/live-doc/ws").await;
    let sync = ws_event_of_type(&mut owner_ws, "sync_state", WAIT).await;
    let mut owner_doc = YrsClient::new();
    owner_doc.apply_b64(sync["update"].as_str().unwrap());
    assert_eq!(owner_doc.text(), "Hello");
    // Member receives the presence update caused by the owner's second channel.
    let _ = ws_event_of_type(&mut member_ws, "presence", WAIT).await;

    // Owner types " world": member WS and SSE receive the incremental update.
    let update2 = owner_doc.append_update(" world");
    ws_send(
        &mut owner_ws,
        json!({ "type": "update", "update": update2 }),
    )
    .await;
    let relayed = ws_event_of_type(&mut member_ws, "doc_update", WAIT).await;
    assert_eq!(relayed["update"], update2);
    member_doc.apply_b64(relayed["update"].as_str().unwrap());
    assert_eq!(member_doc.text(), "Hello world");
    let sse_relayed = owner_sse.event_of_type("doc_update", WAIT).await;
    assert_eq!(sse_relayed["update"], update2);

    // Malformed updates are rejected without tearing down the socket.
    ws_send(
        &mut owner_ws,
        json!({ "type": "update", "update": "!!!not-base64!!!" }),
    )
    .await;
    let error = ws_event_of_type(&mut owner_ws, "error", WAIT).await;
    assert_eq!(error["code"], "invalid_update");

    // Awareness update relay + cached replay for late joiners + removal on leave.
    let fake_awareness = B64.encode(b"awareness-payload");
    ws_send(
        &mut member_ws,
        json!({ "type": "awareness", "clientId": 424242, "update": fake_awareness }),
    )
    .await;
    let awareness = ws_event_of_type(&mut owner_ws, "awareness", WAIT).await;
    assert_eq!(awareness["clientId"], 424242);
    assert_eq!(awareness["update"], fake_awareness);
    let awareness_sse = owner_sse.event_of_type("awareness", WAIT).await;
    assert_eq!(awareness_sse["clientId"], 424242);

    let mut late_ws = owner.connect_ws("/api/articles/live-doc/ws").await;
    let _late_sync = ws_event_of_type(&mut late_ws, "sync_state", WAIT).await;
    let cached = ws_event_of_type(&mut late_ws, "awareness", WAIT).await;
    assert_eq!(cached["clientId"], 424242);
    assert_eq!(cached["update"], fake_awareness);
    drop(late_ws);

    drop(member_ws);
    let removed = ws_event_of_type(&mut owner_ws, "awareness_remove", WAIT).await;
    assert_eq!(removed["clientIds"], json!([424242]));
    let removed_sse = owner_sse.event_of_type("awareness_remove", WAIT).await;
    assert_eq!(removed_sse["clientIds"], json!([424242]));

    // Upload an image as the owner and publish a snapshot including it.
    let png = sample_png(16, 10);
    let (status, uploaded) = owner
        .upload(
            "/api/articles/live-doc/attachments",
            "file",
            "Sunset Photo.png",
            png.clone(),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{uploaded}");
    let attachment_id = uploaded["id"].as_str().unwrap().to_string();
    let attachment_url = uploaded["url"].as_str().unwrap().to_string();
    assert_eq!(
        attachment_url,
        format!("/api/articles/live-doc/attachments/{attachment_id}")
    );

    let markdown = format!(
        "Hello **world** and ||spoiler|| with `code`\n\n> quoted *line*\n\n```rust\nlet x = 1 < 2;\n```\n\n![Sunset Photo]({attachment_url})\n\n[link](https://example.com/a?x=1&y=2) <script>alert(1)</script> ![external](https://evil.example/track.png)"
    );
    let text = "Hello world and spoiler with code\n\nquoted line\n\nlet x = 1 < 2;\n\n[图片：Sunset Photo]\n\nlink <script>alert(1)</script>";
    ws_send_snapshot(&mut owner_ws, &markdown, text).await;

    // Wait until the snapshot is stored by checking the export endpoint.
    let mut exported_md = String::new();
    for _ in 0..40 {
        let response = owner
            .raw_get("/api/articles/live-doc/export?format=md")
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        exported_md = response.text().await.unwrap();
        if exported_md.contains("Hello **world**") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(exported_md.starts_with("# /live-doc\n"));
    assert!(exported_md.contains("共享文档 · 导出于"));
    assert!(exported_md.contains(&markdown));
    let response = owner
        .raw_get("/api/articles/live-doc/export?format=txt")
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get("content-disposition").unwrap(),
        "attachment; filename=\"live-doc.txt\""
    );
    let exported_txt = response.text().await.unwrap();
    assert!(exported_txt.contains("Hello world and spoiler with code"));
    assert!(exported_txt.contains("[图片：Sunset Photo]"));
    let (status, body, _) = owner.get("/api/articles/live-doc/export?format=pdf").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_format");

    // Public SEO page: rendered snapshot, head metadata and safe HTML.
    let page = owner.raw_get("/live-doc").await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.headers().get("x-robots-tag").is_none());
    let html = page.text().await.unwrap();
    assert!(html.contains("<title>/live-doc · Writer</title>"));
    assert!(html.contains("<link rel=\"canonical\" href=\"http://127.0.0.1:"));
    assert!(html.contains("property=\"og:title\" content=\"/live-doc · Writer\""));
    assert!(html.contains("name=\"twitter:card\" content=\"summary_large_image\""));
    assert!(html.contains("application/ld+json"));
    assert!(html.contains("Hello <strong>world</strong> and <span class=\"md-spoiler\""));
    assert!(html.contains("<code class=\"md-code-inline\">code</code>"));
    assert!(html.contains("<blockquote class=\"md-quote\">quoted <em>line</em></blockquote>"));
    assert!(html.contains("<pre class=\"md-pre\" data-lang=\"rust\"><code class=\"language-rust\">let x = 1 &lt; 2;</code></pre>"));
    assert!(html.contains(&format!(
        "<img class=\"md-img\" src=\"{attachment_url}\" alt=\"Sunset Photo\""
    )));
    assert!(html.contains("href=\"https://example.com/a?x=1&amp;y=2\""));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(!html.contains("evil.example"));
    assert!(html.contains("content=\"http://127.0.0.1:"));
    let (_, state, _) = owner.get("/api/articles/live-doc").await;
    assert_eq!(state["document"]["markdown"], markdown.as_str());
    assert_eq!(state["document"]["text"], text);

    // Public media is fetchable without identity cookies (crawlers/social cards).
    let anonymous = Client::new();
    let media = anonymous
        .get(format!("{}{}", server.base, attachment_url))
        .send()
        .await
        .unwrap();
    assert_eq!(media.status(), StatusCode::OK);
    assert_eq!(media.headers().get("content-type").unwrap(), "image/png");
    assert_eq!(media.bytes().await.unwrap().as_ref(), png.as_slice());

    // Persistence: the debounced worker writes the merged Yjs state to SQLite.
    let db_path = server.data_dir.join("writer.db");
    let mut persisted_text = String::new();
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        let conn = rusqlite::Connection::open(&db_path).expect("open db");
        let saved: Option<Vec<u8>> = conn
            .query_row(
                "SELECT state FROM documents WHERE article_id = (SELECT id FROM articles WHERE slug = 'live-doc')",
                [],
                |row| row.get(0),
            )
            .ok();
        if let Some(bytes) = saved {
            persisted_text = yrs_text(&yrs_doc_from_state(&bytes));
            if persisted_text == "Hello world" {
                break;
            }
        }
    }
    assert_eq!(persisted_text, "Hello world");

    // Sitemap and robots include the public indexable document.
    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(sitemap.contains("/live-doc</loc>"));
    let robots = anonymous
        .get(format!("{}/robots.txt", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(robots.contains("Disallow: /api/"));
    assert!(robots.contains(&format!("Sitemap: {}/sitemap.xml", server.base)));

    // Switching to private revokes member realtime channels and hides content.
    let mut member_sse = member.sse("/api/articles/live-doc/events").await;
    let _ = member_sse.event_of_type("sync_state", WAIT).await;
    let (status, _, _) = owner
        .patch(
            "/api/articles/live-doc",
            json!({ "visibility": "private", "pin": "7777" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // The owner's SSE stream must NOT be revoked; instead it gets article_updated.
    let updated = owner_sse.event_of_type("article_updated", WAIT).await;
    assert_eq!(updated["article"]["visibility"], "private");
    let revoked_sse = member_sse.event_of_type("access_revoked", WAIT).await;
    assert_eq!(revoked_sse["type"], "access_revoked");
    member_sse.expect_closed(WAIT).await;

    let (status, body, _) = member.get("/api/articles/live-doc").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "password_required");
    let private_page = anonymous
        .get(format!("{}/live-doc", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(private_page.status(), StatusCode::OK);
    assert_eq!(
        private_page.headers().get("x-robots-tag").unwrap(),
        "noindex, nofollow"
    );
    let private_html = private_page.text().await.unwrap();
    assert!(private_html.contains("noindex, nofollow"));
    assert!(!private_html.contains("Hello"));
    assert!(!private_html.contains("Sunset Photo"));

    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!sitemap.contains("live-doc"));
    let private_export = anonymous
        .get(format!(
            "{}/api/articles/live-doc/export?format=md",
            server.base
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(private_export.status(), StatusCode::UNAUTHORIZED);
    let private_media = anonymous
        .get(format!("{}{}", server.base, attachment_url))
        .send()
        .await
        .unwrap();
    assert_eq!(private_media.status(), StatusCode::UNAUTHORIZED);

    // Member unlocks with the new PIN: read-only member channel is closed;
    // after unlocking they regain access and can reconnect.
    let (status, _, _) = member
        .post("/api/articles/live-doc/unlock", json!({ "pin": "7777" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, state, _) = member.get("/api/articles/live-doc").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["article"]["canEdit"], true);
    let member_media = member.raw_get(&attachment_url).await;
    assert_eq!(member_media.status(), StatusCode::OK);
    let member_export = member
        .raw_get("/api/articles/live-doc/export?format=md")
        .await;
    assert_eq!(member_export.status(), StatusCode::OK);

    // Member WS gets access_revoked when the owner rotates the PIN again.
    let mut member_ws = member.connect_ws("/api/articles/live-doc/ws").await;
    let _ = ws_event_of_type(&mut member_ws, "sync_state", WAIT).await;
    owner
        .patch(
            "/api/articles/live-doc",
            json!({ "visibility": "private", "pin": "8888" }),
        )
        .await;
    let revoked = ws_event_of_type(&mut member_ws, "access_revoked", WAIT).await;
    assert_eq!(revoked["type"], "access_revoked");
    ws_expect_closed(&mut member_ws, WAIT).await;

    // Re-enter and test deletion broadcast.
    member
        .post("/api/articles/live-doc/unlock", json!({ "pin": "8888" }))
        .await;
    let mut member_ws = member.connect_ws("/api/articles/live-doc/ws").await;
    let _ = ws_event_of_type(&mut member_ws, "sync_state", WAIT).await;
    let mut owner_ws = owner.connect_ws("/api/articles/live-doc/ws").await;
    let _ = ws_event_of_type(&mut owner_ws, "sync_state", WAIT).await;

    let (status, body, _) = owner
        .delete(
            "/api/articles/live-doc",
            Some(json!({ "confirm": "wrong" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "confirm_mismatch");

    let (status, _, _) = owner
        .delete(
            "/api/articles/live-doc",
            Some(json!({ "confirm": "live-doc" })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let deleted = ws_event_of_type(&mut member_ws, "article_deleted", WAIT).await;
    assert_eq!(deleted["type"], "article_deleted");
    ws_expect_closed(&mut member_ws, WAIT).await;
    let deleted = ws_event_of_type(&mut owner_ws, "article_deleted", WAIT).await;
    assert_eq!(deleted["type"], "article_deleted");
    ws_expect_closed(&mut owner_ws, WAIT).await;

    let (status, body, _) = owner.get("/api/articles/live-doc").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found");
    let missing_page = anonymous
        .get(format!("{}/live-doc", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_page.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        missing_page.headers().get("x-robots-tag").unwrap(),
        "noindex, nofollow"
    );
    let html = missing_page.text().await.unwrap();
    assert!(html.contains("这张纸不存在"));
    assert!(!html.contains("Hello world"));
}

// ---------------------------------------------------------------------------
// Attachments permissions & validation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn attachment_validation_permissions_and_references() {
    let server = start_server().await;
    let owner = Browser::new(&server, &fp("att-owner")).await;
    let member = Browser::new(&server, &fp("att-member")).await;
    let other = Browser::new(&server, &fp("att-other")).await;
    owner.create_article(json!({ "slug": "gallery" })).await;
    member.get("/api/articles/gallery").await;
    other.get("/api/articles/gallery").await;

    // Validation.
    let (status, body) = owner
        .upload(
            "/api/articles/gallery/attachments",
            "file",
            "fake.png",
            b"not an image".to_vec(),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_image_type");
    let (status, body) = owner
        .upload(
            "/api/articles/gallery/attachments",
            "file",
            "empty.png",
            vec![],
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "empty_file");
    let (status, body) = owner
        .upload(
            "/api/articles/gallery/attachments",
            "other",
            "a.png",
            sample_png(2, 2),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "missing_file");

    // Upload and media headers.
    let png = sample_png(9, 7);
    let (status, uploaded) = member
        .upload(
            "/api/articles/gallery/attachments",
            "file",
            "../evil\\Holiday Photo [1].png",
            png.clone(),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{uploaded}");
    let attachment_id = uploaded["id"].as_str().unwrap().to_string();
    let attachment_url = uploaded["url"].as_str().unwrap().to_string();
    assert_eq!(uploaded["filename"], "Holiday Photo [1].png");
    assert_eq!(uploaded["mime"], "image/png");
    assert_eq!(uploaded["width"], 9);
    assert_eq!(uploaded["height"], 7);
    assert_eq!(uploaded["sizeBytes"].as_u64().unwrap(), png.len() as u64);

    let media = other.raw_get(&attachment_url).await;
    assert_eq!(media.status(), StatusCode::OK);
    let etag = media
        .headers()
        .get("etag")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(media.bytes().await.unwrap().as_ref(), png.as_slice());
    let cached = other
        .client
        .get(format!("{}{}", server.base, attachment_url))
        .header("if-none-match", &etag)
        .send()
        .await
        .unwrap();
    assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);
    let download = other
        .client
        .get(format!("{}{}?download=1", server.base, attachment_url))
        .send()
        .await
        .unwrap();
    assert!(download
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment;"));

    // Other users cannot delete another uploader's attachment.
    let (status, body, _) = other
        .delete(
            &format!("/api/articles/gallery/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "not_allowed");

    // Once the snapshot references the upload it cannot be deleted separately.
    let mut owner_ws = owner.connect_ws("/api/articles/gallery/ws").await;
    let _ = ws_event_of_type(&mut owner_ws, "sync_state", WAIT).await;
    ws_send_snapshot(
        &mut owner_ws,
        &format!("![photo]({attachment_url})"),
        "[图片：Holiday Photo [1].png]",
    )
    .await;
    let mut referenced = false;
    for _ in 0..40 {
        let (_, state, _) = owner.get("/api/articles/gallery").await;
        if state["document"]["markdown"]
            .as_str()
            .unwrap()
            .contains(&attachment_url)
        {
            referenced = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(referenced, "snapshot was not stored");
    // Wait for the WS handler to have processed the snapshot before deleting.
    let (status, body, _) = member
        .delete(
            &format!("/api/articles/gallery/attachments/{attachment_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "attachment_in_use");

    // Unreferenced uploads can be removed by their uploader.
    let (status, pending) = member
        .upload(
            "/api/articles/gallery/attachments",
            "file",
            "pending.png",
            sample_png(4, 4),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let pending_url = pending["url"].as_str().unwrap().to_string();
    let pending_id = pending["id"].as_str().unwrap().to_string();
    let (status, _, _) = member
        .delete(
            &format!("/api/articles/gallery/attachments/{pending_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = member.get(&pending_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Locked public article: a newcomer cannot upload.
    owner
        .patch("/api/articles/gallery", json!({ "locked": true }))
        .await;
    let newcomer = Browser::new(&server, &fp("att-newcomer")).await;
    newcomer.get("/api/articles/gallery").await;
    let (status, body) = newcomer
        .upload(
            "/api/articles/gallery/attachments",
            "file",
            "x.png",
            sample_png(2, 2),
            "image/png",
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "read_only");
}

// ---------------------------------------------------------------------------
// Private pages, indexable toggle, 404s, sitemap
// ---------------------------------------------------------------------------

#[tokio::test]
async fn seo_private_indexable_404_and_sitemap_rules() {
    let server = start_server().await;
    let owner = Browser::new(&server, &fp("seo-owner")).await;
    let anonymous = Client::new();

    // /new is never indexable.
    let new_page = anonymous
        .get(format!("{}/new", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(new_page.status(), StatusCode::OK);
    assert_eq!(
        new_page.headers().get("x-robots-tag").unwrap(),
        "noindex, nofollow"
    );

    // Unknown slugs/paths return real 404s with noindex and no leaked content.
    for path in ["/no-such-article", "/a/b/c"] {
        let page = anonymous
            .get(format!("{}{}", server.base, path))
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), StatusCode::NOT_FOUND, "path {path}");
        assert_eq!(
            page.headers().get("x-robots-tag").unwrap(),
            "noindex, nofollow"
        );
        let html = page.text().await.unwrap();
        assert!(html.contains("noindex, nofollow"));
        assert!(html.contains("这张纸不存在"));
        assert!(html.contains("404"));
    }

    // Public document with a snapshot.
    owner.create_article(json!({ "slug": "seo-doc" })).await;
    let mut ws = owner.connect_ws("/api/articles/seo-doc/ws").await;
    let _ = ws_event_of_type(&mut ws, "sync_state", WAIT).await;
    ws_send_snapshot(
        &mut ws,
        "**Bold** and ||secret|| and <script>alert(2)</script>",
        "Bold and secret and <script>alert(2)</script>",
    )
    .await;
    let mut updated = false;
    for _ in 0..40 {
        let (_, state, _) = owner.get("/api/articles/seo-doc").await;
        if state["document"]["markdown"]
            .as_str()
            .unwrap()
            .contains("**Bold**")
        {
            updated = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(updated);

    let page = anonymous
        .get(format!("{}/seo-doc", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(page.headers().get("x-robots-tag").is_none());
    let html = page.text().await.unwrap();
    assert!(html.contains("<title>/seo-doc · Writer</title>"));
    assert!(html.contains("name=\"description\" content=\"Bold and secret and &lt;script&gt;"));
    assert!(html.contains("name=\"robots\" content=\"index, follow, max-image-preview:large\""));
    assert!(html.contains("property=\"og:type\" content=\"article\""));
    assert!(html.contains("og-default.png"));
    assert!(html.contains("<strong>Bold</strong>"));
    assert!(!html.contains("<script>alert(2)</script>"));
    assert!(html.contains("&lt;script&gt;alert(2)&lt;/script&gt;"));

    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(sitemap.contains("/seo-doc</loc>"));
    assert!(sitemap.contains("<lastmod>"));
    assert!(sitemap.starts_with("<?xml"));

    // Owner opts out of indexing: meta + header switch to noindex, sitemap drops it.
    let (status, _, _) = owner
        .patch("/api/articles/seo-doc", json!({ "indexable": false }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let page = anonymous
        .get(format!("{}/seo-doc", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(
        page.headers().get("x-robots-tag").unwrap(),
        "noindex, nofollow"
    );
    let html = page.text().await.unwrap();
    assert!(html.contains("name=\"robots\" content=\"noindex, nofollow\""));
    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!sitemap.contains("seo-doc"));

    // A document made private after having content never leaks its snapshot.
    owner
        .patch(
            "/api/articles/seo-doc",
            json!({ "visibility": "private", "pin": "2468", "indexable": true }),
        )
        .await;
    let page = anonymous
        .get(format!("{}/seo-doc", server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(
        page.headers().get("x-robots-tag").unwrap(),
        "noindex, nofollow"
    );
    let html = page.text().await.unwrap();
    assert!(html.contains("私密文档"));
    assert!(!html.contains("Bold"));
    assert!(!html.contains("secret"));
    assert!(!html.contains("og:title"));
    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!sitemap.contains("seo-doc"));

    // /main appears in sitemap while public and indexable.
    let sitemap = anonymous
        .get(format!("{}/sitemap.xml", server.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(sitemap.contains("/main</loc>"));
}
