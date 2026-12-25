use cpal::traits::{DeviceTrait, HostTrait};

pub fn list_input_devices() -> Result<Vec<String>, String> {
    let host = cpal::default_host();
    let devices = host
        .input_devices()
        .map_err(|e| format!("Gagal membaca perangkat input: {e}"))?;
    let mut names = Vec::new();
    for device in devices {
        if let Ok(name) = device.name() {
            let name = name.trim().to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Ok(names)
}
