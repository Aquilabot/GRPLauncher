use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::{base_url, data_dir, log, sha256_file, VERSION};

const SENT: &str = "crash-sent.txt";
const MAX_FILE: u64 = 2 << 20;
const MAX_LOG: usize = 256 << 10;
const LOG_LINES: usize = 200;
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 3;

pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration) {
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

const VRAM_MARK: &[u8] = b"Out of video memory";
const VRAM_MIN: usize = 3;

pub fn video_memory_failure(game_dir: &Path, since: SystemTime) -> bool {
    let Ok(entries) = std::fs::read_dir(game_dir.join("BloombergReports")) else { return false };
    entries.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let fresh = e.metadata().and_then(|m| m.modified()).map(|m| m >= since).unwrap_or(false);
        is_report(&name, true) && fresh && std::fs::read(e.path()).map(|b| count_marks(&b) >= VRAM_MIN).unwrap_or(false)
    })
}

fn count_marks(buf: &[u8]) -> usize {
    buf.windows(VRAM_MARK.len()).filter(|w| *w == VRAM_MARK).count()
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

fn dump_for(report: &Path) -> Option<PathBuf> {
    let name = file_name(report);
    let stem = name.strip_suffix("report.breport").or_else(|| name.strip_suffix(".txt"))?;
    ["dmp.gz", "dmp"].iter().map(|ext| report.with_file_name(format!("{}.{}", stem, ext))).find(|p| p.is_file())
}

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

fn mark_sent(name: &str) {
    let mut all = read_sent();
    all.push(name.to_string());
    let keep = all.len().saturating_sub(500);
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(sent_file(), all[keep..].iter().map(|l| format!("{}\n", l)).collect::<String>());
}

fn dll_hash(game_dir: &Path) -> String {
    sha256_file(&game_dir.join("version.dll")).map(|h| h[..8].to_string()).unwrap_or_default()
}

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
    fn a_report_full_of_video_memory_errors_is_told_apart_from_other_crashes() {
        let dir = std::env::temp_dir().join(format!("grp-vram-test-{}", std::process::id()));
        let bb = dir.join("BloombergReports");
        std::fs::create_dir_all(&bb).unwrap();
        let line = b"2026-12-01 11:37:09.826 ERROR OTHERS Out of video memory.\n";
        std::fs::write(bb.join("Exception_0x1_2026_12_01_09h15m08s__report.breport"), [b"BIN8".as_slice(), &line.repeat(5)].concat()).unwrap();
        let before = SystemTime::now() - Duration::from_secs(60);
        assert!(video_memory_failure(&dir, before));
        assert!(!video_memory_failure(&dir, SystemTime::now() + Duration::from_secs(60)));
        std::fs::write(bb.join("Exception_0x1_2026_12_01_09h15m08s__report.breport"), [b"BIN8".as_slice(), &line.repeat(2)].concat()).unwrap();
        assert!(!video_memory_failure(&dir, before));
        assert!(!video_memory_failure(&dir.join("none"), before));
        let _ = std::fs::remove_dir_all(&dir);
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
        assert!(pending(&dir, &[], SystemTime::now() + Duration::from_secs(30 * 86400)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
