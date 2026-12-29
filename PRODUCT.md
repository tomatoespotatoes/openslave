# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Stack

Tauri 2 (Rust core) + React 18 + TypeScript + Vite. The same UI is embedded in the desktop binary and served over HTTP on port 7452 for mobile use on the user's Tailscale network.

## Users

People who want a fast, always-one-click-away desktop agent. They click the tray icon, type or attach something, and the agent answers and can operate their Windows PC on their behalf. They also pick the conversation up from their phone over Tailscale.

## Product Purpose

OpenSlave is a tray-resident AI companion and desktop operator. It hides in the system tray (starts with the desktop by default), slides a rounded card out from the left edge of the screen when its tray icon is clicked, and lets the user chat with any OpenAI- or Anthropic-format model. The agent's toolset is modeled on openSkydive (ThinkFlowLab/openSkydive) so it can take control of the user's PC, with a mandatory yes/no confirmation before any payment.

## Positioning

A desktop agent that looks like a calm little creature living in the edge of your screen — a blinking black orb named KitKat — rather than a chat window. One click, one pill, full PC control. The same interface is reachable from a phone via the QR code (Tailscale IP :7452).

## Operating Context

- Windows desktop (primary build), tray icon with left-click toggle.
- Local model endpoint default `http://localhost:8080` in OpenAI format; Anthropic format accepted too.
- Mobile browser access at `http://<tailscale-ip>:7452`.
- No traditional main window: the app is tray-first.

## Capabilities and Constraints

- Tray icon toggles the side card; autostart toggle defaults on.
- Chat history with user messages right-aligned, black text, no bubble; agent responses in off-black rounded cards with white text; top/bottom fade masks.
- Animated black orb with two blinking, randomly looking eyes; editable agent name (default "KitKat"); white text shadow over the orb.
- Pill composer with `+` expanding to Camera / Photo / Attach; circular black send button with white up-arrow.
- Message pop-in animation, slide-up history, "Sent ✓" receipt that fades/slides into "Seen · time" on first token; relative time (Just Now, N Minutes Ago, N Hours Ago, N Days Ago).
- Settings gear opens a rounded panel from the press point, fades content in; single page with search; custom model combobox (OpenAI / Anthropic formats); dark/light theme toggle that snaps (default light); QR code for the Tailscale URL at top.
- Desktop tools: screenshot, mouse, keyboard, clipboard, shell, app launch, window control, files, plus payments gated behind explicit yes confirmation.
- HTTP server on 0.0.0.0:7452 serves the UI and a REST + SSE API.

## Brand Commitments

- Name: OpenSlave. Agent default name: KitKat.
- Visual world pinned by the brief: clean white card, black/orange-free monochrome palette, rounded G2/squircle curves, black orb mascot, off-black agent cards.

## Evidence on Hand

No pre-existing visual assets beyond the repository LICENSE. App icons and README imagery are produced during this build.

## Product Principles

1. One click away: the tray icon is the front door, the card is the whole app.
2. The creature is the interface: KitKat's eyes carry the app's life and state.
3. Trust through receipts: every message shows Sent then Seen, and the agent asks before money moves.
4. One UI everywhere: the same card works on desktop and on a phone over Tailscale.

## Accessibility & Inclusion

Respects `prefers-reduced-motion` for decorative loops; all controls carry accessible labels; focus states are visible in both themes.
