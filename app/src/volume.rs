use serde::Serialize;
use std::io::ErrorKind;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct VolumeState {
    pub volume: u32,
    pub muted: bool,
}

enum CmdResult {
    Ok(String),
    NotFound,
    Err(String),
}

fn run_cmd(bin: &str, args: &[&str]) -> CmdResult {
    match Command::new(bin).args(args).output() {
        Ok(output) if output.status.success() => {
            CmdResult::Ok(String::from_utf8_lossy(&output.stdout).to_string())
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            CmdResult::Err(if stderr.is_empty() {
                format!("{bin} gagal. Pastikan server audio sedang berjalan.")
            } else {
                format!("{bin}: {stderr}")
            })
        }
        Err(e) if e.kind() == ErrorKind::NotFound => CmdResult::NotFound,
        Err(e) => CmdResult::Err(format!("Gagal menjalankan {bin}: {e}")),
    }
}

fn parse_volume(output: &str) -> Option<u32> {
    output.split_whitespace().find_map(|token| {
        token
            .strip_suffix('%')
            .and_then(|value| value.parse::<u32>().ok())
    })
}

fn parse_mute(output: &str) -> Option<bool> {
    for token in output.split_whitespace() {
        if token.eq_ignore_ascii_case("yes") {
            return Some(true);
        }
        if token.eq_ignore_ascii_case("no") {
            return Some(false);
        }
    }
    None
}

fn parse_wpctl_state(output: &str) -> Option<VolumeState> {
    let val = output
        .split_whitespace()
        .find_map(|token| token.parse::<f32>().ok())?;
    let volume = (val * 100.0).round().clamp(0.0, 100.0) as u32;
    let muted = output.contains("[MUTED]");
    Some(VolumeState { volume, muted })
}

fn get_wpctl_state() -> Result<VolumeState, String> {
    match run_cmd("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        CmdResult::Ok(out) => parse_wpctl_state(&out)
            .ok_or_else(|| "Format volume dari wpctl tidak dikenali.".to_string()),
        CmdResult::NotFound => {
            Err("pactl dan wpctl tidak ditemukan. Pasang PipeWire atau PulseAudio.".to_string())
        }
        CmdResult::Err(e) => Err(e),
    }
}

pub fn get_volume_state() -> Result<VolumeState, String> {
    match run_cmd("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]) {
        CmdResult::Ok(vol_out) => {
            let volume = parse_volume(&vol_out)
                .map(|v| v.min(100))
                .ok_or_else(|| "Format volume dari pactl tidak dikenali.".to_string())?;
            let mute_out = match run_cmd("pactl", &["get-sink-mute", "@DEFAULT_SINK@"]) {
                CmdResult::Ok(out) => out,
                CmdResult::NotFound => return get_wpctl_state(),
                CmdResult::Err(e) => return Err(e),
            };
            let muted = parse_mute(&mute_out)
                .ok_or_else(|| "Status bisu dari pactl tidak dikenali.".to_string())?;
            Ok(VolumeState { volume, muted })
        }
        CmdResult::NotFound => get_wpctl_state(),
        CmdResult::Err(e) => Err(e),
    }
}

pub fn set_volume(pct: u32) -> Result<VolumeState, String> {
    let clamped = pct.min(100);
    let pct_arg = format!("{clamped}%");
    match run_cmd("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pct_arg]) {
        CmdResult::Ok(_) => get_volume_state(),
        CmdResult::NotFound => {
            let level = format!("{:.2}", (clamped as f32) / 100.0);
            match run_cmd("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &level]) {
                CmdResult::Ok(_) => get_wpctl_state(),
                CmdResult::NotFound => Err(
                    "pactl dan wpctl tidak ditemukan. Pasang PipeWire atau PulseAudio.".to_string(),
                ),
                CmdResult::Err(e) => Err(e),
            }
        }
        CmdResult::Err(e) => Err(e),
    }
}

pub fn toggle_mute() -> Result<VolumeState, String> {
    match run_cmd("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]) {
        CmdResult::Ok(_) => get_volume_state(),
        CmdResult::NotFound => match run_cmd("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]) {
            CmdResult::Ok(_) => get_wpctl_state(),
            CmdResult::NotFound => {
                Err("pactl dan wpctl tidak ditemukan. Pasang PipeWire atau PulseAudio.".to_string())
            }
            CmdResult::Err(e) => Err(e),
        },
        CmdResult::Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_volume_and_mute() {
        assert_eq!(
            parse_volume("Volume: front-left: 32768 /  50% / -18.06 dB, front-right: 65536 / 100%"),
            Some(50)
        );
        assert_eq!(parse_mute("Mute: yes\n"), Some(true));
        assert_eq!(parse_mute("Mute: no\n"), Some(false));
        assert_eq!(parse_mute("Mute: unknown\n"), None);
        let wp = parse_wpctl_state("Volume: 0.65 [MUTED]\n").unwrap();
        assert_eq!(wp.volume, 65);
        assert!(wp.muted);
    }
}
