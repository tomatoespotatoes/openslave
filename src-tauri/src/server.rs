//! HTTP server on 0.0.0.0:7452. Serves the same embedded UI to phones (over
//! Tailscale) and exposes the REST + SSE API the desktop window also uses.

use crate::llm;
use crate::settings::Settings;
use crate::state::{new_id, now_ms, AppState, Attachment, Info, Message};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;

#[derive(RustEmbed)]
#[folder = "../dist"]
struct Assets;

pub fn info(port: u16) -> Info {
    let ip = tailscale_ip();
    Info {
        url: format!("http://{ip}:{port}"),
        tailscale_ip: ip,
        port,
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
    }
}

/// Find the Tailscale (100.64.0.0/10 or fd7a:115c:a1e0::/48) address on this machine.
pub fn tailscale_ip() -> String {
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in &ifaces {
            if let IpAddr::V4(v4) = iface.ip() {
                let o = v4.octets();
                if o[0] == 100 && (o[1] & 0xc0) == 64 {
                    return v4.to_string();
                }
            }
        }
        for iface in &ifaces {
            if let IpAddr::V6(v6) = iface.ip() {
                let segs = v6.segments();
                if segs[0] == 0xfd7a && segs[1] == 0x115c && segs[2] == 0xa1e0 {
                    return v6.to_string();
                }
            }
        }
    }
    // Fallback: the address used to reach the internet.
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if let IpAddr::V4(v4) = addr.ip() {
                    return v4.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/state", get(get_state))
        .route("/api/events", get(events))
        .route("/api/ws", get(ws_events))
        .route("/api/messages", post(send_message).delete(clear_messages))
        .route("/api/cancel", post(cancel))
        .route("/api/settings", post(update_settings))
        .route("/api/confirm/{id}", post(resolve_confirm))
        .route("/api/rename", post(rename))
        .route("/api/engine/status", get(engine_status))
        .route("/api/engine/download", post(engine_download))
        .route("/api/engine/cancel", post(engine_cancel))
        .route("/api/engine/load", post(engine_load))
        .route("/api/engine/unload", post(engine_unload))
        .fallback(static_asset)
        .layer(tower_http::cors::CorsLayer::permissive())
        .with_state(state)
}

async fn ws_events(
    ws: axum::extract::ws::WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let rx = state.0.events.subscribe();
    ws.on_upgrade(move |mut socket| async move {
        let mut rx = rx;
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    Ok(text) => {
                        if socket.send(axum::extract::ws::Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
                incoming = socket.recv() => match incoming {
                    Some(Ok(axum::extract::ws::Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
            }
        }
    })
}

pub async fn run(state: AppState, port: u16) {
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("OpenSlave: could not bind port {port}: {e}");
            return;
        }
    };
    let app = build_router(state);
    if let Err(e) = axum::serve(listener, app).await {
        eprintln!("OpenSlave: server stopped: {e}");
    }
}

async fn index() -> Response {
    match Assets::get("index.html") {
        Some(content) => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
            content.data.into_owned(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "UI not built").into_response(),
    }
}

async fn static_asset(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response();
    }
    let Some(content) = Assets::get(path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    (
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
        ],
        content.data.into_owned(),
    )
        .into_response()
}

async fn get_state(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    // Requests from the embedded desktop window carry the Tauri origin. A phone on the
    // Tailscale network has no Origin header, so it is treated as remote.
    let origin = headers.get("origin").and_then(|v| v.to_str().ok()).unwrap_or("");
    let desktop = origin.starts_with("tauri://")
        || origin.starts_with("http://tauri.localhost")
        || origin.starts_with("https://tauri.localhost")
        || origin.starts_with("http://127.0.0.1:7452")
        || origin.starts_with("http://localhost:7452")
        || origin.starts_with("http://[::1]:7452");
    Json(json!(state.snapshot(desktop)))
}

/// The phone UI must not be able to reconfigure the agent or run its tools.
fn is_remote(headers: &HeaderMap) -> bool {
    let origin = headers.get("origin").and_then(|v| v.to_str().ok()).unwrap_or("");
    let desktop = origin.starts_with("tauri://")
        || origin.starts_with("http://tauri.localhost")
        || origin.starts_with("https://tauri.localhost");
    let local = origin.starts_with("http://127.0.0.1:7452")
        || origin.starts_with("http://localhost:7452")
        || origin.starts_with("http://[::1]:7452");
    !(desktop || local)
}

/// Convenience for callers that want the plain (non-desktop) snapshot.
#[allow(dead_code)]
fn _snapshot_web(state: &AppState) -> Value {
    json!(state.snapshot(false))
}

/// Server-sent events endpoint (used for quick debugging; the UI uses /api/ws).
async fn events(State(state): State<AppState>) -> Response {
    use axum::body::Body;
    use futures_util::stream;
    let rx = state.0.events.subscribe();
    let body = stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(text) => {
                    let frame = format!("data: {text}\n\n");
                    return Some((Ok::<_, std::convert::Infallible>(frame), rx));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return None,
            }
        }
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from_stream(body))
        .unwrap()
}

#[derive(Deserialize)]
struct SendBody {
    #[serde(default)]
    text: String,
    #[serde(default)]
    attachments: Vec<Attachment>,
}

async fn send_message(State(state): State<AppState>, Json(body): Json<SendBody>) -> Json<Value> {
    if state.status().generating {
        return Json(json!({ "ok": false, "error": "The agent is still responding." }));
    }
    let text = body.text.trim().to_string();
    if text.is_empty() && body.attachments.is_empty() {
        return Json(json!({ "ok": false, "error": "Message is empty." }));
    }
    let id = new_id();
    let msg = Message {
        id: id.clone(),
        role: "user".into(),
        content: text,
        attachments: body.attachments,
        created_at: now_ms(),
        sent_at: Some(now_ms()),
        seen_at: None,
        error: false,
        streaming: false,
        activity: vec![],
    };
    state.push_message(msg);
    llm::spawn_generation(state.clone(), id.clone());
    Json(json!({ "ok": true, "id": id }))
}

async fn cancel(State(state): State<AppState>) -> Json<Value> {
    if state.status().generating {
        state.set_cancel(true);
    }
    Json(json!({ "ok": true }))
}

async fn clear_messages(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "Chat history can only be cleared on the desktop." }));
    }
    if state.status().generating {
        return Json(json!({ "ok": false, "error": "The agent is still responding." }));
    }
    state.clear_messages();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct RenameBody {
    name: String,
}

async fn rename(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<RenameBody>) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "Settings can only be changed on the desktop." }));
    }
    let mut s = state.settings();
    s.agent_name = body.name;
    s.sanitize();
    *state.0.settings.write().unwrap() = s.clone();
    state.save_settings(&s);
    state.emit("settings", json!(s));
    Json(json!(s))
}

async fn engine_status(State(state): State<AppState>) -> Json<Value> {
    state.engine().refresh();
    Json(json!(state.engine().status()))
}

async fn engine_download(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "The engine can only be managed on the desktop." }));
    }
    let engine = state.engine().clone();
    let st = state.clone();
    tokio::spawn(async move {
        let _ = engine.download(st).await;
    });
    Json(json!({ "ok": true }))
}

async fn engine_cancel(State(state): State<AppState>) -> Json<Value> {
    state.engine().cancel_download();
    Json(json!({ "ok": true }))
}

async fn engine_load(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "The engine can only be managed on the desktop." }));
    }
    let engine = state.engine().clone();
    if engine.is_ready() {
        return Json(json!({ "ok": true }));
    }
    if engine.status().state != "ready" {
        engine.refresh();
        if engine.status().state != "ready" {
            return Json(json!({ "ok": false, "error": engine.status().detail, "status": engine.status() }));
        }
    }
    if engine.inner.load_started.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Json(json!({ "ok": true, "loading": true }));
    }
    let st = state.clone();
    tokio::task::spawn_blocking(move || {
        let res = engine.load_sync(&st);
        engine.inner.load_started.store(false, std::sync::atomic::Ordering::SeqCst);
        if let Err(e) = res {
            engine.set_status(|s| {
                s.state = "error".into();
                s.detail = e.clone();
                s.error = Some(e);
            });
            st.emit("engine", json!(engine.status()));
        }
    });
    Json(json!({ "ok": true }))
}

async fn engine_unload(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "The engine can only be managed on the desktop." }));
    }
    state.engine().unload();
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct ConfirmBody {
    approve: bool,
}

async fn resolve_confirm(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(body): Json<ConfirmBody>,
) -> Json<Value> {
    let ok = state.resolve_confirm(&id, body.approve);
    Json(json!({ "ok": ok }))
}

async fn update_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(patch): Json<Value>,
) -> Json<Value> {
    if is_remote(&headers) {
        return Json(json!({ "ok": false, "error": "Settings can only be changed on the desktop." }));
    }
    let mut current = serde_json::to_value(state.settings()).unwrap_or_else(|_| json!({}));
    if let (Some(obj), Some(patch_obj)) = (current.as_object_mut(), patch.as_object()) {
        for (k, v) in patch_obj {
            // Never let a client blank out an existing secret by sending empty string unless intended.
            obj.insert(k.clone(), v.clone());
        }
    }
    let mut s: Settings = serde_json::from_value(current).unwrap_or_default();
    s.sanitize();
    let port_changed = s.port != state.settings().port;
    *state.0.settings.write().unwrap() = s.clone();
    state.save_settings(&s);
    state.emit("settings", json!(s));
    if port_changed {
        restart_server(state.clone(), s.port);
    }
    Json(json!(s))
}

pub fn restart_server(state: AppState, port: u16) {
    {
        let mut info = state.0.info.write().unwrap();
        info.port = port;
        info.url = format!("http://{}:{port}", info.tailscale_ip);
    }
    state.emit("info", json!(state.info()));
    let mut slot = state.0.server_task.lock().unwrap();
    if let Some(handle) = slot.take() {
        handle.abort();
    }
    let st = state.clone();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        run(st, port).await;
    });
    *slot = Some(handle);
}

/// Convenience for the Tauri window: full snapshot serialized for JS.
pub fn snapshot_json(state: &AppState) -> Value {
    json!(state.snapshot(true))
}

#[allow(dead_code)]
pub type SharedRouter = Arc<Router>;
