use crate::map_check_bridge::close_map_preview;
use crate::state::AppState;
use crate::tray::show_or_recreate_main_window;
use std::str::FromStr;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

fn normalize_electron_shortcut(raw: &str) -> String {
    raw.trim()
        .replace("CommandOrControl", "CmdOrCtrl")
        .replace("Command", "Super")
        .replace("Control", "Ctrl")
}

pub fn register_shortcuts(app: &AppHandle, toggle_overlay: &str, toggle_clicks: &str, close_map: &str) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let toggle_norm = normalize_electron_shortcut(toggle_overlay);
    if let Ok(shortcut) = Shortcut::from_str(&toggle_norm) {
        let _ = gs.on_shortcut(shortcut, |app, _sc, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let state = app.state::<AppState>();
            let was_click_through = {
                let mut f = state.flags.lock().unwrap();
                let was = f.click_through;
                f.click_through = false;
                was
            };
            if was_click_through {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.set_ignore_cursor_events(false);
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                let _ = app.emit("scrape-status", "Controle do mouse restaurado.");
                return;
            }
            if let Some(win) = app.get_webview_window("main") {
                if win.is_visible().unwrap_or(false) {
                    let _ = win.hide();
                    let mut f = state.flags.lock().unwrap();
                    f.hidden_since = Some(std::time::Instant::now());
                } else {
                    show_or_recreate_main_window(app);
                }
            } else {
                show_or_recreate_main_window(app);
            }
        });
    } else {
        tracing::warn!("Atalho toggle_overlay inválido: {toggle_overlay}");
    }

    let clicks_norm = normalize_electron_shortcut(toggle_clicks);
    if let Ok(shortcut) = Shortcut::from_str(&clicks_norm) {
        let _ = gs.on_shortcut(shortcut, |app, _sc, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let state = app.state::<AppState>();
            let new_val = {
                let mut f = state.flags.lock().unwrap();
                f.click_through = !f.click_through;
                f.click_through
            };
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_ignore_cursor_events(new_val);
            }
            let _ = app.emit("click-through-changed", new_val);
        });
    } else {
        tracing::warn!("Atalho toggle_clicks inválido: {toggle_clicks}");
    }

    let close_norm = normalize_electron_shortcut(close_map);
    if let Ok(shortcut) = Shortcut::from_str(&close_norm) {
        let _ = gs.on_shortcut(shortcut, |app, _sc, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            if app.get_webview_window("map-preview").is_some() {
                close_map_preview(app);
            }
        });
    }
}
