//! Chat orchestration: builds provider payloads (OpenAI or Anthropic format),
//! streams tokens, runs the desktop tool loop, and updates message state.

use crate::settings::Settings;
use crate::state::{now_ms, AppState, Attachment, Message, ToolActivity};
use crate::tools::{self, ToolOutcome};
use futures_util::StreamExt;
use serde_json::{json, Value};

use crate::tools::ToolCall;

#[derive(Clone, Debug)]
enum TurnItem {
    User {
        text: String,
        images: Vec<(String, String)>,
    },
    Assistant {
        text: String,
        tool_calls: Vec<ToolCall>,
    },
    Tool {
        call_id: String,
        #[allow(dead_code)]
        name: String,
        text: String,
        image: Option<(String, String)>,
    },
}

fn parse_data_url(data: &str) -> Option<(String, String)> {
    let rest = data.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.split(';').next().unwrap_or("application/octet-stream").to_string();
    let payload = if meta.contains(";base64") {
        payload.to_string()
    } else {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(payload.as_bytes())
    };
    Some((mime, payload))
}

fn is_image_attachment(a: &Attachment) -> bool {
    a.kind == "image" || a.mime.starts_with("image/")
}

/// True when the user's message is just small talk (greeting, thanks, goodbye)
/// so tools should not be offered or run for it.
fn is_small_talk(text: &str, agent_name: &str) -> bool {
    const WORDS: &[&str] = &[
        "hi", "hii", "hiii", "hey", "heyy", "heyyy", "hello", "helo", "helloo", "yo", "sup", "hiya", "howdy",
        "gm", "gn", "morning", "evening", "thanks", "thank", "thx", "ty", "ok", "okay", "k", "kk", "cool",
        "nice", "great", "awesome", "bye", "goodbye", "cya", "lol", "haha", "hahaha", "please", "yes", "no",
        "yeah", "yep", "nope", "sure", "alright", "fine", "how", "are", "you", "u", "doing", "whats", "what's",
        "up", "is", "it", "going", "today", "there", "friend", "buddy", "mate", "pal", "good", "fine", "and",
        "the", "a", "im", "i'm", "i", "am", "so", "very", "much", "a", "lot", "really", "just", "saying",
    ];
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect();
    let name = agent_name.trim().to_lowercase();
    let words: Vec<&str> = cleaned.split_whitespace().filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 8 {
        return false;
    }
    words.iter().all(|w| WORDS.contains(w) || (!name.is_empty() && *w == name))
}

/// Pick the number of Dory2 refinement passes for a request. Small talk gets
/// a single pass (no rewrite rounds), short questions get two, everything else
/// (and anything involving tools or images) gets the full loop count.
fn pick_loops(text: &str, agent_name: &str, tools_on: bool, has_image: bool) -> usize {
    let t = text.trim();
    if is_small_talk(t, agent_name) && !has_image {
        // "hey" or "thanks" needs no refinement; a question like
        // "hi, how are you?" gets one quick polish pass.
        return if t.contains('?') { 2 } else { 1 };
    }
    let lower = t.to_lowercase();
    // Coding, multi-step and long prompts get the full loop; every other
    // request defaults to 3 passes (the sweet spot for latency and quality).
    let complex = t.chars().count() > 400
        || t.contains('`')
        || t.contains('\n')
        || [
            "write a", "write code", "gimme a code", "give me code", "script", "function", "class ", "rust",
            "python", "javascript", "typescript", "sql", "regex", "debug", "compile", "refactor", "implement",
            "algorithm", "step by step", "plan", "compare", "analyze", "solve", "prove", "derive",
        ]
        .iter()
        .any(|k| lower.contains(k));
    let _ = tools_on;
    if complex {
        crate::engine::DEFAULT_LOOPS as usize
    } else {
        3
    }
}

/// Choose whether tools should be offered for the latest user turn.
fn should_offer_tools(desktop_enabled: bool, agent_name: &str, items: &[TurnItem]) -> bool {
    if !desktop_enabled {
        return false;
    }
    // A tool loop that is already running keeps its tools.
    if items.iter().any(|it| matches!(it, TurnItem::Tool { .. })) {
        return true;
    }
    match items.iter().rev().find(|it| matches!(it, TurnItem::User { .. })) {
        Some(TurnItem::User { text, images }) => !images.is_empty() || !is_small_talk(text, agent_name),
        _ => true,
    }
}

fn build_turn_items(messages: &[Message], exclude_assistant_id: Option<&str>) -> Vec<TurnItem> {
    let mut items = Vec::new();
    for m in messages {
        if Some(m.id.as_str()) == exclude_assistant_id {
            continue;
        }
        if m.role == "user" {
            let mut images = Vec::new();
            let mut text = m.content.clone();
            for a in &m.attachments {
                if is_image_attachment(a) {
                    if let Some(img) = parse_data_url(&a.data) {
                        images.push(img);
                    }
                } else if a.mime.starts_with("text/") || a.kind == "text" {
                    text.push_str(&format!("\n\n[Attached file: {}]\n{}", a.name, a.data));
                } else if let Some((mime, b64)) = parse_data_url(&a.data) {
                    // Non-image binary: tell the model what was attached.
                    text.push_str(&format!(
                        "\n\n[Attached file: {} ({}, {} bytes, base64 omitted)]",
                        a.name,
                        mime,
                        b64.len()
                    ));
                } else {
                    text.push_str(&format!("\n\n[Attached file: {}]", a.name));
                }
            }
            items.push(TurnItem::User { text, images });
        } else if m.role == "assistant" && !m.content.trim().is_empty() {
            items.push(TurnItem::Assistant {
                text: m.content.clone(),
                tool_calls: vec![],
            });
        }
    }
    items
}

fn openai_url(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if b.ends_with("/chat/completions") {
        b.to_string()
    } else if b.ends_with("/v1") {
        format!("{b}/chat/completions")
    } else {
        format!("{b}/v1/chat/completions")
    }
}

fn anthropic_url(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if b.ends_with("/messages") {
        b.to_string()
    } else if b.ends_with("/v1") {
        format!("{b}/messages")
    } else {
        format!("{b}/v1/messages")
    }
}

fn openai_messages(settings: &Settings, items: &[TurnItem], tools_json: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    out.push(json!({ "role": "system", "content": crate::engine::chat::system_prompt(&settings.system_prompt, &settings.agent_name, false) }));
    for item in items {
        match item {
            TurnItem::User { text, images } => {
                if images.is_empty() {
                    out.push(json!({ "role": "user", "content": text }));
                } else {
                    let mut parts = Vec::new();
                    if !text.trim().is_empty() {
                        parts.push(json!({ "type": "text", "text": text }));
                    }
                    for (mime, b64) in images {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": { "url": format!("data:{mime};base64,{b64}") }
                        }));
                    }
                    out.push(json!({ "role": "user", "content": parts }));
                }
            }
            TurnItem::Assistant { text, tool_calls } => {
                if tool_calls.is_empty() {
                    out.push(json!({ "role": "assistant", "content": text }));
                } else {
                    let calls: Vec<Value> = tool_calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id,
                                "type": "function",
                                "function": { "name": c.name, "arguments": if c.arguments.trim().is_empty() { "{}" } else { c.arguments.as_str() } }
                            })
                        })
                        .collect();
                    let mut msg = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) } });
                    msg["tool_calls"] = json!(calls);
                    out.push(msg);
                }
            }
            TurnItem::Tool { call_id, text, image, .. } => {
                out.push(json!({ "role": "tool", "tool_call_id": call_id, "content": text }));
                if let Some((mime, b64)) = image {
                    // A follow-up user message keeps images portable across OpenAI-compatible servers.
                    out.push(json!({
                        "role": "user",
                        "content": [
                            { "type": "text", "text": "Image returned by the tool call above:" },
                            { "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{b64}") } }
                        ]
                    }));
                }
            }
        }
    }
    let _ = tools_json;
    out
}

fn anthropic_messages(items: &[TurnItem]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let push_user_blocks = |out: &mut Vec<Value>, blocks: Vec<Value>| {
        if blocks.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut() {
            if last.get("role").and_then(|r| r.as_str()) == Some("user") {
                if let Some(arr) = last.get_mut("content").and_then(|c| c.as_array_mut()) {
                    arr.extend(blocks);
                    return;
                }
            }
        }
        out.push(json!({ "role": "user", "content": blocks }));
    };
    for item in items {
        match item {
            TurnItem::User { text, images } => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() || images.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for (mime, b64) in images {
                    blocks.push(json!({
                        "type": "image",
                        "source": { "type": "base64", "media_type": mime, "data": b64 }
                    }));
                }
                out.push(json!({ "role": "user", "content": blocks }));
            }
            TurnItem::Assistant { text, tool_calls } => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for c in tool_calls {
                    let input: Value = serde_json::from_str(&c.arguments).unwrap_or_else(|_| json!({}));
                    blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "..." }));
                }
                out.push(json!({ "role": "assistant", "content": blocks }));
            }
            TurnItem::Tool { call_id, text, image, .. } => {
                let mut content = vec![json!({ "type": "text", "text": text })];
                if let Some((mime, b64)) = image {
                    content.push(json!({
                        "type": "image",
                        "source": { "type": "base64", "media_type": mime, "data": b64 }
                    }));
                }
                push_user_blocks(&mut out, vec![json!({ "type": "tool_result", "tool_use_id": call_id, "content": content })]);
            }
        }
    }
    out
}

fn anthropic_tools(defs: &[Value]) -> Vec<Value> {
    defs.iter()
        .filter_map(|d| d.get("function"))
        .map(|f| {
            json!({
                "name": f.get("name").cloned().unwrap_or(json!("")),
                "description": f.get("description").cloned().unwrap_or(json!("")),
                "input_schema": f.get("parameters").cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} }))
            })
        })
        .collect()
}

struct StreamResult {
    text: String,
    tool_calls: Vec<ToolCall>,
    error: Option<String>,
}

struct DeltaSink<'a> {
    state: &'a AppState,
    assistant_id: &'a str,
    user_id: &'a str,
    first_token_seen: bool,
}

impl<'a> DeltaSink<'a> {
    fn text(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        self.mark_seen();
        self.state.append_delta(self.assistant_id, delta);
    }
    fn mark_seen(&mut self) {
        if !self.first_token_seen {
            self.first_token_seen = true;
            let now = now_ms();
            self.state.update_message(self.user_id, |m| {
                if m.seen_at.is_none() {
                    m.seen_at = Some(now);
                }
            });
        }
    }
}

async fn stream_openai(
    client: &reqwest::Client,
    settings: &Settings,
    items: &[TurnItem],
    tools_json: &[Value],
    sink: &mut DeltaSink<'_>,
) -> StreamResult {
    let url = openai_url(&settings.base_url);
    let mut body = json!({
        "model": settings.model,
        "messages": openai_messages(settings, items, tools_json),
        "stream": true,
    });
    if !tools_json.is_empty() {
        body["tools"] = json!(tools_json);
        body["tool_choice"] = json!("auto");
    }
    let mut req = client.post(&url).header("Content-Type", "application/json").json(&body);
    if !settings.api_key.trim().is_empty() {
        req = req.bearer_auth(settings.api_key.trim());
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return StreamResult {
                text: String::new(),
                tool_calls: vec![],
                error: Some(format!("Couldn't reach the model at {url}: {e}")),
            }
        }
    };
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(600).collect();
        return StreamResult {
            text: String::new(),
            tool_calls: vec![],
            error: Some(format!("Model endpoint returned HTTP {status}: {snippet}")),
        };
    }
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    // Some local servers ignore stream=true and reply with one JSON document.
    if content_type.contains("application/json") && !content_type.contains("event-stream") {
        let text = resp.text().await.unwrap_or_default();
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => {
                let msg = &v["choices"][0]["message"];
                let content = msg["content"].as_str().unwrap_or("").to_string();
                if !content.is_empty() {
                    sink.text(&content);
                }
                let mut calls = Vec::new();
                if let Some(arr) = msg["tool_calls"].as_array() {
                    for c in arr {
                        calls.push(ToolCall {
                            id: c["id"].as_str().unwrap_or("").to_string(),
                            name: c["function"]["name"].as_str().unwrap_or("").to_string(),
                            arguments: c["function"]["arguments"].as_str().unwrap_or("{}").to_string(),
                        });
                    }
                }
                return StreamResult { text: content, tool_calls: calls, error: None };
            }
            Err(e) => {
                return StreamResult {
                    text: String::new(),
                    tool_calls: vec![],
                    error: Some(format!("Invalid JSON from model endpoint: {e}")),
                }
            }
        }
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut text = String::new();
    let mut calls: std::collections::BTreeMap<usize, ToolCall> = std::collections::BTreeMap::new();
    let mut error: Option<String> = None;

    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                error = Some(format!("Stream interrupted: {e}"));
                break;
            }
        };
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf.drain(..=pos);
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            if let Some(err) = v.get("error") {
                let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("model error");
                error = Some(format!("Model error: {msg}"));
                break;
            }
            let Some(choice) = v["choices"].get(0) else { continue };
            let delta = &choice["delta"];
            if let Some(c) = delta["content"].as_str() {
                if !c.is_empty() {
                    sink.text(c);
                    text.push_str(c);
                }
            } else if let Some(arr) = delta["content"].as_array() {
                for part in arr {
                    if let Some(c) = part["text"].as_str() {
                        if !c.is_empty() {
                            sink.text(c);
                            text.push_str(c);
                        }
                    }
                }
            }
            if let Some(tcs) = delta["tool_calls"].as_array() {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    let entry = calls.entry(idx).or_insert_with(|| ToolCall {
                        id: String::new(),
                        name: String::new(),
                        arguments: String::new(),
                    });
                    if let Some(id) = tc["id"].as_str() {
                        if !id.is_empty() {
                            entry.id = id.to_string();
                        }
                    }
                    if let Some(n) = tc["function"]["name"].as_str() {
                        if !n.is_empty() {
                            entry.name.push_str(n);
                        }
                    }
                    if let Some(a) = tc["function"]["arguments"].as_str() {
                        entry.arguments.push_str(a);
                    }
                    sink.mark_seen();
                }
            }
        }
        if error.is_some() {
            break;
        }
    }
    let ordered: Vec<ToolCall> = calls
        .into_iter()
        .map(|(i, mut c)| {
            if c.id.is_empty() {
                c.id = format!("call_{i}");
            }
            c
        })
        .collect();
    StreamResult { text, tool_calls: ordered, error }
}

async fn stream_anthropic(
    client: &reqwest::Client,
    settings: &Settings,
    items: &[TurnItem],
    tools_json: &[Value],
    sink: &mut DeltaSink<'_>,
) -> StreamResult {
    let url = anthropic_url(&settings.base_url);
    let mut body = json!({
        "model": settings.model,
        "max_tokens": 4096,
        "system": crate::engine::chat::system_prompt(&settings.system_prompt, &settings.agent_name, false),
        "messages": anthropic_messages(items),
        "stream": true,
    });
    if !tools_json.is_empty() {
        body["tools"] = json!(anthropic_tools(tools_json));
    }
    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("anthropic-version", "2023-06-01")
        .json(&body);
    if !settings.api_key.trim().is_empty() {
        req = req.header("x-api-key", settings.api_key.trim());
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return StreamResult {
                text: String::new(),
                tool_calls: vec![],
                error: Some(format!("Couldn't reach the model at {url}: {e}")),
            }
        }
    };
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(600).collect();
        return StreamResult {
            text: String::new(),
            tool_calls: vec![],
            error: Some(format!("Model endpoint returned HTTP {status}: {snippet}")),
        };
    }
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if content_type.contains("application/json") && !content_type.contains("event-stream") {
        let raw = resp.text().await.unwrap_or_default();
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => {
                let mut text = String::new();
                let mut calls = Vec::new();
                if let Some(blocks) = v["content"].as_array() {
                    for b in blocks {
                        match b["type"].as_str() {
                            Some("text") => {
                                let t = b["text"].as_str().unwrap_or("");
                                if !t.is_empty() {
                                    sink.text(t);
                                    text.push_str(t);
                                }
                            }
                            Some("tool_use") => calls.push(ToolCall {
                                id: b["id"].as_str().unwrap_or("").to_string(),
                                name: b["name"].as_str().unwrap_or("").to_string(),
                                arguments: b["input"].to_string(),
                            }),
                            _ => {}
                        }
                    }
                }
                return StreamResult { text, tool_calls: calls, error: None };
            }
            Err(e) => {
                return StreamResult {
                    text: String::new(),
                    tool_calls: vec![],
                    error: Some(format!("Invalid JSON from model endpoint: {e}")),
                }
            }
        }
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut text = String::new();
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut error: Option<String> = None;

    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                error = Some(format!("Stream interrupted: {e}"));
                break;
            }
        };
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line = buf[..pos].trim().to_string();
            buf.drain(..=pos);
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            match v["type"].as_str().unwrap_or("") {
                "content_block_start" => {
                    let block = &v["content_block"];
                    if block["type"].as_str() == Some("tool_use") {
                        calls.push(ToolCall {
                            id: block["id"].as_str().unwrap_or("").to_string(),
                            name: block["name"].as_str().unwrap_or("").to_string(),
                            arguments: String::new(),
                        });
                        sink.mark_seen();
                    }
                }
                "content_block_delta" => {
                    let delta = &v["delta"];
                    match delta["type"].as_str().unwrap_or("") {
                        "text_delta" => {
                            let t = delta["text"].as_str().unwrap_or("");
                            if !t.is_empty() {
                                sink.text(t);
                                text.push_str(t);
                            }
                        }
                        "input_json_delta" => {
                            if let Some(c) = calls.last_mut() {
                                c.arguments.push_str(delta["partial_json"].as_str().unwrap_or(""));
                            }
                        }
                        _ => {}
                    }
                }
                "error" => {
                    let msg = v["error"]["message"].as_str().unwrap_or("model error");
                    error = Some(format!("Model error: {msg}"));
                }
                "message_stop" => {}
                _ => {}
            }
        }
        if error.is_some() {
            break;
        }
    }
    for c in calls.iter_mut() {
        if c.arguments.trim().is_empty() {
            c.arguments = "{}".into();
        }
    }
    StreamResult { text, tool_calls: calls, error }
}

/// One round through the built-in Default engine: ensure the models are loaded
/// onto the GPU (downloading them on first use if needed), build engine
/// messages, run Dory2's 4x loop streaming the final pass, then execute any
/// `<tool_call>` blocks. Returns (error, had_tool_call).
async fn run_default_round(
    state: &AppState,
    settings: &Settings,
    assistant_id: &str,
    user_id: &str,
    items: &mut Vec<TurnItem>,
) -> (Option<String>, bool) {
    use crate::engine::chat::{self, BuiltMessage};

    let engine = state.engine().clone();
    loop {
        let st = engine.status();
        if engine.is_ready() {
            break;
        }
        match st.state.as_str() {
            "download" => {
                state.set_status(true, Some("Downloading default models…".into()), Some(assistant_id.into()));
                if let Err(e) = engine.download(state.clone()).await {
                    return (Some(format!("Couldn't download the default models: {e}")), false);
                }
            }
            "downloading" => {
                let detail = if st.detail.is_empty() { "Downloading default models…".to_string() } else { st.detail.clone() };
                state.set_status(true, Some(detail), Some(assistant_id.into()));
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            }
            "ready" => {
                if engine.inner.load_started.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    // Another load is already in flight.
                    state.set_status(true, Some("Loading Dory2.0-4B into VRAM…".into()), Some(assistant_id.into()));
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    continue;
                }
                state.set_status(true, Some("Loading Dory2.0-4B into VRAM…".into()), Some(assistant_id.into()));
                let st2 = state.clone();
                let eng = engine.clone();
                let res = tauri::async_runtime::spawn_blocking(move || eng.load_sync(&st2)).await;
                engine.inner.load_started.store(false, std::sync::atomic::Ordering::SeqCst);
                match res {
                    Ok(Ok(())) => continue,
                    Ok(Err(e)) => return (Some(e), false),
                    Err(e) => return (Some(format!("Engine load failed: {e}")), false),
                }
            }
            "loading" => {
                let detail = if st.detail.is_empty() { "Loading models into VRAM…".to_string() } else { st.detail.clone() };
                state.set_status(true, Some(detail), Some(assistant_id.into()));
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            _ => {
                let detail = if st.detail.is_empty() {
                    "Default engine unavailable".to_string()
                } else {
                    st.detail.clone()
                };
                return (Some(detail), false);
            }
        }
    }

    let mut built: Vec<BuiltMessage> = Vec::new();
    for it in items.iter() {
        match it {
            TurnItem::User { text, images } => {
                let mut t = text.clone();
                if !images.is_empty() {
                    let captions = caption_images(&engine, images).await;
                    if !captions.is_empty() {
                        t.push_str("\n\n[Attached image description]\n");
                        t.push_str(&captions.join("\n"));
                    }
                }
                built.push(BuiltMessage::User { text: t, images: vec![] });
            }
            TurnItem::Assistant { text, tool_calls } => {
                let tc = tool_calls.first().cloned();
                built.push(BuiltMessage::Assistant { text: text.clone(), tool_call: tc });
            }
            TurnItem::Tool { call_id, name, text, image } => {
                let mut t = text.clone();
                if let Some((_, b64)) = image {
                    if let Some(cap) = caption_one(&engine, b64).await {
                        t.push_str(&format!("\n[Image description]\n{cap}"));
                    }
                }
                built.push(BuiltMessage::Tool {
                    call_id: call_id.clone(),
                    name: name.clone(),
                    text: t,
                    image: None,
                });
            }
        }
    }

    let tools_on = should_offer_tools(settings.desktop_control, &settings.agent_name, &items);
    // Pick the loop count from the latest user turn: greetings and thanks
    // finish in one pass, complex requests get the full 4x refinement loop.
    let (last_text, has_image) = items
        .iter()
        .rev()
        .find_map(|it| match it {
            TurnItem::User { text, images } => Some((text.clone(), !images.is_empty())),
            _ => None,
        })
        .unwrap_or((String::new(), false));
    let loops = pick_loops(&last_text, &settings.agent_name, tools_on, has_image);
    let system = chat::system_prompt(&settings.system_prompt, &settings.agent_name, tools_on);
    state.set_status(true, Some("Thinking".into()), Some(assistant_id.into()));
    let st_clone = state.clone();
    let aid = assistant_id.to_string();
    let uid = user_id.to_string();
    let eng = engine.clone();
    let before_len = state
        .messages()
        .iter()
        .find(|m| m.id == assistant_id)
        .map(|m| m.content.len())
        .unwrap_or(0);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut emitted = 0usize;
        let mut pending = String::new();
        // Hold back the first few characters of the answer so a tool call
        // (<tool_call>...) is never streamed into the visible message.
        let mut head: String = String::new();
        let mut decided = false;
        let mut tool_call_round = false;
        let stop_state = st_clone.clone();
        let res = eng.generate_sync(&built, &system, 1536, loops, &mut |delta: &str| {
            if !decided {
                head.push_str(delta);
                let trimmed = head.trim_start();
                if trimmed.len() < 10 && "<tool_call>".starts_with(trimmed) {
                    // Still could be the start of a tool call: wait.
                    return;
                }
                decided = true;
                tool_call_round = trimmed.starts_with("<tool_call>");
                if tool_call_round {
                    head.clear();
                    return;
                }
                pending.push_str(&head);
                head.clear();
            }
            if tool_call_round {
                return;
            }
            pending.push_str(delta);
            emitted += 1;
            if emitted % 4 == 0 || delta.ends_with('\n') {
                if !pending.is_empty() {
                    st_clone.append_delta(&aid, &pending);
                    pending.clear();
                }
            }
            if let Some(m) = st_clone.messages().iter().find(|m| m.id == uid) {
                if m.seen_at.is_none() {
                    let now = now_ms();
                    st_clone.update_message(&uid, |m| {
                        if m.seen_at.is_none() {
                            m.seen_at = Some(now);
                        }
                    });
                }
            }
        }, &|| stop_state.cancel_requested());
        if !decided && !head.trim().is_empty() {
            pending.push_str(&head);
        }
        if !pending.is_empty() {
            st_clone.append_delta(&aid, &pending);
        }
        res
    })
    .await;

    let text = match result {
        Ok(Ok((t, _tps))) => t,
        Ok(Err(e)) => return (Some(e), false),
        Err(e) => return (Some(format!("Generation failed: {e}")), false),
    };
    let calls = chat::extract_tool_calls(&text);
    if calls.is_empty() {
        // Nothing more to do: the round's answer text is the reply. Set it
        // exactly (no streamed duplicates, no tool-call markup).
        let cleaned = chat::strip_tool_calls(&text);
        state.update_message(assistant_id, |m| {
            if m.content.len() > before_len {
                m.content.truncate(before_len);
            }
            m.content.push_str(&cleaned);
        });
        return (None, false);
    }
    let plain = chat::strip_tool_calls(&text);
    // Tool calls and any preamble around them are not part of the user-facing
    // reply. Rewind this round's streamed text; the next round starts clean.
    state.update_message(assistant_id, |m| {
        if m.content.len() > before_len {
            m.content.truncate(before_len);
            m.content = chat::strip_tool_calls(&m.content);
        }
    });
    items.push(TurnItem::Assistant {
        text: plain.clone(),
        tool_calls: calls.clone(),
    });
    for call in &calls {
        if state.cancel_requested() {
            break;
        }
        let args: Value = serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({}));
        let label = match call.name.as_str() {
            "screenshot" => "Looking at the screen",
            "mouse" => "Using the mouse",
            "keyboard" => "Typing",
            "clipboard" => "Using the clipboard",
            "run_command" => "Running a command",
            "open" => "Opening something",
            "list_windows" => "Checking open windows",
            "files" => "Working with files",
            "request_payment" => "Waiting for your confirmation",
            _ => "Using a tool",
        };
        state.set_status(true, Some(label.to_string()), Some(assistant_id.to_string()));
        let outcome: ToolOutcome = if tools::is_known_tool(&call.name) {
            tools::execute(state, &call.name, &args).await
        } else {
            ToolOutcome {
                text: format!("Error: unknown tool '{}'", call.name),
                image_b64: None,
                summary: "Unknown tool".into(),
            }
        };
        state.update_message(assistant_id, |m| {
            m.activity.push(ToolActivity {
                name: call.name.clone(),
                summary: outcome.summary.clone(),
            });
        });
        items.push(TurnItem::Tool {
            call_id: call.id.clone(),
            name: call.name.clone(),
            text: outcome.text.clone(),
            image: outcome.image_b64.clone().map(|b| ("image/png".to_string(), b)),
        });
        state.set_status(true, Some("Thinking".into()), Some(assistant_id.to_string()));
    }
    (None, true)
}

/// Caption a list of (mime, base64) images with SmolVLM on the GPU.
async fn caption_images(engine: &crate::engine::EngineManager, images: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (_, b64) in images {
        if let Some(cap) = caption_one(engine, b64).await {
            out.push(cap);
        }
    }
    out
}

async fn caption_one(engine: &crate::engine::EngineManager, b64: &str) -> Option<String> {
    let loaded = engine.loaded()?;
    if loaded.vision.is_none() {
        return None;
    }
    let bytes = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.trim()))
            .ok()?
    };
    let eng = engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let l = eng.loaded()?;
        let v = l.vision.as_ref()?;
        v.caption(&bytes, "", 160)
    })
    .await
    .ok()
    .flatten()
}

async fn run_generation(state: AppState, user_id: String) {
    let settings = state.settings();
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let assistant_id = crate::state::new_id();
    let assistant = Message {
        id: assistant_id.clone(),
        role: "assistant".into(),
        content: String::new(),
        attachments: vec![],
        created_at: now_ms(),
        sent_at: None,
        seen_at: None,
        error: false,
        streaming: true,
        activity: vec![],
    };
    state.push_message(assistant);
    state.set_status(true, Some("Thinking".into()), Some(assistant_id.clone()));

    let history = state.messages();
    let mut items = build_turn_items(&history, Some(&assistant_id));
    let tools_json = if should_offer_tools(settings.desktop_control, &settings.agent_name, &items) {
        tools::tool_definitions(true)
    } else {
        Vec::new()
    };
    let mut final_error: Option<String> = None;
    let mut saw_any_text = false;

    for _round in 0..12 {
        if state.cancel_requested() {
            break;
        }
        if settings.provider == "default" {
            let before = state
                .messages()
                .iter()
                .find(|m| m.id == assistant_id)
                .map(|m| m.content.len())
                .unwrap_or(0);
            let (err, had_tool) = run_default_round(&state, &settings, &assistant_id, &user_id, &mut items).await;
            let after = state
                .messages()
                .iter()
                .find(|m| m.id == assistant_id)
                .map(|m| m.content.len())
                .unwrap_or(0);
            if after > before {
                saw_any_text = true;
            }
            if let Some(e) = err {
                final_error = Some(e);
                break;
            }
            if state.cancel_requested() || !had_tool {
                break;
            }
            continue;
        }
        let mut sink = DeltaSink {
            state: &state,
            assistant_id: &assistant_id,
            user_id: &user_id,
            first_token_seen: state
                .messages()
                .iter()
                .find(|m| m.id == user_id)
                .and_then(|m| m.seen_at)
                .is_some(),
        };
        let result = if settings.provider == "anthropic" {
            stream_anthropic(&client, &settings, &items, &tools_json, &mut sink).await
        } else {
            stream_openai(&client, &settings, &items, &tools_json, &mut sink).await
        };
        if !result.text.is_empty() {
            saw_any_text = true;
        }
        if let Some(err) = result.error {
            final_error = Some(err);
            break;
        }
        if result.tool_calls.is_empty() {
            break;
        }
        // Preamble text that came with a tool call is not part of the reply.
        {
            let round_len = result.text.len();
            state.update_message(&assistant_id, |m| {
                if m.content.len() >= round_len && round_len > 0 {
                    m.content.truncate(m.content.len() - round_len);
                }
            });
        }
        // Record the assistant's tool-call turn in the provider history.
        items.push(TurnItem::Assistant {
            text: result.text.clone(),
            tool_calls: result.tool_calls.clone(),
        });
        for call in &result.tool_calls {
            if state.cancel_requested() {
                break;
            }
            let args: Value = serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({}));
            let label = match call.name.as_str() {
                "screenshot" => "Looking at the screen",
                "mouse" => "Using the mouse",
                "keyboard" => "Typing",
                "clipboard" => "Using the clipboard",
                "run_command" => "Running a command",
                "open" => "Opening something",
                "list_windows" => "Checking open windows",
                "files" => "Working with files",
                "request_payment" => "Waiting for your confirmation",
                _ => "Using a tool",
            };
            state.set_status(true, Some(label.to_string()), Some(assistant_id.clone()));
            let outcome: ToolOutcome = if tools::is_known_tool(&call.name) {
                tools::execute(&state, &call.name, &args).await
            } else {
                ToolOutcome {
                    text: format!("Error: unknown tool '{}'", call.name),
                    image_b64: None,
                    summary: "Unknown tool".into(),
                }
            };
            state.update_message(&assistant_id, |m| {
                m.activity.push(ToolActivity {
                    name: call.name.clone(),
                    summary: outcome.summary.clone(),
                });
            });
            items.push(TurnItem::Tool {
                call_id: call.id.clone(),
                name: call.name.clone(),
                text: outcome.text.clone(),
                image: outcome.image_b64.clone().map(|b| ("image/png".to_string(), b)),
            });
            state.set_status(true, Some("Thinking".into()), Some(assistant_id.clone()));
        }
    }

    // Finalize the assistant message.
    let cancelled = state.cancel_requested();
    let err_text = final_error.clone();
    state.update_message(&assistant_id, |m| {
        m.streaming = false;
        if let Some(err) = &err_text {
            if m.content.trim().is_empty() {
                m.content = format!("Error: {err}");
                m.error = true;
            } else {
                m.content.push_str(&format!("\n\nError: {err}"));
            }
            // A message that never reached the model isn't "seen".
            m.seen_at = None;
        } else if cancelled && m.content.trim().is_empty() {
            m.content = "(stopped)".into();
        } else if m.content.trim().is_empty() {
            m.content = if saw_any_text { "" } else { "(no response)" }.into();
        }
    });
    // A reply that came back without any streamed token still marks the user message as seen.
    if final_error.is_none() {
        let now = now_ms();
        state.update_message(&user_id, |m| {
            if m.seen_at.is_none() {
                m.seen_at = Some(now);
            }
        });
    }
    state.set_status(false, None, None);
    state.set_cancel(false);
    state.save_messages();
}

/// Start a generation for the newest user message. Fire-and-forget.
pub fn spawn_generation(state: AppState, user_id: String) {
    tokio::spawn(async move {
        run_generation(state, user_id).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_talk_greetings() {
        assert!(is_small_talk("hey", "KitKat"));
        assert!(is_small_talk("Hey!", "KitKat"));
        assert!(is_small_talk("hi kitkat", "KitKat"));
        assert!(is_small_talk("hello, how are you?", "KitKat"));
        assert!(is_small_talk("thanks!", "KitKat"));
        assert!(!is_small_talk("what's on my screen", "KitKat"));
        assert!(!is_small_talk("open notepad", "KitKat"));
        assert!(!is_small_talk("hi, please take a screenshot of my screen for me right now", "KitKat"));
        assert!(!is_small_talk("what is the capital of france?", "KitKat"));
    }

    #[test]
    fn tools_skipped_for_greetings() {
        let hello = vec![TurnItem::User { text: "hey".into(), images: vec![] }];
        assert!(!should_offer_tools(true, "KitKat", &hello));
        let image = vec![TurnItem::User { text: "hey".into(), images: vec![("image/png".into(), "x".into())] }];
        assert!(should_offer_tools(true, "KitKat", &image));
        let screen = vec![TurnItem::User { text: "what's on my screen?".into(), images: vec![] }];
        assert!(should_offer_tools(true, "KitKat", &screen));
        // A tool loop already in progress keeps tools offered.
        let loop_items = vec![
            TurnItem::User { text: "hey".into(), images: vec![] },
            TurnItem::Tool { call_id: "c1".into(), name: "screenshot".into(), text: "ok".into(), image: None },
        ];
        assert!(should_offer_tools(true, "KitKat", &loop_items));
        assert!(!should_offer_tools(false, "KitKat", &screen));
    }

    #[test]
    fn loops_chosen_per_prompt() {
        assert_eq!(pick_loops("hey", "KitKat", false, false), 1);
        assert_eq!(pick_loops("thanks!", "KitKat", false, false), 1);
        assert_eq!(pick_loops("hi, how are you?", "KitKat", false, false), 2);
        assert_eq!(pick_loops("what is 2+2", "KitKat", true, false), 3);
        assert_eq!(
            pick_loops("write a rust function that parses json and explain it", "KitKat", true, false),
            crate::engine::DEFAULT_LOOPS as usize
        );
        assert_eq!(pick_loops("hey", "KitKat", false, true), 3);
    }
}
