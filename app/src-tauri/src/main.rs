#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    dbd_tracker_tauri::run();
}
