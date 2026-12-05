use crate::state::{AppState, CollectorCmd};
use crate::updater::check_for_updates;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub fn setup_tray(app: &AppHandle) -> anyhow::Result<()> {
    let icon_bytes = include_bytes!("../icons/icon.png");
    let icon = Image::from_bytes(icon_bytes)?;

    let ver = env!("CARGO_PKG_VERSION");
    let open_item = MenuItem::with_id(app, "open", format!("Abrir DBD Tracker (v{ver})"), true, None::<&str>)?;
    let collect_item = MenuItem::with_id(app, "collect", "Atualizar Partidas Agora", true, None::<&str>)?;
    let update_item = MenuItem::with_id(app, "updates", "Verificar Atualizações...", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&open_item, &sep1, &collect_item, &update_item, &sep2, &quit_item],
    )?;

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .tooltip(format!("DBD Tracker Overlay v{ver}"))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                show_or_recreate_main_window(app);
            }
            "collect" => {
                let state = app.state::<AppState>();
                let tx = state.collector_tx.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = tx
                        .send(CollectorCmd::CollectNow {
                            full: true,
                            manual: true,
                        })
                        .await;
                });
            }
            "updates" => {
                show_or_recreate_main_window(app);
                let app_c = app.clone();
                tauri::async_runtime::spawn(async move {
                    check_for_updates(&app_c).await;
                });
            }
            "quit" => {
                let state = app.state::<AppState>();
                {
                    let mut f = state.flags.lock().unwrap();
                    f.is_quitting = true;
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    if win.is_visible().unwrap_or(false) {
                        hide_main_window(app);
                    } else {
                        show_or_recreate_main_window(app);
                    }
                } else {
                    show_or_recreate_main_window(app);
                }
            }
        })
        .build(app)?;

    Ok(())
}

pub fn hide_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    let mut f = state.flags.lock().unwrap();
    f.hidden_since = Some(std::time::Instant::now());
}

pub fn show_or_recreate_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let mut f = state.flags.lock().unwrap();
        f.hidden_since = None;
    }

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }

    let (compact, always_on_top) = {
        let f = state.flags.lock().unwrap();
        (f.compact, f.always_on_top)
    };
    let (w, h) = if compact { (520.0, 680.0) } else { (1200.0, 800.0) };

    if let Ok(win) = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("DBD Tracker Overlay")
        .inner_size(w, h)
        .min_inner_size(440.0, 500.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(always_on_top)
        .resizable(true)
        .visible(true)
        .build()
    {
        attach_main_window_handlers(app, &win);
        let _ = win.set_focus();
    }
}

pub fn attach_main_window_handlers(app: &AppHandle, win: &tauri::WebviewWindow) {
    let app_handle = app.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            let state = app_handle.state::<AppState>();
            let quitting = state.flags.lock().unwrap().is_quitting;
            if !quitting {
                api.prevent_close();
                hide_main_window(&app_handle);
            }
        }
    });
}

/// Background task that closes the WebView window after 30s hidden in tray
/// (leaving the Rust daemon + collector running at ~15-25 MB RAM).
pub fn spawn_hibernation_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            interval.tick().await;
            let state = app.state::<AppState>();
            let hibernate_enabled = state.config.read().await.hibernate_when_hidden;
            if !hibernate_enabled {
                continue;
            }
            let should_hibernate = {
                let f = state.flags.lock().unwrap();
                match f.hidden_since {
                    Some(since) => since.elapsed() >= std::time::Duration::from_secs(30),
                    None => false,
                }
            };
            if should_hibernate {
                if let Some(win) = app.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(true) {
                        tracing::info!("Hibernando WebView na bandeja para economia de RAM");
                        // Mark quitting temporarily? No, win.destroy() bypasses CloseRequested!
                        let _ = win.destroy();
                    }
                }
                let mut f = state.flags.lock().unwrap();
                f.hidden_since = None;
            }
        }
    });
}
