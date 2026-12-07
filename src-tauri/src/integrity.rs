use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::core::{base_url, escape, log, VERSION};

pub const DIR: &str = "grp-integrity";
const MAX_FILE: u64 = 60 << 10;
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 5;
const POLL_SECS: u64 = 60;

pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration, before: Option<SystemTime>) {
    if name.is_empty() || token.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ONE_AT_A_TIME.lock();
        let mut sent_map = HashMap::new();
        send_pending(&game_dir, &name, &token, before, true, &mut sent_map, send_one);
    });
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<HashMap<PathBuf, String>>>,
    game_dir: PathBuf,
    name: String,
    token: String,
}

impl Watcher {
    pub fn start(game_dir: PathBuf, name: String, token: String) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let handle = if name.is_empty() || token.is_empty() {
            None
        } else {
            let stop_c = Arc::clone(&stop);
            let dir_c = game_dir.clone();
            let name_c = name.clone();
            let token_c = token.clone();
            Some(std::thread::spawn(move || {
                let mut sent_map = HashMap::new();
                let mut waited = 0u64;
                while !stop_c.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                    waited += 1;
                    if waited < POLL_SECS {
                        continue;
                    }
                    waited = 0;
                    if stop_c.load(Ordering::Relaxed) {
                        break;
                    }
                    send_pending(&dir_c, &name_c, &token_c, None, false, &mut sent_map, send_one);
                }
                sent_map
            }))
        };
        Self { stop, handle, game_dir, name, token }
    }

    pub fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let mut sent_map = self.handle.take().and_then(|h| h.join().ok()).unwrap_or_default();
        if self.name.is_empty() || self.token.is_empty() {
            return;
        }
        let dir = self.game_dir;
        let name = self.name;
        let token = self.token;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            send_pending(&dir, &name, &token, None, true, &mut sent_map, send_one);
        });
    }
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

fn report(p: &Path) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > MAX_FILE {
        return None;
    }
    let text = std::fs::read_to_string(p).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    if !v.is_object() {
        return None;
    }
    Some(v.to_string())
}

fn send_pending<F>(
    game_dir: &Path,
    name: &str,
    token: &str,
    before: Option<SystemTime>,
    delete_done: bool,
    last_sent: &mut HashMap<PathBuf, String>,
    mut sender: F,
) where
    F: FnMut(&str, &str, &str) -> Result<String, String>,
{
    let todo = pending(game_dir, before);
    if todo.is_empty() {
        return;
    }
    let now = SystemTime::now();
    let mut sent = 0;
    for (p, modified) in todo {
        let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if delete_done && now.duration_since(modified).map_or(false, |a| a > MAX_AGE) {
            let _ = std::fs::remove_file(&p);
            continue;
        }
        if sent == PER_PASS {
            break;
        }
        let data = match report(&p) {
            Some(d) => d,
            None => {
                if delete_done {
                    log(&format!("integrity {}: not a report, deleted", file));
                    let _ = std::fs::remove_file(&p);
                }
                continue;
            }
        };
        if last_sent.get(&p).map(|prev| prev == &data).unwrap_or(false) {
            if delete_done {
                let _ = std::fs::remove_file(&p);
            }
            continue;
        }
        match sender(&data, name, token) {
            Ok(answer) => {
                log(&format!("integrity {}: {}", file, answer));
                last_sent.insert(p.clone(), data);
                if delete_done {
                    let _ = std::fs::remove_file(&p);
                }
                sent += 1;
            }
            Err(e) => {
                log(&format!("integrity {} not sent, tried again later: {}", file, e));
                return;
            }
        }
    }
}

fn send_one(data: &str, name: &str, token: &str) -> Result<String, String> {
    let form = format!("name={}&token={}&v={}&data={}", escape(name), escape(token), VERSION, escape(data));
    let resp = ureq::post(&format!("{}/integrity", base_url()))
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
    fn only_session_files_are_pending_oldest_first() {
        let dir = std::env::temp_dir().join(format!("grp-integrity-test-{}", std::process::id()));
        let t = dir.join(DIR);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("session-1.json"), "{}").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(t.join("session-2.json"), "{}").unwrap();
        std::fs::write(t.join("session-3.json.tmp"), "{}").unwrap();
        std::fs::write(t.join("other.json"), "{}").unwrap();
        let all: Vec<String> = pending(&dir, None)
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(all, vec!["session-1.json", "session-2.json"]);
        let cut = std::fs::metadata(t.join("session-2.json")).unwrap().modified().unwrap();
        assert_eq!(pending(&dir, Some(cut)).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sends_only_when_changed_and_deletes_only_when_requested() {
        let dir = std::env::temp_dir().join(format!("grp-integrity-send-{}", std::process::id()));
        let t = dir.join(DIR);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&t).unwrap();
        let f = t.join("session-100.json");
        std::fs::write(&f, r#"{"schema":1,"modules":[]}"#).unwrap();

        let mut sent_map = HashMap::new();
        let mut calls = Vec::new();
        send_pending(&dir, "tester", "tok", None, false, &mut sent_map, |data, n, tok| {
            calls.push((data.to_string(), n.to_string(), tok.to_string()));
            Ok("OK".into())
        });
        assert_eq!(calls.len(), 1);
        assert!(f.exists());

        send_pending(&dir, "tester", "tok", None, false, &mut sent_map, |data, n, tok| {
            calls.push((data.to_string(), n.to_string(), tok.to_string()));
            Ok("OK".into())
        });
        assert_eq!(calls.len(), 1);
        assert!(f.exists());

        std::fs::write(&f, r#"{"schema":1,"modules":[{"name":"a.dll"}]}"#).unwrap();
        send_pending(&dir, "tester", "tok", None, true, &mut sent_map, |data, n, tok| {
            calls.push((data.to_string(), n.to_string(), tok.to_string()));
            Ok("OK".into())
        });
        assert_eq!(calls.len(), 2);
        assert!(!f.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_object_or_oversized_files() {
        let dir = std::env::temp_dir().join(format!("grp-integrity-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let arr = dir.join("a.json");
        std::fs::write(&arr, "[1,2]").unwrap();
        assert!(report(&arr).is_none());
        let big = dir.join("b.json");
        std::fs::write(&big, format!("{{\"x\":\"{}\"}}", "a".repeat((MAX_FILE as usize) + 10))).unwrap();
        assert!(report(&big).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
