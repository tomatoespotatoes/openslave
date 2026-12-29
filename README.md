<p align="center">
  <img src="assets/app-icon.svg" width="112" alt="OpenSlave icon: a black orb with two eyes" />
</p>

<h1 align="center">OpenSlave</h1>

<p align="center">
  <strong>A desktop agent that lives in your system tray and slides out as a side-docked card.</strong><br/>
  One click on the tray icon slides out a white, squircle-cornered panel with a blinking orb named <em>KitKat</em>.
  Chat with any OpenAI- or Anthropic-format model, and let it take over your PC — with payments held until you say <em>yes</em>.
</p>

<p align="center">
  <img src="docs/images/chat-seen.png" width="270" alt="OpenSlave chat card in light mode with the KitKat orb, user messages right-aligned and agent replies in off-black cards" />
  <img src="docs/images/dark-chat.png" width="270" alt="OpenSlave chat card in dark mode" />
  <img src="docs/images/settings.png" width="270" alt="OpenSlave settings panel with QR code, model combobox, theme toggle and autostart switch" />
</p>

---

## What it is

- **Tray-first.** No main window. Click the tray icon to slide the card out from the left edge; click again (or press `Esc`) to tuck it away. It starts with Windows by default (toggle in settings).
- **The KitKat orb.** A black circle with two eyes that blink and look around on their own, and follow your cursor when it is near. Its name is written over the orb with a white shadow. Click the name to rename it — the underline shows on hover and while editing. Default: **KitKat**.
- **A chat that feels like a receipt.** Your messages sit on the right in plain black text. Agent replies live in off-black rounded cards with white text. History fades at the top and bottom so nothing clips. New messages pop in; history slides up as you send.
- **Sent → Seen.** Under the latest message, **Sent ✓** fades out and slides up while **Seen · Just Now ✓** fades in from below the moment the model produces its first token, then counts up: *Just Now → 3 Minutes Ago → 2 Hours Ago → 1 Days Ago*.
- **A pill composer.** `+` expands the pill to show **Camera**, **Photo** and **File**. The round black send button carries a white up-arrow; while the agent is working it becomes a stop button.
- **Settings that grow out of the gear.** One page, searchable, opening from the point you pressed. Theme snaps between light (default) and dark with no fade.
- **Phone access over Tailscale.** The same card is served at `http://<your-tailscale-ip>:7452`. The settings panel shows a QR code for exactly that address — scanning opens the IP, not a web page.
- **PC control, openSkydive-style.** The agent's tools follow [ThinkFlowLab/openSkydive](https://github.com/ThinkFlowLab/openSkydive): screen capture, mouse, keyboard, clipboard, commands, apps, windows and files. **Payments always ask first** with a Yes / No card.

## Gallery

| | |
|---|---|
| ![Empty state with KitKat orb](docs/images/empty.png) | ![Composer expanded with Camera, Photo, File](docs/images/composer.png) |
| *Say something to KitKat* | *`+` expands the pill* |
| ![Settings model combobox](docs/images/model-combobox.png) | ![Payment confirmation card](docs/images/payment-confirm.png) |
| *Model combobox — OpenAI or Anthropic format, or type any id* | *Payments wait for an explicit Yes* |
| ![Tool run in chat](docs/images/tool-run.png) | ![Dark settings](docs/images/settings-dark.png) |
| *A tool call in progress* | *Dark mode — every color flips, instantly* |

### On your phone

<p align="center">
  <img src="docs/images/mobile-chat.png" width="240" alt="OpenSlave on a phone" />
  <img src="docs/images/mobile-composer.png" width="240" alt="OpenSlave composer on a phone" />
  <img src="docs/images/mobile-settings.png" width="240" alt="OpenSlave settings on a phone with the QR code" />
</p>

Scan the QR code in **Settings** with your phone while Tailscale is on. The phone gets the chat, attachments (camera opens the native camera app over plain http), and the payment Yes/No prompt. Settings are read-only from the phone.

## Install

Download the installer from [Releases](https://github.com/tomatoespotatoes/openslave/releases):

| Installer | Notes |
|---|---|
| `OpenSlave_1.0.0_x64-setup.exe` | NSIS installer, per-user. Recommended. |
| `OpenSlave_1.0.0_x64_en-US.msi` | MSI for managed environments. |

The installer is unsigned — SmartScreen may ask for **More info → Run anyway**. After installing, OpenSlave appears in the system tray (and starts with Windows).

## Point it at a model

Open **Settings** (gear, top right):

1. **AI model** — pick from the combobox or type any model id.
2. **Format** — `OpenAI` (chat completions) or `Anthropic` (messages). The default is **OpenAI** at `http://localhost:8080` with model **`default`**, which fits any OpenAI-compatible server on port 8080 (LM Studio, llama.cpp, vLLM, Ollama…).
3. **Base URL / API key** — or tap a preset: OpenAI, Anthropic, Ollama, LM Studio, OpenRouter. API keys are optional for local servers and stay on your computer.

## Agent tools

When **Desktop control** is on (default), the model can call these tools at any time — no confirmation prompt, like openSkydive in its permissive mode:

| Tool | What it does |
|---|---|
| `screenshot` | Captures the screen and returns it to the model (with logical coordinates) |
| `mouse` | Move, click (left/right/middle, single or double), drag, scroll |
| `keyboard` | Type text, press keys and chords (`ctrl+c`, `win+r`, `alt+tab`…) |
| `clipboard` | Read or write the clipboard |
| `run_command` | Run PowerShell (Windows) or sh commands, with a 90 s timeout |
| `open` | Open a URL, file, folder or app |
| `list_windows` | List visible window titles |
| `files` | Read, write, list, delete and mkdir |
| `request_payment` | **Always asks.** Shows a Yes / No card before anything involving money; declining stops the payment |

> ⚠️ Desktop control is powerful. Every non-payment step executes immediately. Toggle it off in Settings, or quit OpenSlave from the tray menu (right-click) when you don't need it.

## Build from source

Prerequisites: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (stable), and on Windows the MSVC build tools + WebView2 (present on Windows 11).

```bash
npm install
npm run tauri:build     # production installers in src-tauri/target/release/bundle/
npm run tauri:dev       # live-reload development
```

Outputs:

- `src-tauri/target/release/bundle/nsis/OpenSlave_1.0.0_x64-setup.exe`
- `src-tauri/target/release/bundle/msi/OpenSlave_1.0.0_x64_en-US.msi`

### Try the UI without a model

A mock OpenAI/Anthropic server is included, so you can watch streaming, tools and the payment gate work on their own:

```bash
node qa/mock-server.mjs 8080         # in one terminal
# run OpenSlave, click the tray icon, and chat
```

Ask “what's on my screen?”, “who are you?” or “please pay the invoice” to trigger a screenshot tool call, a markdown reply, and the payment confirmation.

### QA screenshots

With OpenSlave running and the mock server up:

```bash
node qa/screenshot.mjs qa/shots      # drives the live UI at http://127.0.0.1:7452 with Playwright
```

## Architecture

```
┌──────────────────────── Tauri 2 (Rust) ────────────────────────┐
│  tray icon ──▶ panel window (webview, transparent, frameless)  │
│                    │                                           │
│                    ▼                                           │
│  HTTP + WebSocket server on 0.0.0.0:7452  ◀── phones (Tailscale)│
│    • serves the embedded UI (rust-embed)                       │
│    • /api/state, /api/messages, /api/settings, /api/confirm …  │
│                    │                                           │
│  chat loop (OpenAI / Anthropic streaming) ──▶ tool runner      │
│    screenshot · mouse · keyboard · clipboard · shell · files   │
└────────────────────────────────────────────────────────────────┘
```

- `src/` — React + TypeScript UI (the same bundle runs inside the desktop webview and in phone browsers, talking to the local server).
- `src-tauri/src/lib.rs` — tray, panel window, autostart, commands.
- `src-tauri/src/server.rs` — HTTP/WS server on port 7452, static assets embedded.
- `src-tauri/src/llm.rs` — provider streaming, tool-call loop, message state and receipts.
- `src-tauri/src/tools.rs` — desktop tools and the payment confirmation gate.
- `src-tauri/src/state.rs` / `settings.rs` — shared state persisted to `%APPDATA%\com.openslave.app`.

## Releases

Pushing a tag like `v1.0.0` runs [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds the NSIS and MSI installers on Windows and attaches them to the GitHub release.

## License

[MIT](LICENSE)
