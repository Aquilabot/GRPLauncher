// The game's crash reports, sent to the server (POST /crash) so a player whose game closed does not have to be asked
// for them. When the game crashes its crash reporter writes BloombergReports/Exception_<address>_<date>__report.breport
// in the game folder, often with a minidump next to it (Exception_<address>_<date>__.dmp or .dmp.gz); an
// Exception_*.txt in the game folder itself is taken too. Each one goes once, with the tail of grp-client.log (our
// version.dll's log) and the first 8 hex of that DLL's sha256; crash-sent.txt in data_dir lists what went.
// It all runs on a thread of its own after a sign-in and after the game exits: it never holds up the game, and what
// goes wrong only goes to launcher.log. A report the server could not take for now (too many this hour, network) is
// tried again on the next pass.
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::{base_url, data_dir, log, sha256_file, VERSION};

const SENT: &str = "crash-sent.txt";
/// The server's cap on the report and on the minidump, each (CrashReports.MaxFileBytes).
const MAX_FILE: u64 = 2 << 20;
const MAX_LOG: usize = 256 << 10;
const LOG_LINES: usize = 200;
/// Reports older than this are left alone (a first run does not send a backlog of weeks).
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
/// At most this many in one pass, newest first (the server takes a few an hour per account).
const PER_PASS: usize = 3;

/// Sends the reports not sent yet, on a thread of its own, after `delay`. `name` and `token` are the session's.
pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration) {
    // off with crashreports=0 in settings.txt (no switch in the window) or GRP_NO_CRASH_REPORTS set
    let off = crate::core::settings().get("crashreports").map(String::as_str) == Some("0") || std::env::var_os("GRP_NO_CRASH_REPORTS").is_some();
    if name.is_empty() || token.is_empty() || off {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ONE_AT_A_TIME.lock();
        send_pending(&game_dir, &name, &token);
    });
}

fn send_pending(game_dir: &Path, name: &str, token: &str) {
    let sent = read_sent();
    let todo = pending(game_dir, &sent, SystemTime::now());
    if todo.is_empty() {
        return;
    }
    let dll = dll_hash(game_dir);
    for r in todo.into_iter().take(PER_PASS) {
        let file = file_name(&r.report);
        match send_one(game_dir, &r, name, token, &dll) {
            Ok(answer) => {
                log(&format!("crash report {}: {}", file, answer));
                mark_sent(&file);
            }
            Err(e) => {
                log(&format!("crash report {} not sent, tried again later: {}", file, e));
                return;
            }
        }
    }
}

struct Report {
    report: PathBuf,
    dump: Option<PathBuf>,
    modified: SystemTime,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_report(name: &str, in_bloomberg: bool) -> bool {
    name.starts_with("Exception_") && if in_bloomberg { name.ends_with(".breport") } else { name.ends_with(".txt") }
}

/// The minidump next to a report: Exception_X__report.breport goes with Exception_X__.dmp.gz or Exception_X__.dmp,
/// Exception_X.txt with Exception_X.dmp.gz or .dmp.
fn dump_for(report: &Path) -> Option<PathBuf> {
    let name = file_name(report);
    let stem = name.strip_suffix("report.breport").or_else(|| name.strip_suffix(".txt"))?;
    ["dmp.gz", "dmp"].iter().map(|ext| report.with_file_name(format!("{}.{}", stem, ext))).find(|p| p.is_file())
}

/// The reports not in `sent` and younger than MAX_AGE, newest first.
fn pending(game_dir: &Path, sent: &[String], now: SystemTime) -> Vec<Report> {
    let mut out = Vec::new();
    for (dir, bloomberg) in [(game_dir.join("BloombergReports"), true), (game_dir.to_path_buf(), false)] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !is_report(&name, bloomberg) || sent.iter().any(|s| *s == name) {
                continue;
            }
            let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
            if now.duration_since(modified).map(|age| age > MAX_AGE).unwrap_or(false) {
                continue;
            }
            let report = e.path();
            out.push(Report { dump: dump_for(&report), report, modified });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

fn sent_file() -> PathBuf {
    data_dir().join(SENT)
}

fn read_sent() -> Vec<String> {
    std::fs::read_to_string(sent_file()).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Adds the name to crash-sent.txt, keeping the newest 500.
fn mark_sent(name: &str) {
    let mut all = read_sent();
    all.push(name.to_string());
    let keep = all.len().saturating_sub(500);
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(sent_file(), all[keep..].iter().map(|l| format!("{}\n", l)).collect::<String>());
}

/// The first 8 hex of version.dll's sha256 ("" without one).
fn dll_hash(game_dir: &Path) -> String {
    sha256_file(&game_dir.join("version.dll")).map(|h| h[..8].to_string()).unwrap_or_default()
}

/// The last LOG_LINES lines of the client log that was being written when the report was: grp-client.log, or
/// grp-client.prev.log when a later start of the game has rotated it (whichever was last written closer to the report).
fn log_tail(game_dir: &Path, at: SystemTime) -> Vec<u8> {
    let distance = |p: &Path| {
        let m = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
        Some(m.duration_since(at).or_else(|_| at.duration_since(m)).map(|d| d.as_secs()).unwrap_or(0))
    };
    let best = ["grp-client.log", "grp-client.prev.log"]
        .iter()
        .map(|n| game_dir.join(n))
        .filter_map(|p| distance(&p).map(|d| (d, p)))
        .min_by_key(|(d, _)| *d);
    let Some((_, file)) = best else { return Vec::new() };
    let Ok(mut f) = std::fs::File::open(&file) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(MAX_LOG as u64);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    let _ = f.take(MAX_LOG as u64).read_to_end(&mut buf);
    tail_lines(&buf, LOG_LINES).to_vec()
}

fn tail_lines(buf: &[u8], lines: usize) -> &[u8] {
    let body = buf.strip_suffix(b"\n").unwrap_or(buf);
    let mut seen = 0;
    for (i, b) in body.iter().enumerate().rev() {
        if *b == b'\n' {
            seen += 1;
            if seen == lines {
                return &buf[i + 1..];
            }
        }
    }
    buf
}

/// URL-safe base64 without padding: goes in a form field as it is.
fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..c.len() + 1 {
            s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

/// Ok with the server's answer when the report is done with (stored, or refused for good: too big, a name the server
/// does not take); Err when it should be tried again later.
fn send_one(game_dir: &Path, r: &Report, name: &str, token: &str, dll: &str) -> Result<String, String> {
    let file = file_name(&r.report);
    let size = std::fs::metadata(&r.report).map(|m| m.len()).map_err(|e| e.to_string())?;
    if size > MAX_FILE {
        return Ok(format!("not sent, {} bytes is over the server's cap", size));
    }
    let report = std::fs::read(&r.report).map_err(|e| e.to_string())?;
    let mut form = format!(
        "name={}&token={}&file={}&report={}&v={}",
        crate::core::escape(name),
        crate::core::escape(token),
        crate::core::escape(&file),
        b64(&report),
        VERSION
    );
    if !dll.is_empty() {
        form.push_str(&format!("&dll={}", dll));
    }
    if let Some(dump) = &r.dump {
        match std::fs::metadata(dump).map(|m| m.len()) {
            Ok(n) if n <= MAX_FILE => {
                if let Ok(bytes) = std::fs::read(dump) {
                    form.push_str(&format!("&dumpfile={}&dump={}", crate::core::escape(&file_name(dump)), b64(&bytes)));
                }
            }
            Ok(n) => log(&format!("crash report {}: minidump left out ({} bytes)", file, n)),
            Err(_) => {}
        }
    }
    let tail = log_tail(game_dir, r.modified);
    if !tail.is_empty() {
        form.push_str(&format!("&log={}", b64(&tail)));
    }
    let resp = ureq::post(&format!("{}/crash", base_url()))
        .timeout(Duration::from_secs(120))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&form);
    let answer = match resp {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, r)) => r.into_string().map_err(|e| e.to_string())?,
        Err(e) => return Err(e.to_string()),
    };
    let answer = answer.trim().to_string();
    // for good: stored, or a report this server will never take as it is
    if answer.starts_with("OK") || ["ERR name", "ERR size", "ERR data", "ERR empty"].contains(&answer.as_str()) {
        return Ok(answer);
    }
    Err(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_url_safe_and_unpadded() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg");
        assert_eq!(b64(b"fo"), "Zm8");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(&[0xfb, 0xff, 0xbf]), "-_-_");
    }

    #[test]
    fn the_tail_is_the_last_lines() {
        assert_eq!(tail_lines(b"a\nb\nc\n", 2), b"b\nc\n");
        assert_eq!(tail_lines(b"a\nb\nc", 2), b"b\nc");
        assert_eq!(tail_lines(b"a\nb\n", 5), b"a\nb\n");
    }

    #[test]
    fn crash_reports_and_their_dumps_are_found_and_the_sent_ones_left() {
        let dir = std::env::temp_dir().join(format!("grp-crash-test-{}", std::process::id()));
        let bb = dir.join("BloombergReports");
        std::fs::create_dir_all(&bb).unwrap();
        let a = "Exception_0x50fe8a5_2026_11_29_12h19m19s__report.breport";
        let b = "Exception_0x50fe8a5_2026_11_28_10h00m00s__report.breport";
        for f in [a, b, "Exception_0x50fe8a5_2026_11_29_12h19m19s__.dmp.gz", "Stats_0x65db2199_2026_11_26_22h09m40s__report.breport"] {
            std::fs::write(bb.join(f), b"x").unwrap();
        }
        std::fs::write(dir.join("Exception_2026_11_29.txt"), b"x").unwrap();
        std::fs::write(dir.join("grp-client.log"), b"x").unwrap();
        let found = pending(&dir, &[b.to_string()], SystemTime::now());
        let names: Vec<String> = found.iter().map(|r| file_name(&r.report)).collect();
        assert_eq!(names.len(), 2, "{:?}", names);
        assert!(names.contains(&a.to_string()) && names.contains(&"Exception_2026_11_29.txt".to_string()));
        let ra = found.iter().find(|r| file_name(&r.report) == a).unwrap();
        assert_eq!(ra.dump.as_deref().map(file_name).as_deref(), Some("Exception_0x50fe8a5_2026_11_29_12h19m19s__.dmp.gz"));
        // a month on, nothing is that new
        assert!(pending(&dir, &[], SystemTime::now() + Duration::from_secs(30 * 86400)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
