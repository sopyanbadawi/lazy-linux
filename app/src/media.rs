use serde::Serialize;
use std::io::ErrorKind;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct MediaStatus {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub status: String,
}

fn unavailable(title: &str, artist: &str, status: &str) -> MediaStatus {
    MediaStatus {
        available: false,
        title: title.to_string(),
        artist: artist.to_string(),
        status: status.to_string(),
    }
}

fn parse_metadata(text: &str) -> Option<MediaStatus> {
    let mut parts = text.trim().splitn(3, '\u{1f}');
    let status = parts.next()?.trim();
    let title = parts.next()?.trim();
    let artist = parts.next()?.trim();
    if status.is_empty() {
        return None;
    }
    Some(MediaStatus {
        available: true,
        status: status.to_string(),
        title: if title.is_empty() {
            "Judul tidak diketahui".to_string()
        } else {
            title.to_string()
        },
        artist: if artist.is_empty() {
            "Artis tidak diketahui".to_string()
        } else {
            artist.to_string()
        },
    })
}

pub fn get_media_status() -> MediaStatus {
    let output = match Command::new("playerctl")
        .args([
            "metadata",
            "--format",
            "{{status}}\u{1f}{{title}}\u{1f}{{artist}}",
        ])
        .output()
    {
        Ok(output) => output,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return unavailable(
                "playerctl belum terpasang",
                "Pasang playerctl untuk kontrol media MPRIS",
                "Tidak tersedia",
            )
        }
        Err(e) => {
            let detail = format!("Gagal menjalankan playerctl: {e}");
            return unavailable("Media tidak tersedia", &detail, "Galat");
        }
    };
    if !output.status.success() {
        return unavailable(
            "Tidak ada pemutar aktif",
            "Buka pemutar yang mendukung MPRIS",
            "Berhenti",
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_metadata(&text).unwrap_or_else(|| {
        unavailable(
            "Metadata tidak dikenali",
            "Format keluaran playerctl tidak didukung",
            "Galat",
        )
    })
}

pub fn media_control(action: &str) -> Result<MediaStatus, String> {
    let command = match action {
        "play-pause" | "next" | "previous" => action,
        _ => return Err("Aksi media tidak didukung.".to_string()),
    };
    let output = Command::new("playerctl").arg(command).output().map_err(|e| {
        if e.kind() == ErrorKind::NotFound {
            "playerctl tidak ditemukan. Pasang playerctl terlebih dahulu.".to_string()
        } else {
            format!("Gagal menjalankan playerctl: {e}")
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Tidak ada pemutar MPRIS yang dapat dikontrol.".to_string()
        } else {
            format!("playerctl: {stderr}")
        });
    }
    Ok(get_media_status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_parser_keeps_separator_in_titles() {
        let parsed = parse_metadata("Playing\u{1f}A | B\u{1f}Artist").unwrap();
        assert_eq!(parsed.status, "Playing");
        assert_eq!(parsed.title, "A | B");
        assert_eq!(parsed.artist, "Artist");
        assert!(parse_metadata("").is_none());
        assert!(parse_metadata("Playing\u{1f}only-two").is_none());
    }
}
