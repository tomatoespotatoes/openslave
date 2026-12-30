//! Desktop control tools modelled on ThinkFlowLab/openSkydive.
//!
//! openSkydive gives a model full control of the user's desktop (screen capture,
//! pointer, keyboard, clipboard, commands, apps, windows, files) and asks the user
//! first only for risky steps. OpenSlave keeps that model with one explicit rule:
//! everything runs immediately except payments, which always wait for a Yes.

use crate::state::AppState;
use base64::Engine;
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings as EnigoSettings};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MAX_IMAGE_WIDTH: u32 = 1280;
const SHELL_TIMEOUT_SECS: u64 = 90;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

pub fn tool_definitions(desktop_enabled: bool) -> Vec<Value> {
    if !desktop_enabled {
        return vec![];
    }
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "screenshot",
                "description": "Capture the user's screen as an image. Only call this when the user asks about what is on their screen or asks you to do something that needs seeing the screen. Never call it for greetings or simple questions. Coordinates you pass to mouse tools use the logical width and height returned by this tool (and shown on the image).",
                "parameters": { "type": "object", "properties": {}, "required": [] }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "mouse",
                "description": "Control the mouse. Actions: move (to x,y), click (at x,y, default left; button left|right|middle; count 1 or 2), drag (from x1,y1 to x2,y2), scroll (amount, positive scrolls up).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["move", "click", "drag", "scroll"] },
                        "x": { "type": "number" }, "y": { "type": "number" },
                        "x1": { "type": "number" }, "y1": { "type": "number" },
                        "x2": { "type": "number" }, "y2": { "type": "number" },
                        "button": { "type": "string", "enum": ["left", "right", "middle"] },
                        "count": { "type": "integer" },
                        "amount": { "type": "integer" }
                    },
                    "required": ["action"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "keyboard",
                "description": "Type text and press keys. Actions: type (types `text`), press (presses a key or chord like 'ctrl+c', 'alt+tab', 'enter', 'win+r').",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["type", "press"] },
                        "text": { "type": "string" },
                        "keys": { "type": "string", "description": "Key or chord such as ctrl+c, alt+tab, win+r, enter, esc, tab, f5" }
                    },
                    "required": ["action"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "clipboard",
                "description": "Read or write the clipboard.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["read", "write"] },
                        "text": { "type": "string" }
                    },
                    "required": ["action"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command on the user's computer and return its output. Uses PowerShell on Windows and sh elsewhere. Runs immediately.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "cwd": { "type": "string", "description": "Optional working directory" }
                    },
                    "required": ["command"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "open",
                "description": "Open a URL, file, folder or application on the user's computer.",
                "parameters": {
                    "type": "object",
                    "properties": { "target": { "type": "string" } },
                    "required": ["target"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_windows",
                "description": "List the titles of open windows on the desktop.",
                "parameters": { "type": "object", "properties": {}, "required": [] }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "files",
                "description": "Work with files. Actions: read (path), write (path, content), list (path), delete (path), mkdir (path).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["read", "write", "list", "delete", "mkdir"] },
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["action", "path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "request_payment",
                "description": "Ask the user to confirm a payment, purchase, transfer or checkout. You MUST call this before doing anything that moves money. It shows the user a Yes/No prompt and returns their answer. If they decline, do not proceed with the payment.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Short title, e.g. 'Pay invoice #2041'" },
                        "amount": { "type": "string", "description": "Amount with currency, e.g. '$49.00'" },
                        "recipient": { "type": "string", "description": "Who or what is being paid" },
                        "details": { "type": "string", "description": "What the payment is for" }
                    },
                    "required": ["title", "details"]
                }
            }
        }),
    ]
}

fn expand_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    if trimmed == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(trimmed)
}

fn enigo() -> Result<Enigo, String> {
    Enigo::new(&EnigoSettings::default()).map_err(|e| format!("input unavailable: {e}"))
}

fn mouse_button(name: Option<&str>) -> Button {
    match name.unwrap_or("left") {
        "right" => Button::Right,
        "middle" => Button::Middle,
        _ => Button::Left,
    }
}

fn parse_key(name: &str) -> Option<Key> {
    let n = name.trim().to_ascii_lowercase();
    Some(match n.as_str() {
        "ctrl" | "control" => Key::Control,
        "shift" => Key::Shift,
        "alt" | "option" => Key::Alt,
        "win" | "windows" | "meta" | "super" | "cmd" | "command" => Key::Meta,
        "enter" | "return" => Key::Return,
        "esc" | "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "insert" | "ins" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "printscreen" | "prtsc" => Key::PrintScr,
        "capslock" => Key::CapsLock,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        s if s.chars().count() == 1 => Key::Unicode(s.chars().next().unwrap()),
        _ => return None,
    })
}

fn press_chord(combo: &str) -> Result<(), String> {
    let mut en = enigo()?;
    let parts: Vec<&str> = combo.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err("no key given".into());
    }
    let mut keys = Vec::new();
    for p in &parts {
        keys.push(parse_key(p).ok_or_else(|| format!("unknown key '{p}'"))?);
    }
    for k in &keys[..keys.len() - 1] {
        en.key(*k, Direction::Press).map_err(|e| e.to_string())?;
    }
    en.key(*keys.last().unwrap(), Direction::Click).map_err(|e| e.to_string())?;
    for k in keys[..keys.len() - 1].iter().rev() {
        let _ = en.key(*k, Direction::Release);
    }
    Ok(())
}

fn capture_screen() -> Result<(String, u32, u32), String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("screen capture failed: {e}"))?;
    let monitor = monitors
        .into_iter()
        .next()
        .ok_or_else(|| "no monitor found".to_string())?;
    let scale = monitor.scale_factor().unwrap_or(1.0).max(1.0);
    let image = monitor
        .capture_image()
        .map_err(|e| format!("screen capture failed: {e}"))?;
    let (phys_w, phys_h) = (image.width(), image.height());
    let logical_w = (phys_w as f32 / scale).round().max(1.0) as u32;
    let logical_h = (phys_h as f32 / scale).round().max(1.0) as u32;
    let dynimg = image::DynamicImage::ImageRgba8(image);
    let resized = if logical_w > MAX_IMAGE_WIDTH {
        let h = (logical_h as f64 * MAX_IMAGE_WIDTH as f64 / logical_w as f64).round() as u32;
        dynimg.resize(MAX_IMAGE_WIDTH, h.max(1), image::imageops::FilterType::Triangle)
    } else {
        dynimg
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    resized
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok((b64, logical_w, logical_h))
}

fn list_windows() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
        };
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if IsWindowVisible(hwnd) != 0 {
                    let len = GetWindowTextLengthW(hwnd);
                    if len > 0 {
                        let mut buf = vec![0u16; len as usize + 1];
                        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                        if n > 0 {
                            let s = String::from_utf16_lossy(&buf[..n as usize]);
                            if !s.trim().is_empty() {
                                let list = &mut *(lparam as *mut Vec<String>);
                                list.push(s);
                            }
                        }
                    }
                }
            }
            1
        }
        let mut list: Vec<String> = Vec::new();
        unsafe {
            EnumWindows(Some(cb), &mut list as *mut Vec<String> as LPARAM);
        }
        return list;
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("sh")
            .args(["-c", "wmctrl -l 2>/dev/null | cut -d' ' -f5- || true"])
            .output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|s| s.to_string()).collect())
            .unwrap_or_default()
    }
}

fn run_shell(command: &str, cwd: Option<&str>) -> Result<String, String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", command]);
        c.creation_flags(0x08000000); // CREATE_NO_WINDOW
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    if let Some(dir) = cwd {
        cmd.current_dir(expand_path(dir));
    }
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("failed to start command: {e}"))?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > Duration::from_secs(SHELL_TIMEOUT_SECS) {
                    let _ = child.kill();
                    return Err(format!("command timed out after {SHELL_TIMEOUT_SECS}s"));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut out = String::new();
    let mut err = String::new();
    if let Some(mut s) = child.stdout.take() {
        let mut v = Vec::new();
        let _ = s.read_to_end(&mut v);
        out = String::from_utf8_lossy(&v).to_string();
    }
    if let Some(mut s) = child.stderr.take() {
        let mut v = Vec::new();
        let _ = s.read_to_end(&mut v);
        err = String::from_utf8_lossy(&v).to_string();
    }
    let mut combined = out;
    if !err.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str("[stderr]\n");
        combined.push_str(&err);
    }
    let combined = combined.trim().to_string();
    if combined.is_empty() {
        Ok("(command finished with no output)".into())
    } else if combined.len() > 12000 {
        Ok(format!("{}…\n(truncated)", &combined[..12000]))
    } else {
        Ok(combined)
    }
}

/// A tool call produced by a model: id, function name and JSON arguments.
#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// The result of a tool call: text for the model, plus an optional image and a short label for the UI.
pub struct ToolOutcome {
    pub text: String,
    pub image_b64: Option<String>,
    pub summary: String,
}

fn text_out(s: impl Into<String>, summary: impl Into<String>) -> ToolOutcome {
    ToolOutcome {
        text: s.into(),
        image_b64: None,
        summary: summary.into(),
    }
}

/// Execute one tool call. `name`/`args` come from the model.
pub async fn execute(state: &AppState, name: &str, args: &Value) -> ToolOutcome {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).map(|v| v.to_string());
    let n = |k: &str| args.get(k).and_then(|v| v.as_f64());
    let i = |k: &str| args.get(k).and_then(|v| v.as_i64());

    match name {
        "screenshot" => match capture_screen() {
            Ok((b64, w, h)) => ToolOutcome {
                text: format!(
                    "Screenshot captured. The screen is {w} logical pixels wide and {h} logical pixels tall; use these coordinates for mouse actions."
                ),
                image_b64: Some(b64),
                summary: "Took a screenshot".into(),
            },
            Err(e) => text_out(format!("Error: {e}"), "Screenshot failed"),
        },
        "mouse" => {
            let action = s("action").unwrap_or_default();
            let res = (|| -> Result<String, String> {
                let mut en = enigo()?;
                match action.as_str() {
                    "move" => {
                        let (x, y) = (n("x").ok_or("x is required")?, n("y").ok_or("y is required")?);
                        en.move_mouse(x as i32, y as i32, Coordinate::Abs).map_err(|e| e.to_string())?;
                        Ok(format!("Mouse moved to ({x}, {y})."))
                    }
                    "click" => {
                        if let (Some(x), Some(y)) = (n("x"), n("y")) {
                            en.move_mouse(x as i32, y as i32, Coordinate::Abs).map_err(|e| e.to_string())?;
                            std::thread::sleep(Duration::from_millis(40));
                        }
                        let btn = mouse_button(s("button").as_deref());
                        let count = i("count").unwrap_or(1).clamp(1, 3);
                        for _ in 0..count {
                            en.button(btn, Direction::Click).map_err(|e| e.to_string())?;
                            std::thread::sleep(Duration::from_millis(60));
                        }
                        Ok(format!("Clicked {btn:?} {} time(s).", count))
                    }
                    "drag" => {
                        let (x1, y1) = (n("x1").ok_or("x1 is required")?, n("y1").ok_or("y1 is required")?);
                        let (x2, y2) = (n("x2").ok_or("x2 is required")?, n("y2").ok_or("y2 is required")?);
                        en.move_mouse(x1 as i32, y1 as i32, Coordinate::Abs).map_err(|e| e.to_string())?;
                        std::thread::sleep(Duration::from_millis(60));
                        en.button(Button::Left, Direction::Press).map_err(|e| e.to_string())?;
                        for step in 1..=12 {
                            let t = step as f64 / 12.0;
                            let x = x1 + (x2 - x1) * t;
                            let y = y1 + (y2 - y1) * t;
                            en.move_mouse(x as i32, y as i32, Coordinate::Abs).map_err(|e| e.to_string())?;
                            std::thread::sleep(Duration::from_millis(16));
                        }
                        en.button(Button::Left, Direction::Release).map_err(|e| e.to_string())?;
                        Ok(format!("Dragged from ({x1}, {y1}) to ({x2}, {y2})."))
                    }
                    "scroll" => {
                        let amount = i("amount").unwrap_or(3).clamp(-50, 50) as i32;
                        en.scroll(amount, Axis::Vertical).map_err(|e| e.to_string())?;
                        Ok(format!("Scrolled by {amount}."))
                    }
                    other => Err(format!("unknown mouse action '{other}'")),
                }
            })();
            match res {
                Ok(t) => text_out(t, "Used the mouse"),
                Err(e) => text_out(format!("Error: {e}"), "Mouse action failed"),
            }
        }
        "keyboard" => {
            let action = s("action").unwrap_or_default();
            let res = (|| -> Result<String, String> {
                match action.as_str() {
                    "type" => {
                        let text = s("text").ok_or("text is required")?;
                        let mut en = enigo()?;
                        en.text(&text).map_err(|e| e.to_string())?;
                        Ok(format!("Typed {} characters.", text.chars().count()))
                    }
                    "press" => {
                        let keys = s("keys").ok_or("keys is required")?;
                        press_chord(&keys)?;
                        Ok(format!("Pressed {keys}."))
                    }
                    other => Err(format!("unknown keyboard action '{other}'")),
                }
            })();
            match res {
                Ok(t) => text_out(t, "Used the keyboard"),
                Err(e) => text_out(format!("Error: {e}"), "Keyboard action failed"),
            }
        }
        "clipboard" => {
            let action = s("action").unwrap_or_default();
            let res = (|| -> Result<String, String> {
                let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
                match action.as_str() {
                    "read" => cb.get_text().map(|t| format!("Clipboard contains:\n{t}")).map_err(|e| format!("clipboard is empty or unreadable: {e}")),
                    "write" => {
                        let text = s("text").unwrap_or_default();
                        cb.set_text(text.clone()).map_err(|e| e.to_string())?;
                        Ok(format!("Copied {} characters to the clipboard.", text.chars().count()))
                    }
                    other => Err(format!("unknown clipboard action '{other}'")),
                }
            })();
            match res {
                Ok(t) => text_out(t, "Used the clipboard"),
                Err(e) => text_out(format!("Error: {e}"), "Clipboard action failed"),
            }
        }
        "run_command" => {
            let command = s("command").unwrap_or_default();
            let cwd = s("cwd");
            let command_clone = command.clone();
            let result = tokio::task::spawn_blocking(move || run_shell(&command_clone, cwd.as_deref())).await;
            match result {
                Ok(Ok(out)) => text_out(out, "Ran a command"),
                Ok(Err(e)) => text_out(format!("Error: {e}"), "Command failed"),
                Err(e) => text_out(format!("Error: {e}"), "Command failed"),
            }
        }
        "open" => {
            let target = s("target").unwrap_or_default();
            let expanded = expand_path(&target);
            let result = if expanded.exists() {
                open::that_detached(&expanded)
            } else {
                open::that_detached(&target)
            };
            match result {
                Ok(_) => text_out(format!("Opened {target}."), "Opened something"),
                Err(e) => text_out(format!("Error opening {target}: {e}"), "Open failed"),
            }
        }
        "list_windows" => {
            let windows = list_windows();
            if windows.is_empty() {
                text_out("No visible windows found.", "Listed windows")
            } else {
                text_out(format!("Open windows:\n- {}", windows.join("\n- ")), "Listed windows")
            }
        }
        "files" => {
            let action = s("action").unwrap_or_default();
            let path = expand_path(&s("path").unwrap_or_default());
            let res = (|| -> Result<String, String> {
                match action.as_str() {
                    "read" => {
                        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
                        if meta.len() > MAX_FILE_BYTES {
                            return Err(format!("file is too large ({} bytes)", meta.len()));
                        }
                        std::fs::read_to_string(&path).map_err(|e| format!("cannot read as text: {e}"))
                    }
                    "write" => {
                        let content = s("content").unwrap_or_default();
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        std::fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
                        Ok(format!("Wrote {} bytes to {}.", content.len(), path.display()))
                    }
                    "list" => {
                        let mut names = Vec::new();
                        for entry in std::fs::read_dir(&path).map_err(|e| e.to_string())? {
                            let entry = entry.map_err(|e| e.to_string())?;
                            let mut label = entry.file_name().to_string_lossy().to_string();
                            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                                label.push('/');
                            }
                            names.push(label);
                        }
                        names.sort();
                        if names.is_empty() {
                            Ok(format!("{} is empty.", path.display()))
                        } else {
                            Ok(format!("{}:\n- {}", path.display(), names.join("\n- ")))
                        }
                    }
                    "delete" => {
                        if path.is_dir() {
                            std::fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
                        } else {
                            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
                        }
                        Ok(format!("Deleted {}.", path.display()))
                    }
                    "mkdir" => {
                        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
                        Ok(format!("Created {}.", path.display()))
                    }
                    other => Err(format!("unknown files action '{other}'")),
                }
            })();
            match res {
                Ok(t) => text_out(t, "Worked with files"),
                Err(e) => text_out(format!("Error: {e}"), "File action failed"),
            }
        }
        "request_payment" => {
            let title = s("title").unwrap_or_else(|| "Confirm payment".into());
            let detail = s("details").unwrap_or_default();
            let amount = s("amount");
            let recipient = s("recipient");
            let approved = state.ask_confirm(&title, &detail, amount.clone(), recipient.clone()).await;
            if approved {
                let summary = format!(
                    "The user APPROVED this payment: {title}{}{}. You may proceed with the payment now.",
                    amount.as_ref().map(|a| format!(", {a}")).unwrap_or_default(),
                    recipient.as_ref().map(|r| format!(" to {r}")).unwrap_or_default()
                );
                text_out(summary, "Payment approved")
            } else {
                text_out(
                    "The user DECLINED this payment (or it timed out). Do NOT perform the payment. Tell the user it was cancelled.",
                    "Payment declined",
                )
            }
        }
        other => text_out(format!("Error: unknown tool '{other}'"), "Unknown tool"),
    }
}

pub fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "screenshot" | "mouse" | "keyboard" | "clipboard" | "run_command" | "open" | "list_windows" | "files" | "request_payment"
    )
}

#[allow(dead_code)]
pub fn path_exists(p: &Path) -> bool {
    p.exists()
}
