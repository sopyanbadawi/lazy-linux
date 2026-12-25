use crate::screentime::ScreenTimeSummary;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct TaskItem {
    pub id: i64,
    pub text: String,
    pub done: bool,
    pub due_time: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct TaskSummary {
    pub items: Vec<TaskItem>,
    pub open_count: i64,
    pub done_count: i64,
}

pub fn db_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("layzee").join("layzee.db");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("layzee")
            .join("layzee.db");
    }
    PathBuf::from("layzee.db")
}

fn secure_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn prepare_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder data: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
    }
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, String> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Gagal memeriksa skema basis data: {e}"))?;
    Ok(found.is_some())
}

fn migrate_legacy_notes(conn: &Connection) -> Result<(), String> {
    let migrated: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'notes_v2'", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| format!("Gagal membaca status migrasi: {e}"))?;
    if migrated.is_some() {
        return Ok(());
    }
    if table_exists(conn, "notes")? {
        let _ = conn.execute("ALTER TABLE notes ADD COLUMN done INTEGER NOT NULL DEFAULT 0", []);
        let _ = conn.execute("ALTER TABLE notes ADD COLUMN due_time TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute("ALTER TABLE notes ADD COLUMN lang TEXT", []);
        let _ = conn.execute("ALTER TABLE notes ADD COLUMN created_at TEXT", []);
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| format!("Gagal memulai migrasi: {e}"))?;
        tx.execute(
            "INSERT INTO tasks (text, done, due_time, created_at)
             SELECT TRIM(text), COALESCE(done, 0), COALESCE(due_time, ''),
                    COALESCE(created_at, datetime('now', 'localtime'))
             FROM notes
             WHERE TRIM(COALESCE(text, '')) <> ''
               AND COALESCE(lang, 'manual') = 'manual'",
            [],
        )
        .map_err(|e| format!("Gagal memigrasikan tugas lama: {e}"))?;
        tx.execute(
            "INSERT INTO meta (key, value) VALUES ('notes_v2', '1')
             ON CONFLICT(key) DO UPDATE SET value = '1'",
            [],
        )
        .map_err(|e| format!("Gagal menandai migrasi: {e}"))?;
        tx.commit()
            .map_err(|e| format!("Gagal menyelesaikan migrasi: {e}"))?;
    } else {
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('notes_v2', '1')
             ON CONFLICT(key) DO UPDATE SET value = '1'",
            [],
        )
        .map_err(|e| format!("Gagal menandai migrasi: {e}"))?;
    }
    Ok(())
}

pub fn init_db() -> Result<Connection, String> {
    let path = db_path();
    prepare_parent(&path)?;
    let conn = Connection::open(&path).map_err(|e| format!("Gagal membuka basis data: {e}"))?;
    secure_file(&path);
    conn.busy_timeout(Duration::from_millis(3000))
        .map_err(|e| format!("Gagal mengatur batas waktu basis data: {e}"))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS tasks (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             text TEXT NOT NULL,
             done INTEGER NOT NULL DEFAULT 0,
             due_time TEXT NOT NULL DEFAULT '',
             created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
         );
         CREATE TABLE IF NOT EXISTS transcriptions (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             text TEXT NOT NULL,
             lang TEXT NOT NULL DEFAULT '',
             duration_ms INTEGER NOT NULL DEFAULT 0,
             word_count INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
         );
         CREATE TABLE IF NOT EXISTS stats (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             word_count INTEGER NOT NULL,
             duration_ms INTEGER NOT NULL,
             created_at DATETIME DEFAULT CURRENT_TIMESTAMP
         );
         CREATE TABLE IF NOT EXISTS screentime (
             day TEXT NOT NULL,
             hour INTEGER NOT NULL,
             app TEXT NOT NULL,
             secs INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (day, hour, app)
         );
         CREATE TABLE IF NOT EXISTS meta (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
    )
    .map_err(|e| format!("Gagal menyiapkan basis data: {e}"))?;
    migrate_legacy_notes(&conn)?;
    Ok(conn)
}

pub fn valid_due_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    let digits = [
        bytes[0], bytes[1], bytes[3], bytes[4],
    ];
    if !digits.iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let hour = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let minute = (bytes[3] - b'0') * 10 + (bytes[4] - b'0');
    hour < 24 && minute < 60
}

pub fn add_task(text: &str, due_time: &str) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Tugas tidak boleh kosong.".to_string());
    }
    if text.chars().count() > 500 {
        return Err("Tugas terlalu panjang (maksimal 500 karakter).".to_string());
    }
    let due = due_time.trim();
    if !due.is_empty() && !valid_due_time(due) {
        return Err("Format waktu harus HH:MM.".to_string());
    }
    let conn = init_db()?;
    conn.execute(
        "INSERT INTO tasks (text, due_time) VALUES (?1, ?2)",
        params![text, due],
    )
    .map_err(|e| format!("Gagal menambah tugas: {e}"))?;
    Ok(())
}

pub fn list_tasks() -> Result<TaskSummary, String> {
    let conn = init_db()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, text, done, due_time, created_at
             FROM tasks
             ORDER BY done ASC,
                      CASE WHEN due_time = '' THEN 1 ELSE 0 END,
                      due_time ASC,
                      id DESC",
        )
        .map_err(|e| format!("Gagal membaca tugas: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(TaskItem {
                id: row.get(0)?,
                text: row.get(1)?,
                done: row.get::<_, i64>(2)? != 0,
                due_time: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|e| format!("Gagal membaca tugas: {e}"))?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(|e| format!("Gagal membaca baris tugas: {e}"))?);
    }
    let done_count = items.iter().filter(|item| item.done).count() as i64;
    let open_count = items.len() as i64 - done_count;
    Ok(TaskSummary {
        items,
        open_count,
        done_count,
    })
}

pub fn toggle_task(id: i64) -> Result<(), String> {
    let conn = init_db()?;
    let changed = conn
        .execute(
            "UPDATE tasks SET done = CASE WHEN done = 0 THEN 1 ELSE 0 END WHERE id = ?1",
            params![id],
        )
        .map_err(|e| format!("Gagal memperbarui tugas: {e}"))?;
    if changed == 0 {
        return Err("Tugas tidak ditemukan.".to_string());
    }
    Ok(())
}

pub fn delete_task(id: i64) -> Result<(), String> {
    let conn = init_db()?;
    let changed = conn
        .execute("DELETE FROM tasks WHERE id = ?1", params![id])
        .map_err(|e| format!("Gagal menghapus tugas: {e}"))?;
    if changed == 0 {
        return Err("Tugas tidak ditemukan.".to_string());
    }
    Ok(())
}

pub fn clear_completed_tasks() -> Result<usize, String> {
    let conn = init_db()?;
    conn.execute("DELETE FROM tasks WHERE done = 1", [])
        .map_err(|e| format!("Gagal membersihkan tugas selesai: {e}"))
}

pub fn add_screentime_tick(app: &str, secs: i64) -> Result<(), String> {
    let app = app.trim();
    if app.is_empty() {
        return Ok(());
    }
    let secs = secs.clamp(1, 60);
    let conn = init_db()?;
    conn.execute(
        "INSERT INTO screentime (day, hour, app, secs)
         VALUES (date('now', 'localtime'), CAST(strftime('%H', 'now', 'localtime') AS INTEGER), ?1, ?2)
         ON CONFLICT(day, hour, app) DO UPDATE SET secs = secs + excluded.secs",
        params![app, secs],
    )
    .map_err(|e| format!("Gagal menyimpan screen time: {e}"))?;
    Ok(())
}

pub fn read_screentime() -> Result<ScreenTimeSummary, String> {
    let conn = init_db()?;
    let today_secs: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(secs), 0) FROM screentime WHERE day = date('now', 'localtime')",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("Gagal membaca screen time: {e}"))?;

    let most_used: Option<(String, i64)> = conn
        .query_row(
            "SELECT app, SUM(secs) AS total
             FROM screentime
             WHERE day = date('now', 'localtime')
             GROUP BY app
             ORDER BY total DESC, app ASC
             LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("Gagal membaca aplikasi tersering: {e}"))?;
    let (most_used_app, most_used_secs) =
        most_used.unwrap_or_else(|| ("—".to_string(), 0));

    let total_7d: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(secs), 0)
             FROM screentime
             WHERE day >= date('now', 'localtime', '-6 days')
               AND day <= date('now', 'localtime')",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("Gagal membaca rata-rata 7 hari: {e}"))?;
    let avg_7d_secs = total_7d / 7;

    let peak_hour: Option<i64> = conn
        .query_row(
            "SELECT hour
             FROM screentime
             WHERE day = date('now', 'localtime')
             GROUP BY hour
             ORDER BY SUM(secs) DESC, hour ASC
             LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Gagal membaca jam tersibuk: {e}"))?;
    let peak_hour = match peak_hour {
        Some(hour) if (0..24).contains(&hour) => {
            format!("{hour:02}:00–{:02}:00", (hour + 1) % 24)
        }
        _ => "—".to_string(),
    };

    Ok(ScreenTimeSummary {
        today_secs,
        most_used_app,
        most_used_secs,
        avg_7d_secs,
        peak_hour,
    })
}

pub fn clear_screentime() -> Result<(), String> {
    let conn = init_db()?;
    conn.execute("DELETE FROM screentime", [])
        .map_err(|e| format!("Gagal menghapus data screen time: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_due_time() {
        assert!(valid_due_time("00:00"));
        assert!(valid_due_time("23:59"));
        assert!(!valid_due_time("24:00"));
        assert!(!valid_due_time("12:60"));
        assert!(!valid_due_time("9:00"));
        assert!(!valid_due_time("ab:cd"));
        assert!(!valid_due_time(""));
    }
}
