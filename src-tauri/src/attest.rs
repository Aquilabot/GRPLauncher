use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::core::{base_url, escape, log, VERSION};

const FIRST_AFTER: u64 = 45;
const EVERY: u64 = 600;
const AFTER_FAILURE: u64 = 60;
const ANSWER_WAIT: u64 = 30;

pub struct Attester {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Attester {
    pub fn start(game_dir: PathBuf, name: String, token: String) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let handle = if name.is_empty() || token.is_empty() {
            None
        } else {
            let stop_c = Arc::clone(&stop);
            let challenge = format!("op=challenge&gpu={}", crate::machine::gpu_vendor());
            Some(std::thread::spawn(move || {
                let mut wait = FIRST_AFTER;
                while sleep_unless_stopped(&stop_c, wait) {
                    wait = match round(&game_dir, &stop_c, &challenge, |form| post(&name, &token, form)) {
                        Ok(answer) => {
                            log(&format!("attest: {}", answer));
                            EVERY
                        }
                        Err(e) => {
                            log(&format!("attest: {}", e));
                            AFTER_FAILURE
                        }
                    };
                }
            }))
        };
        Self { stop, handle }
    }

    pub fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn sleep_unless_stopped(stop: &AtomicBool, secs: u64) -> bool {
    for _ in 0..secs * 4 {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    !stop.load(Ordering::Relaxed)
}

fn post(name: &str, token: &str, form: &str) -> Result<String, String> {
    let body = format!("name={}&token={}&v={}&{}", escape(name), escape(token), VERSION, form);
    let resp = ureq::post(&format!("{}/integrity", base_url()))
        .timeout(Duration::from_secs(30))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body);
    match resp {
        Ok(r) => r.into_string().map(|s| s.trim().to_string()).map_err(|e| e.to_string()),
        Err(ureq::Error::Status(_, r)) => r.into_string().map(|s| s.trim().to_string()).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

fn round<F>(game_dir: &Path, stop: &AtomicBool, challenge: &str, mut send: F) -> Result<String, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    let challenge = send(challenge)?;
    let Some(rest) = challenge.strip_prefix("OK ") else { return Ok(challenge) };
    let dir = game_dir.join(crate::integrity::DIR);
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join("attest.out");
    let _ = std::fs::remove_file(&out);
    std::fs::write(dir.join("attest.in"), format!("{}\n", rest)).map_err(|e| format!("challenge not written: {}", e))?;
    let id = rest.split(' ').next().unwrap_or("");
    for _ in 0..ANSWER_WAIT * 4 {
        if stop.load(Ordering::Relaxed) {
            return Err("game closed before the answer".into());
        }
        if let Ok(text) = std::fs::read_to_string(&out) {
            let f: Vec<&str> = text.split_whitespace().collect();
            if f.len() >= 4 && f[0] == id {
                let _ = std::fs::remove_file(&out);
                return send(&format!("op=answer&id={}&base={}&dll={}&digest={}", escape(f[0]), escape(f[1]), escape(f[2]), escape(f[3])));
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = std::fs::remove_file(dir.join("attest.in"));
    Err("the game gave no answer".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("grp-attest-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(crate::integrity::DIR)).unwrap();
        d
    }

    #[test]
    fn hands_the_challenge_to_the_game_and_sends_back_its_answer() {
        let dir = temp("round");
        let t = dir.join(crate::integrity::DIR);
        let stop = AtomicBool::new(false);
        let t2 = t.clone();
        let game = std::thread::spawn(move || {
            for _ in 0..40 {
                if let Ok(c) = std::fs::read_to_string(t2.join("attest.in")) {
                    let _ = std::fs::remove_file(t2.join("attest.in"));
                    let id = c.split(' ').next().unwrap().to_string();
                    std::fs::write(t2.join("attest.out"), format!("{} 6a2f0000 {} {} 66\n", id, "a".repeat(64), "b".repeat(64))).unwrap();
                    return c;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            String::new()
        });
        let mut forms = Vec::new();
        let r = round(&dir, &stop, "op=challenge&gpu=amd", |form| {
            forms.push(form.to_string());
            Ok(if form == "op=challenge&gpu=amd" { "OK 1a2b3c4d 00112233445566778899aabbccddeeff e:1:4096 d:2:4096".into() } else { "OK".into() })
        });
        assert_eq!(r, Ok("OK".to_string()));
        assert_eq!(game.join().unwrap().trim(), "1a2b3c4d 00112233445566778899aabbccddeeff e:1:4096 d:2:4096");
        assert_eq!(forms[1], format!("op=answer&id=1a2b3c4d&base=6a2f0000&dll={}&digest={}", "a".repeat(64), "b".repeat(64)));
        assert!(!t.join("attest.out").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_answer_to_another_challenge_is_ignored_and_a_refusal_ends_the_round() {
        let dir = temp("other");
        let t = dir.join(crate::integrity::DIR);
        std::fs::write(t.join("attest.out"), "old 1 2 3\n").unwrap();
        let stop = AtomicBool::new(true);
        let r = round(&dir, &stop, "op=challenge", |_| Ok("OK newid 00112233445566778899aabbccddeeff e:1:4096".into()));
        assert_eq!(r, Err("game closed before the answer".to_string()));
        let r = round(&dir, &stop, "op=challenge", |_| Ok("ERR off".into()));
        assert_eq!(r, Ok("ERR off".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
