use layzee_engine::{process_line, EngineState, Response};
use std::io::{self, BufRead, Write};

fn main() {
    let mut state = EngineState::default();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    // Match Windows layzee-engine-cpu.exe startup readiness message
    let ready = serde_json::to_string(&Response::ok_backend(&state.backend)).unwrap();
    let _ = writeln!(out, "{ready}");
    let _ = out.flush();

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(raw) = line else { break };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = process_line(trimmed, &mut state);
        let serialized = serde_json::to_string(&resp).unwrap();
        let _ = writeln!(out, "{serialized}");
        let _ = out.flush();
    }
}
