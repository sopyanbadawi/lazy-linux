use crate::db;
use serde::Serialize;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static TRACKING_ENABLED: AtomicBool = AtomicBool::new(true);

#[derive(Debug, Serialize)]
pub struct ScreenTimeSummary {
    pub today_secs: i64,
    pub most_used_app: String,
    pub most_used_secs: i64,
    pub avg_7d_secs: i64,
    pub peak_hour: String,
}

pub fn set_tracking_enabled(enabled: bool) {
    TRACKING_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn tracking_enabled() -> bool {
    TRACKING_ENABLED.load(Ordering::Relaxed)
}

pub fn detect_active_x11_app() -> Option<String> {
    let id_out = Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .output()
        .ok()?;
    if !id_out.status.success() {
        return None;
    }
    let id_str = String::from_utf8_lossy(&id_out.stdout);
    let win_id = id_str.split_whitespace().last()?;
    if win_id == "0x0" || !win_id.starts_with("0x") {
        return None;
    }
    let cls_out = Command::new("xprop")
        .args(["-id", win_id, "WM_CLASS"])
        .output()
        .ok()?;
    if !cls_out.status.success() {
        return None;
    }
    let cls_str = String::from_utf8_lossy(&cls_out.stdout);
    let last_quote = cls_str.rsplit('"').nth(1)?;
    if last_quote.trim().is_empty() {
        None
    } else {
        Some(last_quote.trim().to_string())
    }
}

fn parse_last_u64(text: &str) -> Option<u64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .next_back()
}

fn screen_idle_secs() -> Option<u64> {
    if let Ok(output) = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.ScreenSaver",
            "--object-path",
            "/org/freedesktop/ScreenSaver",
            "--method",
            "org.freedesktop.ScreenSaver.GetSessionIdleTime",
        ])
        .output()
    {
        if output.status.success() {
            if let Some(secs) = parse_last_u64(&String::from_utf8_lossy(&output.stdout)) {
                return Some(secs);
            }
        }
    }
    if let Ok(output) = Command::new("xprintidle").output() {
        if output.status.success() {
            if let Some(ms) = parse_last_u64(&String::from_utf8_lossy(&output.stdout)) {
                return Some(ms / 1000);
            }
        }
    }
    None
}

pub fn start_tracker_thread() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        if !tracking_enabled() {
            continue;
        }
        if let Some(idle_secs) = screen_idle_secs() {
            if idle_secs >= 60 {
                continue;
            }
        }
        if let Some(app) = detect_active_x11_app() {
            if app.to_ascii_lowercase().contains("layzee") {
                continue;
            }
            let _ = db::add_screentime_tick(&app, 5);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_idle_values() {
        assert_eq!(parse_last_u64("(uint64 12345,)"), Some(12345));
        assert_eq!(parse_last_u64("90000\n"), Some(90000));
        assert_eq!(parse_last_u64(""), None);
    }
}
