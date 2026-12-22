#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod collector;
mod rpc;
mod state;

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use collector::run_collect_cycle;
use dbd_collector::{BhvrApiClient, CollectorStatus};
use dbd_community::{
    import_legacy_synced_keys_to_db, CommunityClient, CommunityStatus, DEFAULT_COMMUNITY_API_URL,
};
use dbd_core::{AppPaths, Database, ImageCache, UserConfig};
use dbd_wiki::WikiCatalog;
use futures_util::stream::Stream;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use include_dir::{include_dir, Dir};
use rpc::RpcPayload;
use serde::Deserialize;
use serde_json::Value;
use state::{AppState, UiAction};
use std::convert::Infallible;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, Mutex, Notify, RwLock};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use uuid::Uuid;

static FRONTEND_DIST: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../frontend/dist");

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

fn port_file(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("daemon.port")
}

fn try_wakeup_existing_daemon(paths: &AppPaths) -> bool {
    let Ok(raw) = std::fs::read_to_string(port_file(paths)) else {
        return false;
    };
    let mut parts = raw.trim().splitn(2, ':');
    let Some(port) = parts.next().and_then(|p| p.parse::<u16>().ok()) else {
        return false;
    };
    let Some(token) = parts.next() else {
        return false;
    };
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_millis(500),
    ) else {
        return false;
    };
    use std::io::{Read, Write};
    let req = format!(
        "POST /api/wakeup HTTP/1.1\r\nHost: 127.0.0.1\r\nX-DBD-Token: {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    if stream.write_all(req.as_bytes()).is_err() || stream.flush().is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf).unwrap_or(0);
    let resp = String::from_utf8_lossy(&buf[..n]);
    resp.starts_with("HTTP/1.1 200") || resp.starts_with("HTTP/1.0 200")
}

fn content_type_for(path: &str) -> &'static str {
    if path.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if path.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    }
}

async fn serve_static(uri: Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let file = FRONTEND_DIST
        .get_file(rel)
        .or_else(|| FRONTEND_DIST.get_file("index.html"));
    match file {
        Some(f) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, content_type_for(f.path().to_str().unwrap_or("")))],
            f.contents(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

async fn handle_wakeup(State(state): State<Arc<AppState>>, headers: HeaderMap) -> StatusCode {
    let tok = headers
        .get("x-dbd-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if tok != state.token {
        return StatusCode::FORBIDDEN;
    }
    let _ = state.ui_action_tx.send(UiAction::ShowUi);
    StatusCode::OK
}

async fn handle_rpc(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<RpcPayload>,
) -> Response {
    let tok = headers
        .get("x-dbd-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if tok != state.token {
        return (StatusCode::FORBIDDEN, "Token inválido").into_response();
    }
    match rpc::dispatch(state, payload).await {
        Ok(val) => Json(val).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    }
}

async fn handle_events(
    State(state): State<Arc<AppState>>,
    Query(q): Query<TokenQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    if q.token.as_deref() != Some(state.token.as_str()) {
        return Err(StatusCode::FORBIDDEN);
    }
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok((name, payload)) => {
            let data = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
            Some(Ok(Event::default().event(name).data(data)))
        }
        Err(_) => None,
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

fn spawn_ui_process(port: u16, token: &str, compact: bool, aot: bool) -> anyhow::Result<Child> {
    let ui_bin = AppState::find_ui_binary();
    let url = if compact {
        format!("http://127.0.0.1:{port}/?token={token}&compact=1")
    } else {
        format!("http://127.0.0.1:{port}/?token={token}")
    };
    let mut cmd = Command::new(ui_bin);
    cmd.arg("--url").arg(url);
    if compact {
        cmd.arg("--compact");
    }
    if aot {
        cmd.arg("--always-on-top");
    }
    #[cfg(target_os = "linux")]
    {
        cmd.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        cmd.env("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(child)
}

#[cfg(target_os = "windows")]
fn pump_windows_messages() {
    #[repr(C)]
    struct POINT {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct MSG {
        hwnd: isize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: POINT,
    }
    const PM_REMOVE: u32 = 0x0001;
    unsafe extern "system" {
        fn PeekMessageW(
            lp_msg: *mut MSG,
            h_wnd: isize,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
            w_remove_msg: u32,
        ) -> i32;
        fn TranslateMessage(lp_msg: *const MSG) -> i32;
        fn DispatchMessageW(lp_msg: *const MSG) -> isize;
    }
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn make_tray_icon() -> Icon {
    const TRAY_PNG: &[u8] = include_bytes!("../assets/tray.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(TRAY_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    if let Ok(mut reader) = decoder.read_info() {
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
        if let Ok(info) = reader.next_frame(&mut buf) {
            let rgba = match info.color_type {
                png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
                png::ColorType::Rgb => buf[..info.buffer_size()]
                    .chunks_exact(3)
                    .flat_map(|c| [c[0], c[1], c[2], 255])
                    .collect(),
                _ => Vec::new(),
            };
            if !rgba.is_empty() {
                if let Ok(icon) = Icon::from_rgba(rgba, info.width, info.height) {
                    return icon;
                }
            }
        }
    }
    Icon::from_rgba(vec![236u8; 16 * 16 * 4], 16, 16).expect("fallback tray icon")
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let paths = AppPaths::resolve()?;
    if try_wakeup_existing_daemon(&paths) {
        return Ok(());
    }

    let args: Vec<String> = std::env::args().collect();
    let cfg = UserConfig::load(&paths.config_path());
    let start_hidden =
        args.iter().any(|a| a == "--hidden" || a == "--no-ui") || cfg.start_minimized;
    let mut db = Database::open(&paths.db_path(), cfg.user_email.clone())?;
    let _ = import_legacy_synced_keys_to_db(&paths.community_session_path(), &mut db);

    let total = db.count_matches().unwrap_or(0);
    let initial_collector = CollectorStatus {
        message: if cfg.auth_store.is_some() {
            format!("Pronto ({total} partidas)")
        } else {
            "Faça login na conta BHVR para iniciar.".to_string()
        },
        logged_in: cfg.auth_store.is_some(),
        collecting: false,
        last_run: None,
        user_email: cfg.user_email.clone(),
    };

    let community = CommunityClient::new(
        Some(DEFAULT_COMMUNITY_API_URL),
        paths.community_session_path(),
    );
    let initial_comm_sess = community.get_session();
    let initial_community = CommunityStatus {
        configured: true,
        enabled: cfg.community_opt_in,
        syncing: false,
        email: initial_comm_sess.as_ref().and_then(|s| s.email.clone()),
        email_confirmed: initial_comm_sess
            .as_ref()
            .map(|s| s.email_confirmed)
            .unwrap_or(false),
        official_email: cfg.user_email.clone(),
        pending_email: cfg.community_pending_email.clone(),
        message: if cfg.community_opt_in {
            "Contribuição ativa.".to_string()
        } else {
            "Contribuição desativada.".to_string()
        },
    };

    let (ui_action_tx, mut ui_action_rx) = mpsc::unbounded_channel::<UiAction>();
    let (events_tx, _) = broadcast::channel::<(String, Value)>(64);
    let collect_notify = Arc::new(Notify::new());
    let token = Uuid::new_v4().to_string();

    let state = Arc::new(AppState {
        paths: paths.clone(),
        db: StdMutex::new(db),
        config: Mutex::new(cfg),
        collector_status: RwLock::new(initial_collector),
        community_status: RwLock::new(initial_community),
        bhvr: BhvrApiClient::new(),
        community,
        wiki: WikiCatalog::new(paths.wiki_cache_path()),
        image_cache: ImageCache::new(paths.image_cache_dir()),
        collect_notify: collect_notify.clone(),
        ui_action_tx: ui_action_tx.clone(),
        events_tx,
        auth_busy: AtomicBool::new(false),
        last_silent_auth_at: Mutex::new(None),
        compact: AtomicBool::new(false),
        token: token.clone(),
    });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()?;

    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let port = std_listener.local_addr()?.port();
    std::fs::create_dir_all(&paths.data_dir)?;
    std::fs::write(port_file(&paths), format!("{port}:{token}"))?;

    // Start Axum HTTP server
    let http_state = state.clone();
    rt.spawn(async move {
        let app = Router::new()
            .route("/api/rpc", post(handle_rpc))
            .route("/api/events", get(handle_events))
            .route("/api/wakeup", post(handle_wakeup))
            .fallback(get(serve_static))
            .with_state(http_state);

        if let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) {
            let _ = axum::serve(listener, app).await;
        }
    });

    // Background collector loop
    let bg_state = state.clone();
    rt.spawn(async move {
        let has_auth = bg_state.config.lock().await.auth_store.is_some();
        if has_auth {
            run_collect_cycle(&bg_state, true).await;
        }
        loop {
            let interval_sec = bg_state.config.lock().await.collector_interval_sec.max(10);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(interval_sec)) => {}
                _ = bg_state.collect_notify.notified() => {}
            }
            if bg_state.config.lock().await.auth_store.is_some() {
                run_collect_cycle(&bg_state, true).await;
            }
        }
    });

    #[cfg(target_os = "linux")]
    let _ = gtk::init();

    let tray_menu = Menu::new();
    let item_open = MenuItem::new("Abrir / Ocultar DBD Tracker", true, None);
    let item_collect = MenuItem::new("Coletar Agora", true, None);
    let item_login = MenuItem::new("Login BHVR", true, None);
    let item_quit = MenuItem::new("Sair", true, None);
    let _ = tray_menu.append(&item_open);
    let _ = tray_menu.append(&item_collect);
    let _ = tray_menu.append(&item_login);
    let _ = tray_menu.append(&item_quit);

    let _tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("DBD Tracker")
        .with_icon(make_tray_icon())
        .build()
        .ok();

    let hk_manager = GlobalHotKeyManager::new().ok();
    let toggle_hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyF);
    if let Some(ref mgr) = hk_manager {
        let _ = mgr.register(toggle_hk);
    }

    let mut ui_child: Option<Child> = None;
    let mut last_toggle_at: Option<std::time::Instant> = None;
    if !start_hidden {
        ui_child = spawn_ui_process(port, &token, false, false).ok();
    }

    loop {
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        #[cfg(target_os = "windows")]
        pump_windows_messages();

        if let Some(ref mut ch) = ui_child {
            if let Ok(Some(_)) = ch.try_wait() {
                ui_child = None;
            }
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == item_open.id() {
                let _ = ui_action_tx.send(UiAction::ToggleUi);
            } else if ev.id == item_collect.id() {
                let _ = ui_action_tx.send(UiAction::CollectNow);
            } else if ev.id == item_login.id() {
                let _ = ui_action_tx.send(UiAction::LoginBhvr);
            } else if ev.id == item_quit.id() {
                let _ = ui_action_tx.send(UiAction::Quit);
            }
        }

        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                let _ = ui_action_tx.send(UiAction::ToggleUi);
            }
        }

        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.id == toggle_hk.id() && ev.state == HotKeyState::Pressed {
                let _ = ui_action_tx.send(UiAction::ToggleUi);
            }
        }

        let mut should_quit = false;
        while let Ok(action) = ui_action_rx.try_recv() {
            match action {
                UiAction::ToggleUi => {
                    if let Some(prev) = last_toggle_at {
                        if prev.elapsed() < Duration::from_millis(400) {
                            continue;
                        }
                    }
                    last_toggle_at = Some(std::time::Instant::now());
                    if let Some(mut ch) = ui_child.take() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                    } else {
                        let compact = state.compact.load(Ordering::Acquire);
                        ui_child = spawn_ui_process(port, &token, compact, false).ok();
                    }
                }
                UiAction::ShowUi => {
                    if let Some(mut ch) = ui_child.take() {
                        if ch.try_wait().ok().flatten().is_none() {
                            let _ = ch.kill();
                            let _ = ch.wait();
                        }
                    }
                    let compact = state.compact.load(Ordering::Acquire);
                    ui_child = spawn_ui_process(port, &token, compact, false).ok();
                }
                UiAction::HideUi => {
                    if let Some(mut ch) = ui_child.take() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                    }
                }
                UiAction::ToggleCompact => {
                    if let Some(mut ch) = ui_child.take() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                    }
                    let compact = state.compact.load(Ordering::Acquire);
                    ui_child = spawn_ui_process(port, &token, compact, false).ok();
                }
                UiAction::CollectNow => {
                    collect_notify.notify_one();
                }
                UiAction::LoginBhvr => {
                    let st = state.clone();
                    rt.spawn(async move {
                        let _ = rpc::dispatch(
                            st,
                            RpcPayload {
                                cmd: "show_login".to_string(),
                                args: Value::Null,
                            },
                        )
                        .await;
                    });
                }
                UiAction::Quit => {
                    should_quit = true;
                }
            }
        }

        if should_quit {
            if let Some(mut ch) = ui_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            break;
        }

        std::thread::sleep(Duration::from_millis(16));
    }

    let _ = std::fs::remove_file(port_file(&paths));
    Ok(())
}
