use crate::settings::{messages_file, settings_file, Settings};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{broadcast, oneshot};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    /// "image" | "file"
    pub kind: String,
    pub mime: String,
    /// Data URL (images / binary files) or text content (text files).
    pub data: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolActivity {
    pub name: String,
    pub summary: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    /// "user" | "assistant"
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    pub created_at: i64,
    #[serde(default)]
    pub sent_at: Option<i64>,
    #[serde(default)]
    pub seen_at: Option<i64>,
    #[serde(default)]
    pub error: bool,
    #[serde(default)]
    pub streaming: bool,
    #[serde(default)]
    pub activity: Vec<ToolActivity>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PendingConfirm {
    pub id: String,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub amount: Option<String>,
    #[serde(default)]
    pub recipient: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub generating: bool,
    pub activity: Option<String>,
    pub generating_id: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub tailscale_ip: String,
    pub port: u16,
    pub url: String,
    pub version: String,
    pub platform: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StateSnapshot {
    pub settings: Settings,
    pub messages: Vec<Message>,
    pub status: Status,
    pub pending_confirms: Vec<PendingConfirm>,
    pub info: Info,
    /// True inside the desktop Tauri window, false when served to a phone browser.
    pub desktop: bool,
    pub app_version: String,
    /// State of the built-in Default AI engine (GPU, models, download progress).
    pub engine: crate::engine::EngineStatus,
}

pub struct Inner {
    pub settings: RwLock<Settings>,
    pub messages: RwLock<Vec<Message>>,
    pub status: RwLock<Status>,
    pub events: broadcast::Sender<String>,
    pub pending_confirms: Mutex<HashMap<String, PendingConfirm>>,
    pub confirm_tx: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    pub cancel: AtomicBool,
    pub data_dir: PathBuf,
    pub info: RwLock<Info>,
    pub server_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub app: std::sync::OnceLock<tauri::AppHandle>,
    pub engine: crate::engine::EngineManager,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl AppState {
    pub fn new(data_dir: PathBuf, info: Info) -> Self {
        let (tx, _rx) = broadcast::channel::<String>(1024);
        let mut settings: Settings = std::fs::read_to_string(settings_file(&data_dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        settings.sanitize();
        let messages: Vec<Message> = std::fs::read_to_string(messages_file(&data_dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Anything left streaming from a previous run is no longer live.
        let messages: Vec<Message> = messages
            .into_iter()
            .map(|mut m| {
                m.streaming = false;
                m
            })
            .collect();
        let engine = crate::engine::EngineManager::new(data_dir.clone());
        Self(Arc::new(Inner {
            settings: RwLock::new(settings),
            messages: RwLock::new(messages),
            status: RwLock::new(Status::default()),
            events: tx,
            pending_confirms: Mutex::new(HashMap::new()),
            confirm_tx: Mutex::new(HashMap::new()),
            cancel: AtomicBool::new(false),
            data_dir,
            info: RwLock::new(info),
            server_task: Mutex::new(None),
            app: std::sync::OnceLock::new(),
            engine,
        }))
    }

    pub fn settings(&self) -> Settings {
        self.0.settings.read().unwrap().clone()
    }

    pub fn messages(&self) -> Vec<Message> {
        self.0.messages.read().unwrap().clone()
    }

    pub fn status(&self) -> Status {
        self.0.status.read().unwrap().clone()
    }

    pub fn info(&self) -> Info {
        self.0.info.read().unwrap().clone()
    }

    /// Broadcast an event to every connected UI (desktop window + phone browsers).
    pub fn emit(&self, kind: &str, payload: serde_json::Value) {
        let ev = serde_json::json!({ "kind": kind, "payload": payload });
        if let Ok(s) = serde_json::to_string(&ev) {
            let _ = self.0.events.send(s);
        }
    }

    /// Same, plus the Tauri window's own event bus (used for panel open/close).
    pub fn emit_all(&self, kind: &str, payload: serde_json::Value) {
        self.emit(kind, payload.clone());
        if let Some(app) = self.0.app.get() {
            use tauri::Emitter;
            let _ = app.emit("openslave", serde_json::json!({ "kind": kind, "payload": payload }));
        }
    }

    pub fn snapshot(&self, desktop: bool) -> StateSnapshot {
        let pending = self
            .0
            .pending_confirms
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        StateSnapshot {
            settings: self.settings(),
            messages: self.messages(),
            status: self.status(),
            pending_confirms: pending,
            info: self.info(),
            desktop,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            engine: self.0.engine.status(),
        }
    }

    pub fn engine(&self) -> &crate::engine::EngineManager {
        &self.0.engine
    }

    pub fn save_settings(&self, s: &Settings) {
        let _ = std::fs::create_dir_all(&self.0.data_dir);
        if let Ok(json) = serde_json::to_string_pretty(s) {
            let _ = std::fs::write(settings_file(&self.0.data_dir), json);
        }
    }

    pub fn save_messages(&self) {
        let msgs = self.messages();
        let _ = std::fs::create_dir_all(&self.0.data_dir);
        if let Ok(json) = serde_json::to_string(&msgs) {
            let _ = std::fs::write(messages_file(&self.0.data_dir), json);
        }
    }

    pub fn push_message(&self, msg: Message) {
        self.0.messages.write().unwrap().push(msg.clone());
        self.save_messages();
        if let Ok(v) = serde_json::to_value(&msg) {
            self.emit("message_added", v);
        }
    }

    /// Mutate a message in place, persist, and emit a full `message_updated`.
    pub fn update_message<F: FnOnce(&mut Message)>(&self, id: &str, f: F) -> Option<Message> {
        let updated = {
            let mut msgs = self.0.messages.write().unwrap();
            let m = msgs.iter_mut().find(|m| m.id == id)?;
            f(m);
            m.clone()
        };
        self.save_messages();
        if let Ok(v) = serde_json::to_value(&updated) {
            self.emit("message_updated", v);
        }
        Some(updated)
    }

    pub fn append_delta(&self, id: &str, delta: &str) -> Option<Message> {
        let updated = {
            let mut msgs = self.0.messages.write().unwrap();
            let m = msgs.iter_mut().find(|m| m.id == id)?;
            m.content.push_str(delta);
            m.clone()
        };
        self.emit(
            "message_delta",
            serde_json::json!({ "id": id, "delta": delta }),
        );
        Some(updated)
    }

    pub fn clear_messages(&self) {
        self.0.messages.write().unwrap().clear();
        self.save_messages();
        self.emit("messages_cleared", serde_json::json!({}));
    }

    pub fn set_status(&self, generating: bool, activity: Option<String>, generating_id: Option<String>) {
        let st = Status {
            generating,
            activity,
            generating_id,
        };
        *self.0.status.write().unwrap() = st.clone();
        if let Ok(v) = serde_json::to_value(&st) {
            self.emit("status", v);
        }
    }

    pub fn cancel_requested(&self) -> bool {
        self.0.cancel.load(Ordering::SeqCst)
    }

    pub fn set_cancel(&self, v: bool) {
        self.0.cancel.store(v, Ordering::SeqCst);
    }

    /// Resolve a pending confirmation. Returns true when the id was pending.
    pub fn resolve_confirm(&self, id: &str, approve: bool) -> bool {
        let sender = self.0.confirm_tx.lock().unwrap().remove(id);
        let Some(tx) = sender else { return false };
        self.0.pending_confirms.lock().unwrap().remove(id);
        let _ = tx.send(approve);
        self.emit(
            "confirm_resolved",
            serde_json::json!({ "id": id, "approved": approve }),
        );
        true
    }

    /// Ask the user to approve something (payments). Blocks until they answer or 5 minutes pass.
    pub async fn ask_confirm(&self, title: &str, detail: &str, amount: Option<String>, recipient: Option<String>) -> bool {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel::<bool>();
        let pending = PendingConfirm {
            id: id.clone(),
            title: title.to_string(),
            detail: detail.to_string(),
            amount,
            recipient,
            created_at: chrono::Utc::now().timestamp_millis(),
        };
        self.0.confirm_tx.lock().unwrap().insert(id.clone(), tx);
        self.0.pending_confirms.lock().unwrap().insert(id.clone(), pending.clone());
        if let Ok(v) = serde_json::to_value(&pending) {
            self.emit("confirm_request", v);
        }
        match tokio::time::timeout(std::time::Duration::from_secs(300), rx).await {
            Ok(Ok(approved)) => {
                self.0.pending_confirms.lock().unwrap().remove(&id);
                approved
            }
            _ => {
                self.0.confirm_tx.lock().unwrap().remove(&id);
                self.0.pending_confirms.lock().unwrap().remove(&id);
                self.emit("confirm_resolved", serde_json::json!({ "id": id, "approved": false }));
                false
            }
        }
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
