use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::core::{base_url, escape, log, VERSION};

pub const DIR: &str = "grp-integrity";
const MAX_FILE: u64 = 60 << 10;
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 5;
const POLL_SECS: u64 = 60;
const MAX_IMAGE: u64 = 40 << 20;
const MAX_CATALOG: u64 = 8 << 20;
const MAX_UPLOADS: usize = 4;
const PLACEHOLDERS: [&str; 9] =
    ["GAME", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMDATA", "LOCALAPPDATA", "APPDATA", "TEMP", "USERPROFILE", "WINDIR"];

pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration, before: Option<SystemTime>) {
    if name.is_empty() || token.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ONE_AT_A_TIME.lock();
        let mut sent_map = HashMap::new();
        send_pending(&game_dir, &name, &token, before, true, &mut sent_map, |d, n, t| send_and_upload(&game_dir, d, n, t));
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
                    send_pending(&dir_c, &name_c, &token_c, None, false, &mut sent_map, |d, n, t| {
                        send_and_upload(&dir_c, d, n, t)
                    });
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
            send_pending(&dir, &name, &token, None, true, &mut sent_map, |d, n, t| send_and_upload(&dir, d, n, t));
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
                log(&format!("integrity {}: {}", file, answer.lines().collect::<Vec<_>>().join("; ")));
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

fn send_and_upload(game_dir: &Path, data: &str, name: &str, token: &str) -> Result<String, String> {
    let answer = send_one(data, name, token)?;
    upload_soon(game_dir, data, &answer, name, token);
    Ok(answer)
}

#[cfg_attr(not(windows), allow(dead_code))]
mod upload {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
    pub(super) enum Part {
        Image,
        Catalog,
    }

    impl Part {
        pub(super) fn name(self) -> &'static str {
            match self {
                Part::Image => "image",
                Part::Catalog => "catalog",
            }
        }

        pub(super) fn cap(self) -> u64 {
            match self {
                Part::Image => MAX_IMAGE,
                Part::Catalog => MAX_CATALOG,
            }
        }
    }

    #[derive(Default)]
    pub(super) struct Uploads {
        pub(super) tried: HashSet<(String, Part)>,
        pub(super) sent: usize,
    }

    pub(super) fn upload_requests(answer: &str) -> Vec<(String, Part)> {
        answer
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                if w.next()? != "UPLOAD" {
                    return None;
                }
                let sha = w.next()?;
                let part = match w.next()? {
                    "image" => Part::Image,
                    "catalog" => Part::Catalog,
                    _ => return None,
                };
                if w.next().is_some() || sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                Some((sha.to_ascii_lowercase(), part))
            })
            .collect()
    }

    pub(super) fn expand(normalized: &str, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
        let s = normalized.trim();
        if s.contains("..") {
            return None;
        }
        let (key, rest) = if let Some(r) = s.strip_prefix('%') {
            let end = r.find('%')?;
            let key = r[..end].to_ascii_uppercase();
            if !PLACEHOLDERS.contains(&key.as_str()) {
                return None;
            }
            (key, &r[end + 1..])
        } else {
            let b = s.as_bytes();
            if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
                return None;
            }
            (s[..2].to_ascii_uppercase(), &s[2..])
        };
        if !rest.is_empty() && !rest.starts_with('\\') {
            return None;
        }
        let mut p = resolve(&key)?;
        for c in rest.split('\\').filter(|c| !c.is_empty()) {
            if c == "." || c.contains(['/', ':']) {
                return None;
            }
            if c.eq_ignore_ascii_case("%USERNAME%") {
                p.push(resolve("USERNAME")?);
                continue;
            }
            if c.contains('%') {
                return None;
            }
            p.push(c);
        }
        Some(p)
    }

    pub(super) fn module_file(module: &serde_json::Value, part: Part, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
        match part {
            Part::Image => {
                let name = module.get("name")?.as_str()?;
                if name.is_empty() || name == "." || name.contains("..") || name.contains(['\\', '/', ':']) {
                    return None;
                }
                Some(expand(module.get("folder")?.as_str()?, resolve)?.join(name))
            }
            Part::Catalog => expand(module.get("sig")?.get("catalog")?.as_str()?, resolve),
        }
    }

    pub(super) fn file_for_upload(report: &serde_json::Value, sha: &str, part: Part, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Result<Vec<u8>, &'static str> {
        let module = report
            .get("modules")
            .and_then(|m| m.as_array())
            .and_then(|m| m.iter().find(|e| e.get("sha256").and_then(|h| h.as_str()).is_some_and(|h| h.eq_ignore_ascii_case(sha))))
            .ok_or("not in report")?;
        let path = module_file(module, part, resolve).ok_or("no path")?;
        let meta = std::fs::metadata(&path).map_err(|_| "not found")?;
        if !meta.is_file() {
            return Err("not a file");
        }
        if meta.len() > part.cap() {
            return Err("too large");
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        std::fs::File::open(&path)
            .map_err(|_| "unreadable")?
            .take(part.cap() + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "unreadable")?;
        if bytes.len() as u64 > part.cap() {
            return Err("too large");
        }
        if part == Part::Image && hex::encode(Sha256::digest(&bytes)) != sha {
            return Err("hash differs");
        }
        Ok(bytes)
    }

    pub(super) fn upload_requested<U>(report: &str, answer: &str, resolve: &dyn Fn(&str) -> Option<PathBuf>, state: &mut Uploads, mut upload: U) -> Vec<String>
    where
        U: FnMut(&[u8], &str, Part) -> Result<String, String>,
    {
        let requests = upload_requests(answer);
        if requests.is_empty() {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(report) else { return Vec::new() };
        if v.get("wine").and_then(|w| w.as_bool()) == Some(true) {
            return Vec::new();
        }
        let mut outcomes = Vec::new();
        for (sha, part) in requests {
            if !state.tried.insert((sha.clone(), part)) {
                continue;
            }
            let outcome = if state.sent >= MAX_UPLOADS {
                "session limit".to_string()
            } else {
                match file_for_upload(&v, &sha, part, resolve) {
                    Err(why) => why.to_string(),
                    Ok(bytes) => {
                        state.sent += 1;
                        match upload(&bytes, &sha, part) {
                            Ok(a) => a,
                            Err(e) => format!("not sent: {}", e),
                        }
                    }
                }
            };
            outcomes.push(format!("integrity upload {} {}: {}", &sha[..12], part.name(), outcome.lines().next().unwrap_or("")));
        }
        outcomes
    }

    pub(super) fn upload_timeout(len: usize) -> Duration {
        Duration::from_secs(60 + (len as u64 >> 16))
    }

    #[cfg(windows)]
    pub(super) fn local_folder(game_dir: &Path, key: &str) -> Option<PathBuf> {
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        match key {
            "GAME" => Some(game_dir.to_path_buf()),
            "WINDIR" => var("WINDIR").or_else(|| var("SystemRoot")),
            "PROGRAMFILES" => var("ProgramW6432").or_else(|| var("ProgramFiles")),
            "PROGRAMFILES(X86)" => var("ProgramFiles(x86)"),
            "PROGRAMDATA" => var("ProgramData"),
            "LOCALAPPDATA" => var("LOCALAPPDATA"),
            "APPDATA" => var("APPDATA"),
            "TEMP" => var("TEMP").or_else(|| Some(std::env::temp_dir())),
            "USERPROFILE" => var("USERPROFILE"),
            "USERNAME" => var("USERNAME").filter(|n| n.components().count() == 1),
            d if d.len() == 2 && d.as_bytes()[0].is_ascii_alphabetic() && d.ends_with(':') => Some(PathBuf::from(format!("{}\\", d))),
            _ => None,
        }
    }

    #[cfg(windows)]
    pub(super) fn upload_soon(game_dir: &Path, report: &str, answer: &str, name: &str, token: &str) {
        if upload_requests(answer).is_empty() || crate::core::wine_version().is_some() {
            return;
        }
        let (game_dir, report, answer, name, token) =
            (game_dir.to_path_buf(), report.to_string(), answer.to_string(), name.to_string(), token.to_string());
        std::thread::spawn(move || {
            static STATE: std::sync::OnceLock<std::sync::Mutex<Uploads>> = std::sync::OnceLock::new();
            let Ok(mut state) = STATE.get_or_init(Default::default).lock() else { return };
            let resolve = |k: &str| local_folder(&game_dir, k);
            for line in upload_requested(&report, &answer, &resolve, &mut state, |b, s, p| send_file(b, s, p, &name, &token)) {
                log(&line);
            }
        });
    }

    #[cfg(not(windows))]
    pub(super) fn upload_soon(_game_dir: &Path, _report: &str, _answer: &str, _name: &str, _token: &str) {}

    #[cfg(windows)]
    pub(super) fn send_file(bytes: &[u8], sha: &str, part: Part, name: &str, token: &str) -> Result<String, String> {
        let url = format!(
            "{}/integrity/file?name={}&token={}&v={}&sha256={}&part={}",
            base_url(),
            escape(name),
            escape(token),
            VERSION,
            sha,
            part.name()
        );
        let resp = ureq::post(&url)
            .timeout(upload_timeout(bytes.len()))
            .set("Content-Type", "application/octet-stream")
            .send_bytes(bytes);
        let answer = match resp {
            Ok(r) => r.into_string().map_err(|e| e.to_string())?,
            Err(ureq::Error::Status(_, r)) => r.into_string().map_err(|e| e.to_string())?,
            Err(e) => return Err(e.to_string()),
        };
        Ok(answer.trim().to_string())
    }
}

use upload::*;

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

    fn sha_of(b: &[u8]) -> String {
        hex::encode(Sha256::digest(b))
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grp-integrity-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake(root: &Path) -> impl Fn(&str) -> Option<PathBuf> + '_ {
        move |k: &str| match k {
            "WINDIR" => Some(root.join("windows")),
            "GAME" => Some(root.join("game")),
            "C:" => Some(root.join("c")),
            "USERNAME" => Some(PathBuf::from("player")),
            _ => None,
        }
    }

    #[test]
    fn answers_without_upload_lines_ask_for_nothing() {
        assert!(upload_requests("OK").is_empty());
        assert!(upload_requests("OK known 3").is_empty());
        assert!(upload_requests("ERR off").is_empty());
    }

    #[test]
    fn upload_lines_are_parsed_and_malformed_ones_skipped() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let answer = format!(
            "OK\r\nUPLOAD {a} image\r\nUPLOAD {b} catalog\nUPLOAD abc image\nUPLOAD {a} manifest\nUPLOAD {a} image extra\nupload {a} image\nUPLOAD {}x image",
            "c".repeat(63)
        );
        assert_eq!(upload_requests(&answer), vec![(a.clone(), Part::Image), ("b".repeat(64), Part::Catalog)]);
    }

    #[test]
    fn placeholders_expand_through_the_resolver() {
        let root = PathBuf::from("/r");
        let r = fake(&root);
        assert_eq!(expand(r"%WINDIR%\system32\", &r), Some(root.join("windows").join("system32")));
        assert_eq!(expand(r"%windir%\syswow64\", &r), Some(root.join("windows").join("syswow64")));
        assert_eq!(expand(r"%GAME%\", &r), Some(root.join("game")));
        assert_eq!(expand(r"c:\tools\bin\", &r), Some(root.join("c").join("tools").join("bin")));
        assert_eq!(expand(r"%WINDIR%\system32\catroot\{f750e6c3}\ms.cat", &r), Some(root.join("windows/system32/catroot/{f750e6c3}/ms.cat")));
        assert_eq!(expand(r"%APPDATA%\x\", &r), None);
        assert_eq!(expand(r"%HOMEPATH%\x\", &r), None);
        assert_eq!(expand(r"%WINDIR%\..\x\", &r), None);
        assert_eq!(expand(r"%WINDIR%..\x\", &r), None);
        assert_eq!(expand(r"%WINDIR%system32\", &r), None);
        assert_eq!(expand(r"%WINDIR%\a/b\", &r), None);
        assert_eq!(expand(r"%WINDIR%\a:s\", &r), None);
        assert_eq!(expand(r"\\server\share\", &r), None);
        assert_eq!(expand(r"system32\", &r), None);
        assert_eq!(expand(r"d:\x\", &r), None);
        assert_eq!(expand(r"c:\games\%USERNAME%\tools\", &r), Some(root.join("c").join("games").join("player").join("tools")));
        assert_eq!(expand(r"c:\%USERPROFILE%\tools\", &r), None);
        assert_eq!(expand(r"c:\a%b\", &r), None);
    }

    #[test]
    fn a_matching_file_is_uploaded_and_one_whose_hash_differs_is_not() {
        let dir = scratch("upload");
        let sys = dir.join("windows").join("system32");
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::write(sys.join("mpoav.dll"), b"genuine").unwrap();
        std::fs::write(sys.join("tiptsf.dll"), b"swapped").unwrap();
        let good = sha_of(b"genuine");
        let claimed = sha_of(b"original");
        let report = serde_json::json!({"wine": false, "modules": [
            {"name": "mpoav.dll", "sha256": good, "folder": r"%WINDIR%\system32\"},
            {"name": "tiptsf.dll", "sha256": claimed, "folder": r"%WINDIR%\system32\"},
            {"name": "gone.dll", "sha256": "d".repeat(64), "folder": r"%WINDIR%\system32\"},
        ]})
        .to_string();
        let answer = format!("OK\nUPLOAD {} image\nUPLOAD {} image\nUPLOAD {} image\nUPLOAD {} image", good, claimed, "d".repeat(64), "e".repeat(64));
        let mut state = Uploads::default();
        let mut calls = Vec::new();
        let out = upload_requested(&report, &answer, &fake(&dir), &mut state, |b, s, p| {
            calls.push((b.to_vec(), s.to_string(), p));
            Ok("OK verified".into())
        });
        assert_eq!(calls, vec![(b"genuine".to_vec(), good.clone(), Part::Image)]);
        assert_eq!(
            out,
            vec![
                format!("integrity upload {} image: OK verified", &good[..12]),
                format!("integrity upload {} image: hash differs", &claimed[..12]),
                format!("integrity upload {} image: not found", "d".repeat(12)),
                format!("integrity upload {} image: not in report", "e".repeat(12)),
            ]
        );
        assert!(out.iter().all(|l| !l.contains(dir.to_str().unwrap()) && !l.contains("system32")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_catalog_is_sent_as_it_is() {
        let dir = scratch("catalog");
        let cat = dir.join("windows").join("system32").join("catroot").join("{f750e6c3}");
        std::fs::create_dir_all(&cat).unwrap();
        std::fs::write(cat.join("package.cat"), b"catalog bytes").unwrap();
        let sha = "f".repeat(64);
        let report = serde_json::json!({"modules": [
            {"name": "x.dll", "sha256": sha, "folder": r"%WINDIR%\system32\", "sig": {"kind": "catalog", "catalog": r"%WINDIR%\system32\catroot\{f750e6c3}\package.cat"}},
        ]})
        .to_string();
        let mut state = Uploads::default();
        let mut calls = Vec::new();
        let out = upload_requested(&report, &format!("OK\nUPLOAD {} catalog\nUPLOAD {} image", sha, sha), &fake(&dir), &mut state, |b, s, p| {
            calls.push((b.to_vec(), s.to_string(), p));
            Ok("OK stored".into())
        });
        assert_eq!(calls, vec![(b"catalog bytes".to_vec(), sha.clone(), Part::Catalog)]);
        assert_eq!(out[1], format!("integrity upload {} image: not found", &sha[..12]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_files_folders_and_bad_names_are_not_sent() {
        let dir = scratch("caps");
        let sys = dir.join("windows");
        std::fs::create_dir_all(sys.join("sub.dll")).unwrap();
        std::fs::File::create(sys.join("big.dll")).unwrap().set_len(MAX_IMAGE + 1).unwrap();
        std::fs::File::create(sys.join("edge.dll")).unwrap().set_len(MAX_IMAGE).unwrap();
        std::fs::File::create(sys.join("big.cat")).unwrap().set_len(MAX_CATALOG + 1).unwrap();
        let edge = sha_of(&vec![0u8; MAX_IMAGE as usize]);
        let h = |c: char| c.to_string().repeat(64);
        let report = serde_json::json!({"modules": [
            {"name": "big.dll", "sha256": h('1'), "folder": r"%WINDIR%\", "sig": {"catalog": r"%WINDIR%\big.cat"}},
            {"name": "sub.dll", "sha256": h('2'), "folder": r"%WINDIR%\"},
            {"name": r"..\big.dll", "sha256": h('3'), "folder": r"%WINDIR%\sub.dll\"},
            {"name": "edge.dll", "sha256": edge, "folder": r"%WINDIR%\"},
        ]})
        .to_string();
        let answer = format!("OK\nUPLOAD {} image\nUPLOAD {} catalog\nUPLOAD {} image\nUPLOAD {} image\nUPLOAD {} image", h('1'), h('1'), h('2'), h('3'), edge);
        let mut state = Uploads::default();
        let mut sent = Vec::new();
        let out = upload_requested(&report, &answer, &fake(&dir), &mut state, |b, s, _| {
            sent.push((b.len() as u64, s.to_string()));
            Ok("OK verified".into())
        });
        let tail: Vec<&str> = out.iter().map(|l| l.rsplit(": ").next().unwrap()).collect();
        assert_eq!(tail, vec!["too large", "too large", "not a file", "no path", "OK verified"]);
        assert_eq!(sent, vec![(MAX_IMAGE, edge)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn at_most_four_uploads_and_one_attempt_per_hash_and_part_in_a_session() {
        let dir = scratch("limit");
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let mut modules = Vec::new();
        let mut shas = Vec::new();
        for i in 0..6 {
            let body = format!("module {}", i);
            std::fs::write(game.join(format!("m{}.dll", i)), &body).unwrap();
            let sha = sha_of(body.as_bytes());
            modules.push(serde_json::json!({"name": format!("m{}.dll", i), "sha256": sha, "folder": r"%GAME%\"}));
            shas.push(sha);
        }
        let report = serde_json::json!({"modules": modules}).to_string();
        let ask = |s: &[String]| format!("OK\n{}", s.iter().map(|h| format!("UPLOAD {} image", h)).collect::<Vec<_>>().join("\n"));
        let mut state = Uploads::default();
        let mut calls = 0;
        let mut fail_first = true;
        let first = upload_requested(&report, &ask(&shas[..2]), &fake(&dir), &mut state, |_, _, _| {
            calls += 1;
            if std::mem::take(&mut fail_first) { Err("timed out".into()) } else { Ok("ERR slow".into()) }
        });
        assert!(first[0].ends_with("not sent: timed out"));
        assert!(first[1].ends_with("ERR slow"));
        let again = upload_requested(&report, &ask(&shas[..2]), &fake(&dir), &mut state, |_, _, _| {
            calls += 1;
            Ok("OK verified".into())
        });
        assert!(again.is_empty());
        let rest = upload_requested(&report, &ask(&shas), &fake(&dir), &mut state, |_, _, _| {
            calls += 1;
            Ok("OK verified".into())
        });
        assert_eq!(calls, 4);
        assert_eq!(rest.len(), 4);
        assert!(rest[2].ends_with("session limit") && rest[3].ends_with("session limit"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wine_report_uploads_nothing() {
        let dir = scratch("wine");
        std::fs::create_dir_all(dir.join("game")).unwrap();
        std::fs::write(dir.join("game").join("a.dll"), b"a").unwrap();
        let sha = sha_of(b"a");
        let report = serde_json::json!({"wine": true, "modules": [{"name": "a.dll", "sha256": sha, "folder": r"%GAME%\"}]}).to_string();
        let mut state = Uploads::default();
        let out = upload_requested(&report, &format!("OK\nUPLOAD {} image", sha), &fake(&dir), &mut state, |_, _, _| panic!("uploaded under wine"));
        assert!(out.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_upload_timeout_grows_with_the_file() {
        assert_eq!(upload_timeout(0), Duration::from_secs(60));
        assert_eq!(upload_timeout(MAX_IMAGE as usize), Duration::from_secs(60 + 640));
    }
}
