#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dbd_collector::extract_auth_token;
use dbd_core::AppPaths;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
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
    let timeout_secs: u64 = if silent { 35 } else { 300 };

    let paths = AppPaths::resolve()?;
    let webview_dir = paths.data_dir.join("auth-webview");
    std::fs::create_dir_all(&webview_dir)?;

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let timeout_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(timeout_secs));
        let _ = timeout_proxy.send_event(UserEvent::Timeout);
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
          var ssoAttempts = 0;
          var ssoTimer = setInterval(function() {
            if (sent || ssoClicked || ssoAttempts >= 15) {
              clearInterval(ssoTimer);
              return;
            }
            ssoAttempts++;
            try {
              if (!location.hostname.includes('deadbydaylight.com')) return;
              var btns = Array.from(document.querySelectorAll('button, a'));
              var target = btns.find(function(el) {
                var t = (el.innerText || el.textContent || '').trim().toLowerCase();
                return t === 'sign in' || t === 'log in' || t === 'login' || t === 'entrar' || t.includes('behaviour');
              });
              if (target) {
                ssoClicked = true;
                clearInterval(ssoTimer);
                target.click();
              }
            } catch(e) {}
          }, 1500);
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
              if (window.ipc && typeof window.ipc.postMessage === 'function') {{
                sent = true;
                clearInterval(timer);
                window.ipc.postMessage(raw);
              }}
            }} catch(e) {{}}
          }}, 700);
          {auto_sso_js}
        }})();"#
    );

    let mut web_context = WebContext::new(Some(webview_dir));
    let captured = Arc::new(AtomicBool::new(false));
    let ipc_proxy = proxy.clone();
    let ipc_captured = captured.clone();

    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url("https://stats.deadbydaylight.com/")
        .with_user_agent(LOGIN_USER_AGENT)
        .with_initialization_script(&init_script)
        .with_ipc_handler(move |req| {
            if ipc_captured.load(Ordering::Acquire) {
                return;
            }
            if let Ok(parsed) = serde_json::from_str::<Value>(req.body()) {
                if extract_auth_token(&parsed).is_some()
                    && !ipc_captured.swap(true, Ordering::AcqRel)
                {
                    let _ = ipc_proxy.send_event(UserEvent::Captured(parsed));
                }
            }
        })
        .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Allow);
    #[cfg(target_os = "linux")]
    let _webview = builder.build_gtk(window.default_vbox().unwrap())?;
    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window)?;

    let main_window_id = window.id();
    let exit_proxy = event_loop.create_proxy();
    let mut exit_code: i32 = 0;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _ = &_webview;

        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } if window_id == main_window_id => {
                exit_code = 1;
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Captured(val)) => {
                if let Ok(json_str) = serde_json::to_string(&val) {
                    println!("{json_str}");
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                // Esconde a janela e dá tempo para o WebView2/WebKit persistir cookies/localStorage no disco
                window.set_visible(false);
                let p = exit_proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1800));
                    let _ = p.send_event(UserEvent::FinishExit(0));
                });
            }
            Event::UserEvent(UserEvent::FinishExit(code)) => {
                exit_code = code;
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Timeout) => {
                exit_code = 1;
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                if exit_code != 0 {
                    std::process::exit(exit_code);
                }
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
