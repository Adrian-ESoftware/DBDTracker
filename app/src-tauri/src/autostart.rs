use std::fs;
use std::path::PathBuf;

pub fn apply_start_with_system(enabled: bool, start_minimized: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let autostart_dir = if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            PathBuf::from(xdg).join("autostart")
        } else if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".config").join("autostart")
        } else {
            anyhow::bail!("HOME não definido");
        };
        let desktop_file = autostart_dir.join("dbd-tracker.desktop");
        if enabled {
            fs::create_dir_all(&autostart_dir)?;
            let exe_path = std::env::var("APPIMAGE")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::current_exe().unwrap_or_else(|_| PathBuf::from("dbd-tracker")));
            let args = if start_minimized { " --minimized" } else { "" };
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=DBD Tracker\nComment=Dead by Daylight Match Tracker Overlay\nExec=\"{}\"{args}\nTerminal=false\nCategories=Game;Utility;\nX-GNOME-Autostart-enabled=true\n",
                exe_path.display()
            );
            fs::write(&desktop_file, content)?;
        } else if desktop_file.exists() {
            let _ = fs::remove_file(&desktop_file);
        }
    }

    #[cfg(target_os = "windows")]
    {
        let exe_path = std::env::var("PORTABLE_EXECUTABLE_FILE")
            .unwrap_or_else(|_| {
                std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            });
        if !exe_path.is_empty() {
            let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
            if enabled {
                let val = if start_minimized {
                    format!("\"{exe_path}\" --minimized")
                } else {
                    format!("\"{exe_path}\"")
                };
                let _ = std::process::Command::new("reg")
                    .args(["add", key, "/v", "DBDTracker", "/t", "REG_SZ", "/d", &val, "/f"])
                    .output();
            } else {
                let _ = std::process::Command::new("reg")
                    .args(["delete", key, "/v", "DBDTracker", "/f"])
                    .output();
            }
        }
    }

    Ok(())
}
