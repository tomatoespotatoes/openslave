mod engine;
mod llm;
mod server;
mod settings;
mod state;
mod tools;

use serde_json::Value;
use state::AppState;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

const PANEL_LABEL: &str = "panel";
const TRAY_ID: &str = "openslave-tray";

fn data_dir(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("openslave"))
}

fn hide_panel(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.emit_all("panel", serde_json::json!({ "open": false }));
    }
}

/// Open the UI in the default browser instead of the Tauri panel.
/// The page is the same card served over Tailscale (works from this PC too).
fn open_in_browser(app: &AppHandle) {
    let url = app
        .try_state::<AppState>()
        .map(|state| state.info().url)
        .unwrap_or_else(|| "http://127.0.0.1:7452".to_string());
    if open::that_detached(&url).is_err() {
        let _ = open::that(url);
    }
}

#[tauri::command]
fn get_state(state: tauri::State<'_, AppState>) -> Value {
    server::snapshot_json(&state)
}

#[tauri::command]
fn hide_panel_cmd(app: AppHandle) {
    hide_panel(&app);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn set_autostart(app: AppHandle, state: tauri::State<'_, AppState>, enabled: bool) -> Result<Value, String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let res = if enabled {
        manager.enable().map_err(|e| e.to_string())
    } else {
        manager.disable().map_err(|e| e.to_string())
    };
    match res {
        Ok(()) => {
            let mut s = state.settings();
            s.autostart = enabled;
            *state.0.settings.write().unwrap() = s.clone();
            state.save_settings(&s);
            state.emit("settings", serde_json::json!(s));
            Ok(serde_json::json!({ "ok": true }))
        }
        Err(e) => Ok(serde_json::json!({ "ok": false, "error": e })),
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .setup(|app| {
            let handle = app.handle().clone();
            let dir = data_dir(&handle);
            let settings = {
                let mut s: settings::Settings = std::fs::read_to_string(settings::settings_file(&dir))
                    .ok()
                    .and_then(|raw| serde_json::from_str(&raw).ok())
                    .unwrap_or_default();
                s.sanitize();
                s
            };
            let info = server::info(settings.port);
            let state = AppState::new(dir, info);

            // Autostart follows the saved setting (default: on).
            {
                use tauri_plugin_autostart::ManagerExt;
                let manager = handle.autolaunch();
                let currently = manager.is_enabled().unwrap_or(false);
                if settings.autostart && !currently {
                    let _ = manager.enable();
                } else if !settings.autostart && currently {
                    let _ = manager.disable();
                }
            }

            app.manage(state.clone());
            let _ = state.0.app.set(handle.clone());

            // --- Tray ---------------------------------------------------------
            let icon = app
                .default_window_icon()
                .cloned()
                .expect("app icon is bundled");
            let open_item = MenuItem::with_id(app, "open", "Open OpenSlave", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit OpenSlave", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_item, &quit_item])?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(icon)
                .tooltip("OpenSlave")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => open_in_browser(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        // Left click opens the page in the browser, never the native panel.
                        // Right click keeps showing the menu (Open / Quit).
                        open_in_browser(tray.app_handle());
                    }
                })
                .build(app)?;

            // --- Hidden helper window ------------------------------------------
            // The tray icon opens the UI in the browser; this window stays hidden
            // and only exists so the process keeps its tray-resident lifecycle.
            // Release builds always load the bundled UI: never a dev server URL.
            let dev_url = if cfg!(debug_assertions) {
                app.config().build.dev_url.clone()
            } else {
                None
            };
            let url = dev_url
                .map(WebviewUrl::External)
                .unwrap_or_else(|| WebviewUrl::App("index.html".into()));
            let win = WebviewWindowBuilder::new(app, PANEL_LABEL, url)
                .title("OpenSlave")
                .inner_size(430.0, 760.0)
                .position(0.0, 0.0)
                .resizable(false)
                .maximizable(false)
                .minimizable(false)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .visible(false)
                .skip_taskbar(true)
                .build()?;
            let _ = win.set_ignore_cursor_events(false);
            let win_clone = win.clone();
            win.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = win_clone.hide();
                }
            });

            // --- HTTP server for the mobile UI (and the shared API) ------------
            let st = state.clone();
            let port = settings.port;
            tauri::async_runtime::spawn(async move {
                server::run(st, port).await;
            });
            let _ = &handle;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            hide_panel_cmd,
            quit_app,
            set_autostart
        ])
        .build(tauri::generate_context!())
        .expect("error while building OpenSlave")
        .run(|app, event| {
            if let RunEvent::ExitRequested { code: None, api, .. } = event {
                // Closing the window keeps the app in the tray.
                if app.get_webview_window(PANEL_LABEL).is_some() {
                    api.prevent_exit();
                }
            }
        });
}
