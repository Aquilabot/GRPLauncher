// Anonymous usage data, sent to the server (POST /telemetry) so bugs nobody reports show up: our version.dll writes
// what a run of the game measured (frame times, how held keys arrived, the system) to grp-telemetry/session-<unix>.json
// in the game folder; after the game exits, each finished file goes once, with what the launcher knows (its version,
// the DLL's hash, the system it runs on, DXVK and window settings), and is deleted. The server keeps it without the
// account's name (QuazalWV/Telemetry2016.cs). "Datos de uso anónimos" in the window (telemetry=0 in settings.txt) or
// GRP_NO_TELEMETRY turn it off: the DLL then writes nothing (Telemetry=0 in grp-client.ini) and what is left is deleted.
// It runs on a thread of its own: it never holds up the game, and what goes wrong only goes to launcher.log.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::{base_url, escape, log, settings, sha256_file, VERSION};

pub const DIR: &str = "grp-telemetry";
/// The server's cap on one report (Telemetry.MaxDataBytes), with room for what the launcher adds.
const MAX_FILE: u64 = 60 << 10;
/// Files older than this are deleted unsent (a launcher that was off for weeks).
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 5;

/// "Datos de uso anónimos": on unless the player turned it off.
pub fn on() -> bool {
    settings().get("telemetry").map_or(true, |v| v != "0") && std::env::var_os("GRP_NO_TELEMETRY").is_none()
}

/// Sends the finished reports on a thread of its own, after `delay`. Only files last written before `before` go (at a
/// sign-in, the game about to start writes a new one; after the game exits, all of them). `name` and `token` are
/// the session's.
pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration, before: Option<SystemTime>) {
    if name.is_empty() || token.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ONE_AT_A_TIME.lock();
        send_pending(&game_dir, &name, &token, before);
    });
}

/// The finished reports in the folder, oldest first: session-*.json last written before `before`.
fn pending(game_dir: &Path, before: Option<SystemTime>) -> Vec<(PathBuf, SystemTime)> {
    let Ok(rd) = std::fs::read_dir(game_dir.join(DIR)) else { return Vec::new() };
    let mut v: Vec<(PathBuf, SystemTime)> = rd
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("session-") && n.ends_with(".json")
        })
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .filter(|(_, m)| before.map_or(true, |b| *m < b))
        .collect();
    v.sort_by_key(|(_, m)| *m);
    v
}

fn send_pending(game_dir: &Path, name: &str, token: &str, before: Option<SystemTime>) {
    let todo = pending(game_dir, before);
    if todo.is_empty() {
        return;
    }
    if !on() {
        for (p, _) in &todo {
            let _ = std::fs::remove_file(p);
        }
        log(&format!("telemetry off: {} report(s) deleted unsent", todo.len()));
        return;
    }
    let extra = launcher_part(game_dir);
    let now = SystemTime::now();
    let mut sent = 0;
    for (p, modified) in todo {
        let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if now.duration_since(modified).map_or(false, |a| a > MAX_AGE) {
            let _ = std::fs::remove_file(&p);
            continue;
        }
        if sent == PER_PASS {
            break;
        }
        let data = match report(&p, &extra) {
            Some(d) => d,
            None => {
                log(&format!("telemetry {}: not a report, deleted", file));
                let _ = std::fs::remove_file(&p);
                continue;
            }
        };
        match send_one(&data, name, token) {
            Ok(answer) => {
                log(&format!("telemetry {}: {}", file, answer));
                let _ = std::fs::remove_file(&p);
                sent += 1;
            }
            Err(e) => {
                log(&format!("telemetry {} not sent, tried again later: {}", file, e));
                return;
            }
        }
    }
}

/// What the launcher adds to each report: its version, the DLL's hash, the system and the display settings.
fn launcher_part(game_dir: &Path) -> serde_json::Value {
    let s = settings();
    let dll = sha256_file(&game_dir.join("version.dll")).map(|h| h[..8].to_string()).unwrap_or_default();
    serde_json::json!({
        "version": VERSION,
        "dll": dll,
        "os": std::env::consts::OS,
        "linux_mode": cfg!(not(windows)),
        "dxvk": s.get("dxvk").map_or(true, |v| v != "0"),
        "windowed": s.get("windowed").map(|v| v == "1").unwrap_or(false),
        "resolution": s.get("resolution").cloned().unwrap_or_else(|| "auto".into()),
        "clientmods": s.get("clientmods").map_or(true, |v| v != "0"),
    })
}

/// The report as it goes: the DLL's JSON object with the launcher's part in "launcher". None when the file is not one.
fn report(p: &Path, extra: &serde_json::Value) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > MAX_FILE {
        return None;
    }
    let text = std::fs::read_to_string(p).ok()?;
    let mut v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.as_object_mut()?.insert("launcher".into(), extra.clone());
    Some(v.to_string())
}

fn send_one(data: &str, name: &str, token: &str) -> Result<String, String> {
    let form = format!("name={}&token={}&v={}&data={}", escape(name), escape(token), VERSION, escape(data));
    let resp = ureq::post(&format!("{}/telemetry", base_url()))
        .timeout(Duration::from_secs(30))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&form);
    let answer = match resp {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, r)) => r.into_string().map_err(|e| e.to_string())?,
        Err(e) => return Err(e.to_string()),
    };
    let answer = answer.trim().to_string();
    // for good: stored, or a report this server will never take (turned off there, or not valid)
    if answer.starts_with("OK") || ["ERR off", "ERR size", "ERR data", "ERR empty"].contains(&answer.as_str()) {
        return Ok(answer);
    }
    Err(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_session_files_are_pending_oldest_first() {
        let dir = std::env::temp_dir().join(format!("grp-telemetry-test-{}", std::process::id()));
        let t = dir.join(DIR);
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("session-1.json"), "{}").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(t.join("session-2.json"), "{}").unwrap();
        std::fs::write(t.join("session-3.json.tmp"), "{}").unwrap();
        std::fs::write(t.join("other.json"), "{}").unwrap();
        let all: Vec<String> = pending(&dir, None).iter().map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(all, vec!["session-1.json", "session-2.json"]);
        let cut = std::fs::metadata(t.join("session-2.json")).unwrap().modified().unwrap();
        assert_eq!(pending(&dir, Some(cut)).len(), 1);   // the one the starting game writes stays
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_report_carries_the_launchers_part_and_only_a_json_object_is_one() {
        let dir = std::env::temp_dir().join(format!("grp-telemetry-rep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("a.json");
        std::fs::write(&ok, r#"{"schema":1,"keys":{"Tab":{"flicker":3}}}"#).unwrap();
        let r = report(&ok, &serde_json::json!({"os": "linux"})).unwrap();
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(v["keys"]["Tab"]["flicker"], 3);
        assert_eq!(v["launcher"]["os"], "linux");
        let bad = dir.join("b.json");
        std::fs::write(&bad, "[1,2]").unwrap();
        assert!(report(&bad, &serde_json::json!({})).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
