use crate::state::{AppState, CollectorCmd};
use dbd_collector::extract_auth_token;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

static OPENING_LOGIN: AtomicBool = AtomicBool::new(false);

struct OpeningGuard;
impl OpeningGuard {
    fn try_acquire() -> Option<Self> {
        if OPENING_LOGIN
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Some(Self)
        } else {
            None
        }
    }
}
impl Drop for OpeningGuard {
    fn drop(&mut self) {
        OPENING_LOGIN.store(false, Ordering::Release);
    }
}

#[cfg(target_os = "windows")]
const LOGIN_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[cfg(not(target_os = "windows"))]
const LOGIN_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn extract_raw_from_http_request(req: &str) -> Option<String> {
    let first_line = req.lines().next()?;
    if first_line.starts_with("GET ") {
        let path_part = first_line.split_whitespace().nth(1)?;
        let query = path_part.split('?').nth(1)?;
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("raw=") {
                return percent_decode(val);
            }
        }
    }
    let body = req.split("\r\n\r\n").nth(1)?.trim();
    if body.is_empty() {
        None
    } else {
        Some(body.to_string())
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(input.len());
    let raw = input.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            let hex_str = std::str::from_utf8(&raw[i + 1..i + 3]).ok()?;
            let b = u8::from_str_radix(hex_str, 16).ok()?;
            bytes.push(b);
            i += 3;
        } else if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

fn restore_main_always_on_top(app: &AppHandle) {
    let state = app.state::<AppState>();
    let saved_aot = state.flags.lock().unwrap().always_on_top;
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.set_always_on_top(saved_aot);
    }
}

pub async fn open_bhvr_login_window(app: &AppHandle) -> anyhow::Result<()> {
    let Some(_guard) = OpeningGuard::try_acquire() else {
        tracing::info!("Abertura da janela de login já em andamento; ignorando clique duplicado.");
        return Ok(());
    };

    if let Some(existing) = app.get_webview_window("bhvr-login") {
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.set_always_on_top(false);
        }
        let _ = existing.set_always_on_top(true);
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        tracing::info!("Janela bhvr-login existente trazida para frente.");
        return Ok(());
    }

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.set_always_on_top(false);
    }

    {
        let state = app.state::<AppState>();
        let mut st = state.collector_status.write().await;
        st.message = "Abrindo janela oficial de login...".to_string();
        let _ = app.emit("collector-status", st.clone());
    }

    let nonce = Uuid::new_v4().to_string();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();

    let app_for_server = app.clone();
    let expected_nonce = nonce.clone();
    tokio::spawn(async move {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
        loop {
            let accept_res = tokio::select! {
                _ = &mut cancel_rx => {
                    tracing::info!("Listener de login encerrado porque a janela foi fechada.");
                    break;
                }
                res = tokio::time::timeout_at(deadline, listener.accept()) => res,
            };

            let Ok(Ok((mut socket, _))) = accept_res else {
                break;
            };
            let mut buf = vec![0u8; 32768];
            let Ok(n) = socket.read(&mut buf).await else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            if !first_line.contains(&expected_nonce) {
                let _ = socket
                    .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                    .await;
                continue;
            }

            let raw_body = extract_raw_from_http_request(&req);
            let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 42\r\n\r\n<html><body>Login concluido!</body></html>";
            let _ = socket.write_all(response.as_bytes()).await;

            if let Some(raw) = raw_body {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    if extract_auth_token(&parsed).is_some() {
                        tracing::info!("Token auth-store capturado com sucesso na janela de login.");
                        finalize_captured_auth(&app_for_server, parsed).await;
                        break;
                    }
                }
            }
        }
    });

    let init_script = format!(
        r#"(function() {{
          var sent = false;
          var timer = setInterval(function() {{
            if (sent) return;
            try {{
              var raw = localStorage.getItem('auth-store');
              if (!raw) return;
              var parsed = JSON.parse(raw);
              var st = parsed.state || parsed;
              var tok = st && st.authToken;
              if (!tok || !tok.token || tok.expired) return;
              if (tok.expirationDate && Date.now() >= (tok.expirationDate - 30000)) return;
              sent = true;
              clearInterval(timer);
              fetch('http://127.0.0.1:{port}/callback?nonce={nonce}', {{
                method: 'POST',
                headers: {{ 'Content-Type': 'text/plain' }},
                body: raw
              }}).catch(function() {{
                window.location.href = 'http://127.0.0.1:{port}/callback?nonce={nonce}&raw=' + encodeURIComponent(raw);
              }});
            }} catch(e) {{}}
          }}, 750);
        }})();"#,
    );

    let url: tauri::Url = "https://stats.deadbydaylight.com/".parse()?;
    let builder = WebviewWindowBuilder::new(app, "bhvr-login", WebviewUrl::External(url))
        .title("DBD Tracker - Login Oficial BHVR")
        .inner_size(1050.0, 740.0)
        .center()
        .visible(true)
        .focused(true)
        .always_on_top(true)
        .user_agent(LOGIN_USER_AGENT)
        .on_new_window(|_url, _features| tauri::webview::NewWindowResponse::Allow)
        .initialization_script(&init_script);

    let win = match builder.build() {
        Ok(w) => w,
        Err(e) => {
            tracing::error!("Erro ao criar janela bhvr-login: {e}");
            let _ = cancel_tx.send(());
            restore_main_always_on_top(app);
            return Err(e.into());
        }
    };

    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
    tracing::info!("Janela bhvr-login aberta e focada (callback port={port}).");

    let cancel_slot = Arc::new(Mutex::new(Some(cancel_tx)));
    let app_on_close = app.clone();
    win.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            tracing::info!("Janela bhvr-login destruída; restaurando always_on_top.");
            if let Some(tx) = cancel_slot.lock().unwrap().take() {
                let _ = tx.send(());
            }
            restore_main_always_on_top(&app_on_close);
        }
    });

    Ok(())
}

pub async fn finalize_captured_auth(app: &AppHandle, auth_store: Value) {
    let state = app.state::<AppState>();
    {
        let mut cfg = state.config.write().await;
        cfg.auth_store = Some(auth_store);
        let _ = cfg.save(&state.paths.config_path());
    }
    if let Some(win) = app.get_webview_window("bhvr-login") {
        let _ = win.close();
    }
    restore_main_always_on_top(app);
    {
        let mut st = state.collector_status.write().await;
        st.logged_in = true;
        st.message = "Login concluído com sucesso! Coletando dados...".to_string();
        let _ = app.emit("collector-status", st.clone());
    }
    let _ = state
        .collector_tx
        .send(CollectorCmd::CollectNow {
            full: true,
            manual: true,
        })
        .await;
}

pub async fn clear_bhvr_login(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    if let Some(win) = app.get_webview_window("bhvr-login") {
        let _ = win.clear_all_browsing_data();
        let _ = win.close();
    }
    {
        let mut cfg = state.config.write().await;
        cfg.auth_store = None;
        cfg.user_email = None;
        cfg.save(&state.paths.config_path())?;
    }
    {
        let mut db = state.db.lock().unwrap();
        db.set_user_email(None);
    }
    {
        let mut st = state.collector_status.write().await;
        st.logged_in = false;
        st.user_email = None;
        st.message = "Login limpo. Faça login novamente.".to_string();
        let _ = app.emit("collector-status", st.clone());
    }
    Ok(())
}

/// Attempts to silently refresh an expired BHVR `authToken` by loading
/// `https://stats.deadbydaylight.com/` in a hidden WebView that shares the
/// persistent WebKit/WebView2 cookie & localStorage session.
pub async fn try_silent_auth_from_session(app: &AppHandle) -> Option<Value> {
    if app.get_webview_window("bhvr-login").is_some()
        || app.get_webview_window("bhvr-silent-refresh").is_some()
    {
        return None;
    }

    tracing::info!("Tentando renovação silenciosa da sessão BHVR em WebView oculto...");
    let nonce = Uuid::new_v4().to_string();
    let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
    let port = listener.local_addr().ok()?.port();

    let (result_tx, result_rx) = oneshot::channel::<Value>();
    let expected_nonce = nonce.clone();
    let server_task = tokio::spawn(async move {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut result_tx = Some(result_tx);
        loop {
            let accept_res = tokio::time::timeout_at(deadline, listener.accept()).await;
            let Ok(Ok((mut socket, _))) = accept_res else {
                break;
            };
            let mut buf = vec![0u8; 32768];
            let Ok(n) = socket.read(&mut buf).await else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            if !first_line.contains(&expected_nonce) {
                let _ = socket
                    .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                    .await;
                continue;
            }
            let raw_body = extract_raw_from_http_request(&req);
            let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 2\r\n\r\nok";
            let _ = socket.write_all(response.as_bytes()).await;

            if let Some(raw) = raw_body {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    if extract_auth_token(&parsed).is_some() {
                        if let Some(tx) = result_tx.take() {
                            let _ = tx.send(parsed);
                        }
                        break;
                    }
                }
            }
        }
    });

    let init_script = format!(
        r#"(function() {{
          var sent = false;
          var timer = setInterval(function() {{
            if (sent) return;
            try {{
              var raw = localStorage.getItem('auth-store');
              if (!raw) return;
              var parsed = JSON.parse(raw);
              var st = parsed.state || parsed;
              var tok = st && st.authToken;
              if (!tok || !tok.token || tok.expired) return;
              if (tok.expirationDate && Date.now() >= (tok.expirationDate - 30000)) return;
              sent = true;
              clearInterval(timer);
              fetch('http://127.0.0.1:{port}/callback?nonce={nonce}', {{
                method: 'POST',
                headers: {{ 'Content-Type': 'text/plain' }},
                body: raw
              }}).catch(function() {{}});
            }} catch(e) {{}}
          }}, 600);
        }})();"#,
    );

    let url: tauri::Url = "https://stats.deadbydaylight.com/".parse().ok()?;
    let win = WebviewWindowBuilder::new(app, "bhvr-silent-refresh", WebviewUrl::External(url))
        .title("DBD Tracker Silent Refresh")
        .inner_size(800.0, 600.0)
        .visible(false)
        .skip_taskbar(true)
        .focused(false)
        .user_agent(LOGIN_USER_AGENT)
        .initialization_script(&init_script)
        .build()
        .ok()?;

    let captured = tokio::time::timeout(std::time::Duration::from_secs(10), result_rx)
        .await
        .ok()
        .and_then(|r| r.ok());

    let _ = win.destroy();
    server_task.abort();

    if let Some(auth_store) = &captured {
        tracing::info!("Sessão BHVR renovada silenciosamente com sucesso!");
        let state = app.state::<AppState>();
        let mut cfg = state.config.write().await;
        cfg.auth_store = Some(auth_store.clone());
        let _ = cfg.save(&state.paths.config_path());
    } else {
        tracing::info!("Renovação silenciosa não encontrou sessão ativa.");
    }

    captured
}
