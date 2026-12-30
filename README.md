<p align="center">
  <img src="assets/app-icon.svg" width="112" alt="OpenSlave icon: a black ball with two eyes" />
</p>

<h1 align="center">OpenSlave</h1>

<p align="center">
  <strong>A desktop agent that lives in your system tray and opens as a flat web page.</strong><br/>
  One click on the tray icon opens the card in your browser, a flat white page with a black circle named <em>KitKat</em>.
  Chat with the built-in local <strong>Default engine</strong> or any OpenAI- / Anthropic-format model, and let it take over your PC, with payments held until you say <em>yes</em>.
</p>

<p align="center">
  <img src="docs/images/chat-seen.png" width="270" alt="OpenSlave chat card in light mode: flat black ball with two white eyes, the name KitKat overlapping the ball, user messages as plain text on the right and agent replies split into flat black bubbles" />
  <img src="docs/images/dark-chat.png" width="270" alt="OpenSlave chat card in dark mode with a flat white ball" />
  <img src="docs/images/settings.png" width="270" alt="OpenSlave settings filling the whole card: QR code, model picker, engine status, theme and startup switches" />
</p>

---

## What it is

- **Tray-first.** No app window. Click the tray icon and the page opens in your default browser at `http://<your-tailscale-ip>:7452` (right-click the tray icon for Open / Quit). It starts with Windows by default (toggle in settings).
- **The KitKat ball.** A still flat circle, black on light and white on dark, with two single-color eyes that never blink and never change size. Its name sits in one place, slightly over the ball, on a small white chip with a soft shadow. Click the name to rename it. Default: **KitKat**.
- **A flat chat.** Your messages sit on the right as plain text with no bubble; agent replies are flat black bubbles, one per paragraph or thought, and a reply never streams inside a bubble. It appears complete, split into several bubbles. Messages scroll up behind the ball and name. New messages slide in.
- **Only the answer.** Replies show the agent's final answer text. Reasoning and tool calls stay hidden, and nothing is shown while it is still thinking.
- **Sent to Seen.** Under the latest message, **Sent** slides out and **Seen Just Now** slides in the moment the model produces its first token, then counts up.
- **Just talk when you just talk.** Greetings and small talk get a text reply only. Tools are not even offered to the model for messages like "hey" or "thanks", so it will not take over your computer for no reason. Tools are used when you actually ask it to do something on your PC.
- **A flat composer.** `+` expands the pill to show **Camera**, **Photo** and **File**. The round send button carries an up-arrow; while the agent is working it becomes a stop button.
- **Settings fill the whole card.** One searchable page with no shadows, no glows and no uppercase labels. Theme snaps between light (default) and dark.
- **Phone access over Tailscale.** The same card is served at `http://<your-tailscale-ip>:7452`. The settings page shows a QR code for exactly that address.
- **PC control, openSkydive-style.** Screen capture, mouse, keyboard, clipboard, commands, apps, windows and files. **Payments always ask first** with a Yes / No card.

## The Default engine

OpenSlave ships its own inference engine, bundled in the installer. Pick **Default, built-in** in Settings and it downloads the models once, then loads **both fully into VRAM**: nothing but the app stays in normal RAM.

| | |
|---|---|
| **Text** | [Dory2.0-4B](https://huggingface.co/nvidia/NVIDIA-Nemotron-Labs-Dory2.0-4B-BF16), Q8_0 weights with an **FP8 E4M3 KV cache**, **adaptive loops** (1 to 4 passes per reply), **256k context**, 52 layers, 3072 hidden |
| **Vision** | [SmolVLM-500M-Instruct](https://huggingface.co/runanywhere/SmolVLM-500M-Instruct-GGUF/tree/main), Q8_0 + f16 mmproj; captions photos and screenshots for Dory2 |
| **Memory** | needs a **16 GB VRAM** GPU (15.4 GB used). Both models live in VRAM; only the app stays in RAM |
| **KV cache** | **FP8 (E4M3)** at 256k on the tuned path (3.2 GB, native FP8 flash attention), f16 at 256k on the normal path (6.1 GB) |
| **RX 9070 XT** | tuned path: custom Vulkan kernels, rectangular GDN state scan (S_k=64, S_v=32) with `KHR_coopmat`, subgroup-clustered reduce, adaptive loop `last_loop` cache, FP8 KV, flash attention |
| **Other GPUs** | normal path: same engine, f16 KV, standard batch sizes, any Vulkan GPU with 16 GB VRAM |

<p align="center">
  <img src="docs/images/engine-default.png" width="250" alt="Settings: Default engine card with RX 9070 XT, 1-4 loops, 256k context, fp8 KV, tuned kernels" />
  <img src="docs/images/engine-loaded.png" width="250" alt="Settings: Default engine loaded in VRAM" />
  <img src="docs/images/engine-models.png" width="250" alt="Model combobox with the Default group" />
</p>

How the adaptive loop works: the model picks the loop count for each request. Greetings and thanks run one pass, ordinary questions run three, and coding, multi-step or long requests run the full four. Extra passes are silent refinements (the draft is fed back and the model is asked to rewrite it cleanly); the last pass becomes the answer, buffered until complete and then split into bubbles. Reasoning is kept out of the chat: only the user-facing answer is shown, and `<think>`, `</think>` or `<reasoning>` blocks are stripped. Images are captioned by SmolVLM first and the description is handed to Dory2 as text.

<p align="center">
  <img src="docs/images/engine-chat.png" width="270" alt="Answers from the built-in Dory2.0-4B engine in the flat chat card" />
</p>

The engine DLLs in `src-tauri/engine/` are built from a llama.cpp fork that adds Dory2 support plus the Vulkan rectangular GDN patch ([`qa/engine-vulkan-rectangular-gdn.patch`](qa/engine-vulkan-rectangular-gdn.patch)): the gated-delta-net Vulkan shader handles `S_k != S_v`, takes the value size as a push constant and selects pipelines by key size, so Dory2 runs natively on Vulkan instead of falling back to CPU.

## Gallery

| | |
|---|---|
| ![Empty state with KitKat ball](docs/images/empty.png) | ![Composer expanded with Camera, Photo, File](docs/images/composer.png) |
| *Say something to KitKat* | *`+` expands the pill* |
| ![Model combobox](docs/images/model-combobox.png) | ![Payment confirmation card](docs/images/payment-confirm.png) |
| *Model picker: Default engine, OpenAI / Anthropic formats, or type any id* | *Payments wait for an explicit Yes* |
| ![Dark settings](docs/images/settings-dark.png) | ![Tool run in chat](docs/images/tool-run.png) |
| *Dark mode, every color flips instantly* | *Tool run: only the answer text is shown* |
| ![Multi-bubble answer from the built-in engine](docs/images/multi-bubble.png) | ![Chat with multiple bubbles in a row](docs/images/chat-seen.png) |
| *One bubble per paragraph, nothing streams inside a bubble* | *User messages are plain text, agent replies are bubbles* |

### On your phone

<p align="center">
  <img src="docs/images/mobile-chat.png" width="240" alt="OpenSlave on a phone" />
  <img src="docs/images/mobile-composer.png" width="240" alt="OpenSlave composer on a phone" />
  <img src="docs/images/mobile-settings.png" width="240" alt="OpenSlave settings on a phone with the QR code" />
</p>

Scan the QR code in **Settings** with your phone while Tailscale is on. The phone gets the chat, attachments (camera opens the native camera app over plain http), the payment Yes/No prompt, and full **Settings**: every switch, field, engine button and rename works from the phone too and applies on the desktop right away.

## Install

Download the installer from [Releases](https://github.com/tomatoespotatoes/openslave/releases):

| Installer | Notes |
|---|---|
| `OpenSlave_1.2.4_x64-setup.exe` | NSIS installer, per-user. One file. |

The installer is unsigned, so SmartScreen may ask for **More info** then **Run anyway**. After installing, OpenSlave appears in the system tray (and starts with Windows). Clicking the tray icon opens the page in your browser; there is no dev URL involved.

## Pick a model

Open **Settings** (gear, top right):

1. **Default, built-in**: the bundled engine (Dory2.0-4B + SmolVLM-500M). The card shows your GPU, VRAM and whether the models are found. **Download models** fetches them (~4.3 GB, into `%APPDATA%\com.openslave.app\models`), **Load into VRAM** puts both on the GPU, **Unload** frees the VRAM. They also load automatically on the first message.
2. **Custom**: any OpenAI-format (chat completions) or Anthropic-format (messages) endpoint. Pick from the combobox (Local, OpenAI, Anthropic, OpenRouter, Ollama, LM Studio) or type any model id.
3. **Base URL / API key**: API keys are optional for local servers and stay on your computer.

## Agent tools

When **Desktop control** is on (default), the model can call these tools with no confirmation prompt, like openSkydive in its permissive mode. Tools are only offered for real computer requests, not for greetings or small talk:

| Tool | What it does |
|---|---|
| `screenshot` | Captures the screen and returns it to the model (with logical coordinates) |
| `mouse` | Move, click (left/right/middle, single or double), drag, scroll |
| `keyboard` | Type text, press keys and chords (`ctrl+c`, `win+r`, `alt+tab` ...) |
| `clipboard` | Read or write the clipboard |
| `run_command` | Run PowerShell (Windows) or sh commands, with a 90 s timeout |
| `open` | Open a URL, file, folder or app |
| `list_windows` | List visible window titles |
| `files` | Read, write, list, delete and mkdir |
| `request_payment` | **Always asks.** Shows a Yes / No card before anything involving money; declining stops the payment |

> **Careful:** desktop control is powerful. Every non-payment step executes immediately. Toggle it off in Settings, or quit OpenSlave from the tray menu (right-click) when you don't need it.

## Prompt rules

The agent's system prompt asks it to answer in plain text, keep reasoning inside `<think>...</think>`, only call a tool when the user clearly asks for something on their computer, never use em dashes, and not use emojis unless the user asks for them. The chat only displays the user-facing answer text; reasoning and tool calls are never part of the reply.

## Build from source

Prerequisites: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (stable), and on Windows the MSVC build tools + WebView2 (present on Windows 11). The prebuilt engine DLLs are committed in `src-tauri/engine/` and get bundled automatically.

```bash
npm install
npm run tauri:build     # production installer in src-tauri/target/release/bundle/nsis/
npm run tauri:dev       # live-reload development (dev URL only in dev config)
```

Output:

- `src-tauri/target/release/bundle/nsis/OpenSlave_1.2.4_x64-setup.exe`

Release builds never embed the dev server URL (`tauri.dev.conf.json` is only used by `tauri:dev`), so the installed app always opens its bundled UI.

### Try the UI without a model

A mock OpenAI/Anthropic server is included, so you can watch streaming, tools and the payment gate work on their own:

```bash
node qa/mock-server.mjs 8080         # in one terminal
# run OpenSlave, click the tray icon, and chat
```

Ask "what's on my screen?", "who are you?" or "please pay the invoice" to trigger a screenshot tool call, a markdown reply, and the payment confirmation.

### QA screenshots

With OpenSlave running and the mock server up:

```bash
node qa/screenshot.mjs qa/shots      # drives the live UI at http://127.0.0.1:7452 with Playwright
```

## Architecture

```
+----------------------- Tauri 2 (Rust) -------------------------+
|  tray icon --> opens the page in your browser (localhost/Tailscale) |
|                    |                                            |
|                    v                                            |
|  HTTP + WebSocket server on 0.0.0.0:7452  <-- phones (Tailscale)|
|    - serves the embedded UI (rust-embed)                        |
|    - /api/state, /api/messages, /api/settings, /api/engine ...  |
|                    |                                            |
|  chat loop ---+--> Default engine (in-process, Vulkan)          |
|               |      Dory2.0-4B adaptive loops 256k fp8 + SmolVLM-500M|
|               |      both fully in VRAM, RX 9070 XT tuned path |
|               +--> Custom: OpenAI / Anthropic streaming         |
|                    |                                            |
|                    v                                            |
|  tool runner: screenshot, mouse, keyboard, clipboard, shell     |
+-----------------------------------------------------------------+
```

- `src/`: React + TypeScript UI (the same bundle runs inside the desktop webview and in phone browsers, talking to the local server).
- `src-tauri/src/lib.rs`: tray, browser launch, autostart, commands.
- `src-tauri/src/server.rs`: HTTP/WS server on port 7452, static assets embedded.
- `src-tauri/src/llm.rs`: provider streaming, Default engine round (captions, adaptive loop, tools), message state and receipts.
- `src-tauri/src/engine/`: built-in engine. `gpu.rs` (Vulkan adapter + VRAM detect, RX 9070 XT detection), `llama.rs` (dlopen of the bundled DLLs, context, sampling), `vision.rs` (SmolVLM via `mtmd`), `manager.rs` (download, VRAM budget, model lifetimes), `chat.rs` (prompt template, thinking split and streaming answer filter, tool-call parsing).
- `src-tauri/src/tools.rs`: desktop tools and the payment confirmation gate.
- `src-tauri/src/state.rs` / `settings.rs`: shared state persisted to `%APPDATA%\com.openslave.app`.

## Releases

Pushing a tag like `v1.2.4` runs [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds the single NSIS installer on Windows and attaches it to the GitHub release.

## License

[MIT](LICENSE)
