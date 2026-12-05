#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dbd_collector::extract_auth_token;
use dbd_core::AppPaths;
use serde_json::Value;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;
use wry::{WebContext, WebViewBuilder};
#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

#[cfg(target_os = "windows")]
const LOGIN_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[cfg(not(target_os = "windows"))]
const LOGIN_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug)]
enum UserEvent {
    Captured(Value),
    FinishExit(i32),
    Timeout,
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

fn load_window_icon() -> Option<tao::window::Icon> {
    const ICON_PNG: &[u8] = include_bytes!("../../dbd-native/assets/icon.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()]
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        _ => return None,
    };
    tao::window::Icon::from_rgba(rgba, info.width, info.height).ok()
}

fn run_ui_window(url: &str, compact: bool, always_on_top: bool) -> anyhow::Result<()> {
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let (w, h) = if compact {
        (520.0, 680.0)
    } else {
        (1180.0, 760.0)
    };
    let window = WindowBuilder::new()
        .with_title("DBD Tracker")
        .with_window_icon(load_window_icon())
        .with_inner_size(LogicalSize::new(w, h))
        .with_min_inner_size(LogicalSize::new(460.0, 520.0))
        .with_always_on_top(always_on_top)
        .build(&event_loop)?;

    let builder = WebViewBuilder::new()
        .with_url(url)
        .with_background_color((10, 13, 19, 255));
    #[cfg(target_os = "linux")]
    let _webview = builder.build_gtk(window.default_vbox().unwrap())?;
    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window)?;

    let main_id = window.id();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            window_id,
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            if window_id == main_id {
                *control_flow = ControlFlow::Exit;
                std::process::exit(0);
            }
        }
    });
}

fn run_bhvr_auth(silent: bool) -> anyhow::Result<()> {
    let timeout_secs: u64 = if silent { 25 } else { 300 };

    let paths = AppPaths::resolve()?;
    let webview_dir = paths.data_dir.join("auth-webview");
    std::fs::create_dir_all(&webview_dir)?;

    let nonce = Uuid::new_v4().to_string();
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let port = std_listener.local_addr()?.port();

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let expected_nonce = nonce.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async move {
            let Ok(listener) = TcpListener::from_std(std_listener) else {
                let _ = proxy.send_event(UserEvent::Timeout);
                return;
            };
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
            loop {
                let accept_res = tokio::time::timeout_at(deadline, listener.accept()).await;
                let Ok(Ok((mut socket, _))) = accept_res else {
                    let _ = proxy.send_event(UserEvent::Timeout);
                    break;
                };
                let mut buf = vec![0u8; 65536];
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
                            let _ = proxy.send_event(UserEvent::Captured(parsed));
                            break;
                        }
                    }
                }
            }
        });
    });

    let window = WindowBuilder::new()
        .with_title("DBD Tracker - Login Oficial BHVR")
        .with_inner_size(LogicalSize::new(1050.0, 740.0))
        .with_visible(!silent)
        .with_always_on_top(!silent)
        .build(&event_loop)?;

    let auto_sso_js = if silent {
        r#"
          var ssoClicked = false;
          setTimeout(function() {
            if (sent || ssoClicked) return;
            try {
              if (!location.hostname.includes('deadbydaylight.com')) return;
              var btns = Array.from(document.querySelectorAll('button, a'));
              var target = btns.find(function(el) {
                var t = (el.innerText || el.textContent || '').trim().toLowerCase();
                return t === 'sign in' || t === 'log in' || t === 'login' || t === 'entrar' || t.includes('behaviour');
              });
              if (target) {
                ssoClicked = true;
                target.click();
              }
            } catch(e) {}
          }, 2500);
        "#
    } else {
        ""
    };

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
          }}, 700);
          {auto_sso_js}
        }})();"#
    );

    let mut web_context = WebContext::new(Some(webview_dir));

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url("https://stats.deadbydaylight.com/")
        .with_user_agent(LOGIN_USER_AGENT)
        .with_initialization_script(&init_script)
        .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Allow);
    #[cfg(target_os = "linux")]
    let _webview = builder.build_gtk(window.default_vbox().unwrap())?;
    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window)?;

    let main_window_id = window.id();
    let exit_proxy = event_loop.create_proxy();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } if window_id == main_window_id => {
                *control_flow = ControlFlow::Exit;
                std::process::exit(1);
            }
            Event::UserEvent(UserEvent::Captured(val)) => {
                if let Ok(json_str) = serde_json::to_string(&val) {
                    println!("{json_str}");
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                // Esconde a janela e dá tempo para o WebKit persistir cookies/localStorage no disco
                window.set_visible(false);
                let p = exit_proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1800));
                    let _ = p.send_event(UserEvent::FinishExit(0));
                });
            }
            Event::UserEvent(UserEvent::FinishExit(_code)) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Timeout) => {
                *control_flow = ControlFlow::Exit;
                std::process::exit(1);
            }
            _ => {}
        }
    });
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    if let Some(pos) = args.iter().position(|a| a == "--url") {
        if let Some(url) = args.get(pos + 1) {
            let compact = args.iter().any(|a| a == "--compact");
            let aot = args.iter().any(|a| a == "--always-on-top");
            return run_ui_window(url, compact, aot);
        }
    }

    let silent = args.iter().any(|a| a == "--silent");
    run_bhvr_auth(silent)
}
