use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::{base_url, escape, log, settings, sha256_file, VERSION};

pub const DIR: &str = "grp-telemetry";
const MAX_FILE: u64 = 60 << 10;
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 5;

pub fn on() -> bool {
    settings().get("telemetry").map_or(true, |v| v != "0") && std::env::var_os("GRP_NO_TELEMETRY").is_none()
}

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
        assert_eq!(pending(&dir, Some(cut)).len(), 1);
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
