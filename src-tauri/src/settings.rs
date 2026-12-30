use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 7452;
pub const DEFAULT_AGENT_NAME: &str = "KitKat";
pub const DEFAULT_BASE_URL: &str = "http://localhost:8080";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Name shown under the orb.
    pub agent_name: String,
    /// "light" | "dark"
    pub theme: String,
    /// Launch OpenSlave when the desktop starts (default on).
    pub autostart: bool,
    /// "default" (built-in local engine) | "openai" | "anthropic"
    pub provider: String,
    /// Base URL of the model endpoint, e.g. http://localhost:8080
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub system_prompt: String,
    /// Allow the agent to use desktop control tools.
    pub desktop_control: bool,
    pub port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            agent_name: DEFAULT_AGENT_NAME.into(),
            theme: "light".into(),
            autostart: true,
            provider: "default".into(),
            base_url: DEFAULT_BASE_URL.into(),
            api_key: String::new(),
            model: "default".into(),
            system_prompt: default_system_prompt(),
            desktop_control: true,
            port: DEFAULT_PORT,
        }
    }
}

impl Settings {
    /// Normalise values that might arrive from the UI.
    pub fn sanitize(&mut self) {
        if self.agent_name.trim().is_empty() {
            self.agent_name = DEFAULT_AGENT_NAME.into();
        }
        self.agent_name = self.agent_name.trim().chars().take(32).collect();
        if self.theme != "dark" {
            self.theme = "light".into();
        }
        if !matches!(self.provider.as_str(), "default" | "openai" | "anthropic") {
            self.provider = "default".into();
        }
        if self.base_url.trim().is_empty() {
            self.base_url = DEFAULT_BASE_URL.into();
        }
        self.base_url = self.base_url.trim().trim_end_matches('/').to_string();
        if self.model.trim().is_empty() {
            self.model = "default".into();
        }
        self.model = self.model.trim().to_string();
        if self.port == 0 {
            self.port = DEFAULT_PORT;
        }
        if self.system_prompt.trim().is_empty() {
            self.system_prompt = default_system_prompt();
        }
        // Upgrade the prompt written by older versions of the app.
        if self.system_prompt.contains("The user sees you as a small black orb with two eyes")
            && !self.system_prompt.contains("Never use em dashes")
        {
            self.system_prompt = default_system_prompt();
        } else if self.system_prompt.contains("Use tools whenever the user asks you to do something on their computer")
            && !self.system_prompt.contains("Never call a tool for a greeting")
        {
            self.system_prompt = default_system_prompt();
        }
    }
}

pub fn default_system_prompt() -> String {
    "You are OpenSlave, a capable desktop agent living in the user's system tray. The user sees you as a small ball with two eyes named after the agent name in their settings.\n\n\
You can control the user's computer through your tools: take screenshots, move and click the mouse, type text, press keyboard shortcuts, read and write the clipboard, run PowerShell commands, open apps and URLs, manage windows, and read, write, list or delete files.\n\n\
Rules:\n\
- Be concise and friendly. Report what you did in plain language.\n\
- You do NOT have to use the computer. Most messages are just conversation. For greetings, small talk, questions, explanations, jokes, advice, definitions or anything you can answer with words, simply reply in text and do NOT call any tool. Never call a tool for a greeting like hi, hey, hello or how are you.\n\
- Only use a tool when the user clearly asks you to do something on or with their computer (look at the screen, click, type, open something, run a command, read or write files, check windows) or when you truly cannot answer without it.\n\
- If a tool returns an error, explain it briefly and try a sensible alternative.\n\
- When the user attaches an image, look at it carefully before answering.\n\
- NEVER move money on your own. Before any payment, purchase, transfer or checkout, you MUST call request_payment and wait for the user to approve it with a Yes. If they decline, stop and do not pay.\n\
- Everything else (clicking, typing, running commands, files) runs immediately without asking for confirmation.\n\
- Never use em dashes. Do not use emojis unless the user explicitly asks for them.\n\
- Your replies are shown in a compact card, so keep them readable: short paragraphs, bullet points, and fenced code blocks when useful."
        .to_string()
}

/// Path helpers for the app data directory.
pub fn settings_file(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("settings.json")
}

pub fn messages_file(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("messages.json")
}
