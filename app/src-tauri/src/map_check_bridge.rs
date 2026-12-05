use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAP_CHECK_WIP: bool = true;

#[derive(Debug, Clone, Serialize)]
pub struct MapCheckStatus {
    pub status: String,
    pub active: bool,
    pub wip: bool,
}

impl Default for MapCheckStatus {
    fn default() -> Self {
        Self {
            status: "disabled".to_string(),
            active: false,
            wip: MAP_CHECK_WIP,
        }
    }
}

pub fn show_map_preview(app: &AppHandle, corner: &str, size: u32, opacity: u32) -> anyhow::Result<()> {
    if let Some(existing) = app.get_webview_window("map-preview") {
        let _ = existing.close();
    }

    let sz = size.clamp(200, 600) as f64;
    let op = (opacity.clamp(10, 100) as f64) / 100.0;

    let (x, y) = if let Some(main_win) = app.get_webview_window("main") {
        if let Ok(Some(mon)) = main_win.current_monitor() {
            let s = mon.size();
            let pos = mon.position();
            let scale = mon.scale_factor();
            let sw = s.width as f64 / scale;
            let sh = s.height as f64 / scale;
            let px = pos.x as f64 / scale;
            let py = pos.y as f64 / scale;
            match corner {
                "top-left" => (px + 20.0, py + 20.0),
                "bottom-left" => (px + 20.0, py + sh - sz - 20.0),
                "bottom-right" => (px + sw - sz - 20.0, py + sh - sz - 20.0),
                _ => (px + sw - sz - 20.0, py + 20.0),
            }
        } else {
            (40.0, 40.0)
        }
    } else {
        (40.0, 40.0)
    };

    let html = format!(
        r#"<!doctype html><html><body style="margin:0;width:100vw;height:100vh;display:flex;align-items:center;justify-content:center;background:rgba(10,13,19,{op:.2});border:2px solid #ec3c3c;border-radius:12px;color:#fff;font-family:sans-serif;text-align:center;user-select:none;">
        <div><div style="font-size:12px;color:#ec3c3c;font-weight:800;letter-spacing:1px;">PREVIEW DO MAPA (WIP)</div>
        <div style="font-size:15px;font-weight:700;margin-top:6px;">DVARKA DEEPWOOD - TOBA LANDING</div>
        <div style="font-size:11px;color:#a9b4c4;margin-top:8px;">Pressione Backspace ou feche na bandeja</div></div>
        </body></html>"#
    );
    let data_url = format!(
        "data:text/html;charset=utf-8,{}",
        simple_percent_encode(&html)
    );

    let win = WebviewWindowBuilder::new(
        app,
        "map-preview",
        WebviewUrl::External(data_url.parse()?),
    )
    .title("DBD Map Preview")
    .inner_size(sz, sz)
    .position(x, y)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(false)
    .skip_taskbar(true)
    .focused(false)
    .build()?;

    let _ = win.set_ignore_cursor_events(true);
    Ok(())
}

pub fn close_map_preview(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("map-preview") {
        let _ = win.close();
    }
}

fn simple_percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
