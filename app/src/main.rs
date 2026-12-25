#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod db;
mod media;
mod screentime;
mod settings;
mod volume;

use db::TaskSummary;
use media::MediaStatus;
use screentime::ScreenTimeSummary;
use serde::Serialize;
use settings::{load_settings, save_settings, AppSettings};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, PhysicalPosition, State};
use volume::VolumeState;

struct EngineClient {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
}

struct EngineHandle(Mutex<Option<EngineClient>>);

impl Drop for EngineClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug, Serialize)]
struct EngineTestResult {
    ok: bool,
    backend: String,
    transcript: String,
    note: String,
}

#[derive(Debug, Serialize)]
struct DependencyStatus {
    name: String,
    command: String,
    available: bool,
    detail: String,
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_engine_bin() -> Result<PathBuf, String> {
    let current = std::env::current_exe()
        .map_err(|e| format!("Gagal menentukan lokasi aplikasi: {e}"))?;
    if let Some(dir) = current.parent() {
        let candidate = dir.join("layzee-engine");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    find_in_path("layzee-engine").ok_or_else(|| {
        "layzee-engine tidak ditemukan di folder aplikasi atau PATH. Jalankan `cargo build --workspace` atau pasang binary layzee-engine.".to_string()
    })
}

fn kill_engine_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn spawn_engine() -> Result<EngineClient, String> {
    let bin = resolve_engine_bin()?;
    let mut child = Command::new(&bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("Gagal menjalankan {}: {e}", bin.display()))?;

    let Some(stdin) = child.stdin.take() else {
        kill_engine_child(&mut child);
        return Err("Engine tidak menyediakan stdin.".to_string());
    };
    let Some(stdout) = child.stdout.take() else {
        kill_engine_child(&mut child);
        return Err("Engine tidak menyediakan stdout.".to_string());
    };

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && tx.send(trimmed.to_string()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let ready = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(line) => line,
        Err(_) => {
            kill_engine_child(&mut child);
            return Err("Engine tidak mengirim pesan kesiapan dalam 5 detik.".to_string());
        }
    };
    let parsed: serde_json::Value = match serde_json::from_str(&ready) {
        Ok(value) => value,
        Err(e) => {
            kill_engine_child(&mut child);
            return Err(format!("Pesan kesiapan engine bukan JSON valid: {e}"));
        }
    };
    if parsed.get("ok").and_then(|value| value.as_bool()) != Some(true) {
        kill_engine_child(&mut child);
        return Err(format!("Engine gagal start: {ready}"));
    }
    Ok(EngineClient { child, stdin, rx })
}

fn reset_engine(slot: &mut Option<EngineClient>) {
    drop(slot.take());
}

fn send_engine_cmd(
    handle: &EngineHandle,
    cmd: serde_json::Value,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    let mut guard = handle
        .0
        .lock()
        .map_err(|_| "Status engine terkunci.".to_string())?;
    if guard.is_none() {
        *guard = Some(spawn_engine()?);
    }
    let line = serde_json::to_string(&cmd)
        .map_err(|e| format!("Gagal menyusun perintah engine: {e}"))?;
    let response = {
        let client = guard
            .as_mut()
            .ok_or_else(|| "Engine tidak tersedia.".to_string())?;
        if writeln!(client.stdin, "{line}").is_err() || client.stdin.flush().is_err() {
            Err("Gagal menulis perintah ke engine.".to_string())
        } else {
            match client.rx.recv_timeout(timeout) {
                Ok(line) => Ok(line),
                Err(RecvTimeoutError::Timeout) => Err(format!(
                    "Engine tidak merespons dalam {} detik.",
                    timeout.as_secs()
                )),
                Err(RecvTimeoutError::Disconnected) => {
                    Err("Engine berhenti sebelum memberi respons.".to_string())
                }
            }
        }
    };
    match response {
        Ok(line) => serde_json::from_str(&line)
            .map_err(|e| format!("Respons engine bukan JSON valid: {e}")),
        Err(e) => {
            reset_engine(&mut guard);
            Err(e)
        }
    }
}

#[tauri::command]
fn get_settings() -> AppSettings {
    load_settings()
}

#[tauri::command]
fn update_settings(new_settings: AppSettings) -> Result<(), String> {
    if let Some(language) = &new_settings.language {
        if !language.is_empty() && language != "id" && language != "en" {
            return Err("Bahasa tidak didukung.".to_string());
        }
    }
    if let Some(path) = &new_settings.model_path {
        if path.chars().count() > 4096 {
            return Err("Path model terlalu panjang.".to_string());
        }
    }
    if let Some(hotkey) = &new_settings.hotkey {
        if hotkey.chars().count() > 120 {
            return Err("Hotkey terlalu panjang.".to_string());
        }
    }
    save_settings(&new_settings)?;
    screentime::set_tracking_enabled(new_settings.screen_tracking);
    Ok(())
}

#[tauri::command]
fn ping_engine(engine: State<'_, EngineHandle>) -> Result<serde_json::Value, String> {
    send_engine_cmd(
        &engine,
        serde_json::json!({ "cmd": "ping" }),
        Duration::from_secs(5),
    )
}

fn unique_temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("layzee_diag_{}_{}", std::process::id(), nanos))
}

fn run_engine_diagnostic(
    engine: &EngineHandle,
    dir: &Path,
) -> Result<EngineTestResult, String> {
    let model_path = dir.join("stub_model.bin");
    let pcm_path = dir.join("stub_audio.pcm");
    fs::write(&model_path, b"stub-ggml")
        .map_err(|e| format!("Gagal membuat model uji: {e}"))?;
    let mut pcm = Vec::with_capacity(1600 * 4);
    for index in 0..1600 {
        let sample = ((index as f32) * 0.05).sin() * 0.1;
        pcm.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(&pcm_path, &pcm).map_err(|e| format!("Gagal membuat PCM uji: {e}"))?;

    let load = send_engine_cmd(
        engine,
        serde_json::json!({
            "cmd": "load",
            "model": model_path.to_string_lossy(),
            "gpu": false
        }),
        Duration::from_secs(5),
    )?;
    if load.get("ok").and_then(|value| value.as_bool()) != Some(true) {
        return Err(format!("Engine gagal memuat model uji: {load}"));
    }
    let backend = load
        .get("backend")
        .and_then(|value| value.as_str())
        .unwrap_or("cpu")
        .to_string();

    let transcribe = send_engine_cmd(
        engine,
        serde_json::json!({
            "cmd": "transcribe",
            "pcm": pcm_path.to_string_lossy(),
            "lang": "id"
        }),
        Duration::from_secs(15),
    )?;
    if transcribe.get("ok").and_then(|value| value.as_bool()) != Some(true) {
        return Err(format!("Engine gagal menjalankan transkripsi uji: {transcribe}"));
    }
    let transcript = transcribe
        .get("text")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    Ok(EngineTestResult {
        ok: true,
        backend,
        transcript,
        note: "Uji diagnostik mode stub: belum ada transkripsi Whisper nyata; hasil tidak disalin ke clipboard dan tidak disimpan sebagai tugas.".to_string(),
    })
}

#[tauri::command]
fn test_engine_pipeline(engine: State<'_, EngineHandle>) -> Result<EngineTestResult, String> {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder uji: {e}"))?;
    let result = run_engine_diagnostic(&engine, &dir);
    let _ = fs::remove_dir_all(&dir);
    result
}

#[tauri::command]
fn list_audio_devices() -> Result<Vec<String>, String> {
    audio::list_input_devices()
}

#[tauri::command]
fn list_tasks() -> Result<TaskSummary, String> {
    db::list_tasks()
}

#[tauri::command]
fn create_task(text: String, due_time: Option<String>) -> Result<TaskSummary, String> {
    db::add_task(&text, due_time.as_deref().unwrap_or(""))?;
    db::list_tasks()
}

#[tauri::command]
fn toggle_task(id: i64) -> Result<TaskSummary, String> {
    db::toggle_task(id)?;
    db::list_tasks()
}

#[tauri::command]
fn delete_task(id: i64) -> Result<TaskSummary, String> {
    db::delete_task(id)?;
    db::list_tasks()
}

#[tauri::command]
fn clear_completed_tasks() -> Result<TaskSummary, String> {
    db::clear_completed_tasks()?;
    db::list_tasks()
}

#[tauri::command]
async fn get_screen_time() -> Result<ScreenTimeSummary, String> {
    tauri::async_runtime::spawn_blocking(db::read_screentime)
        .await
        .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn clear_screen_time() -> Result<ScreenTimeSummary, String> {
    tauri::async_runtime::spawn_blocking(|| {
        db::clear_screentime()?;
        db::read_screentime()
    })
    .await
    .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn get_audio_output() -> Result<VolumeState, String> {
    tauri::async_runtime::spawn_blocking(volume::get_volume_state)
        .await
        .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn set_audio_volume(pct: u32) -> Result<VolumeState, String> {
    tauri::async_runtime::spawn_blocking(move || volume::set_volume(pct))
        .await
        .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn toggle_audio_mute() -> Result<VolumeState, String> {
    tauri::async_runtime::spawn_blocking(volume::toggle_mute)
        .await
        .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
async fn get_media() -> MediaStatus {
    tauri::async_runtime::spawn_blocking(media::get_media_status)
        .await
        .unwrap_or_else(|_| MediaStatus {
            available: false,
            title: "Tidak ada pemutar aktif".to_string(),
            artist: "MPRIS / playerctl".to_string(),
            status: "Stopped".to_string(),
            position_secs: 0,
            length_secs: 0,
            can_control: false,
            detail: "Gagal membaca status media".to_string(),
        })
}

#[tauri::command]
async fn control_media(action: String) -> Result<MediaStatus, String> {
    tauri::async_runtime::spawn_blocking(move || media::media_control(&action))
        .await
        .map_err(|e| format!("Task gagal: {e}"))?
}

#[tauri::command]
fn launch_lazyshot() -> Result<String, String> {
    for (bin, args) in [
        ("spectacle", vec!["-r"]),
        ("flameshot", vec!["gui"]),
        ("xfce4-screenshooter", vec!["-r"]),
    ] {
        match Command::new(bin).args(&args).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(format!("{bin} diluncurkan."));
            }
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(_) => continue,
        }
    }
    Err("Tidak ada alat tangkapan layar area yang ditemukan. Pasang spectacle, flameshot, atau xfce4-screenshooter.".to_string())
}

#[tauri::command]
fn get_clipboard_text() -> Result<String, String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| format!("Papan klip tidak tersedia: {e}"))?;
    clipboard
        .get_text()
        .map_err(|e| format!("Tidak ada teks di papan klip atau akses ditolak: {e}"))
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| format!("Papan klip tidak tersedia: {e}"))?;
    clipboard
        .set_text(text)
        .map_err(|e| format!("Gagal menyalin ke papan klip: {e}"))
}

fn probe_dependency(name: &str, bin: &str) -> DependencyStatus {
    match Command::new(bin).arg("--version").output() {
        Ok(output) => {
            let detail = if output.status.success() {
                let first_line = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(120)
                    .collect::<String>();
                if first_line.is_empty() {
                    "Terpasang".to_string()
                } else {
                    first_line
                }
            } else {
                "Terpasang".to_string()
            };
            DependencyStatus {
                name: name.to_string(),
                command: bin.to_string(),
                available: true,
                detail,
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => DependencyStatus {
            name: name.to_string(),
            command: bin.to_string(),
            available: false,
            detail: "Tidak ditemukan di PATH".to_string(),
        },
        Err(e) => DependencyStatus {
            name: name.to_string(),
            command: bin.to_string(),
            available: false,
            detail: format!("Tidak dapat dijalankan: {e}"),
        },
    }
}

#[tauri::command]
async fn check_dependencies() -> Vec<DependencyStatus> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut items = vec![
            probe_dependency("Audio PipeWire (wpctl)", "wpctl"),
            probe_dependency("Audio PulseAudio (pactl)", "pactl"),
            probe_dependency("Media MPRIS (playerctl)", "playerctl"),
            probe_dependency("Notifikasi (notify-send)", "notify-send"),
            probe_dependency("Tangkapan layar (spectacle)", "spectacle"),
            probe_dependency("Tangkapan layar (flameshot)", "flameshot"),
            probe_dependency("Tangkapan layar (xfce4-screenshooter)", "xfce4-screenshooter"),
            probe_dependency("Lacak jendela X11 (xprop)", "xprop"),
            probe_dependency("Deteksi idle D-Bus (gdbus)", "gdbus"),
            probe_dependency("Deteksi idle X11 (xprintidle)", "xprintidle"),
        ];
        match resolve_engine_bin() {
            Ok(path) => items.push(DependencyStatus {
                name: "Engine diagnostik (layzee-engine)".to_string(),
                command: "layzee-engine".to_string(),
                available: true,
                detail: path.display().to_string(),
            }),
            Err(error) => items.push(DependencyStatus {
                name: "Engine diagnostik (layzee-engine)".to_string(),
                command: "layzee-engine".to_string(),
                available: false,
                detail: error,
            }),
        }
        items
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
fn notify_user(title: String, body: String) -> Result<(), String> {
    let title = title.trim();
    let body = body.trim();
    if title.is_empty() {
        return Err("Judul notifikasi tidak boleh kosong.".to_string());
    }
    let output = Command::new("notify-send")
        .arg("--app-name=Layzee")
        .arg("--")
        .arg(title)
        .arg(body)
        .output()
        .map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                "notify-send tidak ditemukan. Pasang paket libnotify.".to_string()
            } else {
                format!("Gagal menjalankan notify-send: {e}")
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "notify-send gagal mengirim notifikasi.".to_string()
        } else {
            format!("notify-send: {stderr}")
        });
    }
    Ok(())
}

fn monitor_for_window(win: &tauri::WebviewWindow, prefer_cursor: bool) -> Option<tauri::Monitor> {
    if prefer_cursor {
        if let Ok(position) = win.cursor_position() {
            if let Ok(Some(monitor)) = win.monitor_from_point(position.x, position.y) {
                return Some(monitor);
            }
        }
    }
    win.current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())
}

fn position_notch(
    win: &tauri::WebviewWindow,
    logical_width: f64,
    prefer_cursor: bool,
) -> Result<(), String> {
    let Some(monitor) = monitor_for_window(win, prefer_cursor) else {
        return Ok(());
    };
    let scale = if monitor.scale_factor() > 0.0 {
        monitor.scale_factor()
    } else {
        1.0
    };
    let area = monitor.work_area();
    let physical_width = (logical_width * scale).round() as i32;
    let offset_x = ((area.size.width as i32 - physical_width) / 2).max(0);
    let top_margin = (8.0 * scale).round() as i32;
    let position = PhysicalPosition::new(area.position.x + offset_x, area.position.y + top_margin);
    win.set_position(position)
        .map_err(|e| format!("Gagal memindahkan jendela: {e}"))
}

fn recenter_window(win: &tauri::WebviewWindow, prefer_cursor: bool) -> Result<(), String> {
    let size = win
        .inner_size()
        .map_err(|e| format!("Gagal membaca ukuran jendela: {e}"))?;
    let scale = win
        .scale_factor()
        .map_err(|e| format!("Gagal membaca skala layar: {e}"))?;
    let logical_width = if scale > 0.0 {
        size.width as f64 / scale
    } else {
        size.width as f64
    };
    position_notch(win, logical_width, prefer_cursor)
}

#[tauri::command]
fn resize_notch(window: tauri::WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    if !width.is_finite() || !height.is_finite() {
        return Err("Ukuran jendela tidak valid.".to_string());
    }
    let width = width.clamp(180.0, 720.0);
    let height = height.clamp(36.0, 900.0);
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| format!("Gagal mengubah ukuran jendela: {e}"))?;
    position_notch(&window, width, false)
}

#[tauri::command]
fn recenter_notch(window: tauri::WebviewWindow) -> Result<(), String> {
    recenter_window(&window, true)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn show_main_window(app: &AppHandle, prefer_cursor: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Jendela utama tidak ditemukan.".to_string())?;
    window
        .show()
        .map_err(|e| format!("Gagal menampilkan jendela: {e}"))?;
    let _ = window.unminimize();
    recenter_window(&window, prefer_cursor)?;
    window
        .set_focus()
        .map_err(|e| format!("Gagal memfokuskan jendela: {e}"))?;
    Ok(())
}

fn main() {
    let initial_settings = load_settings();
    screentime::set_tracking_enabled(initial_settings.screen_tracking);
    if let Err(error) = db::init_db() {
        eprintln!("Layzee: gagal menyiapkan basis data: {error}");
    }
    screentime::start_tracker_thread();

    tauri::Builder::default()
        .manage(EngineHandle(Mutex::new(None)))
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = recenter_window(&window, false);
            }

            let show_item =
                MenuItem::with_id(app, "show", "Tampilkan Layzee", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray = TrayIconBuilder::new().menu(&menu).tooltip("Layzee");
            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            tray.on_menu_event(|app, event| match event.id.as_ref() {
                "show" => {
                    let _ = show_main_window(app, false);
                }
                "quit" => app.exit(0),
                _ => {}
            })
            .build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            ping_engine,
            test_engine_pipeline,
            list_audio_devices,
            list_tasks,
            create_task,
            toggle_task,
            delete_task,
            clear_completed_tasks,
            get_screen_time,
            clear_screen_time,
            get_audio_output,
            set_audio_volume,
            toggle_audio_mute,
            get_media,
            control_media,
            launch_lazyshot,
            get_clipboard_text,
            copy_to_clipboard,
            check_dependencies,
            notify_user,
            resize_notch,
            recenter_notch,
            quit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running Layzee Linux");
}
