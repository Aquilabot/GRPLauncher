use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::{base_url, data_dir, log, sha256_file, VERSION};

const SENT: &str = "crash-sent.txt";
const MAX_FILE: u64 = 2 << 20;
const MAX_LOG: usize = 256 << 10;
const LOG_LINES: usize = 200;
const MAX_AGE: Duration = Duration::from_secs(14 * 86400);
const PER_PASS: usize = 3;

fn enabled() -> bool {
    crate::core::settings().get("crashreports").map(String::as_str) != Some("0") && std::env::var_os("GRP_NO_CRASH_REPORTS").is_none()
}

pub fn run_id(started: SystemTime) -> String {
    if !enabled() { return String::new(); }
    format!("{:016x}", started.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64)
}

pub fn send_soon(game_dir: PathBuf, name: String, token: String, delay: Duration) {
    if name.is_empty() || token.is_empty() || !enabled() {
        return;
    }
    let before = SystemTime::now();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ONE_AT_A_TIME.lock();
        send_pending(&game_dir, &name, &token, before);
    });
}

const VRAM_MARK: &[u8] = b"Out of video memory";
const VRAM_MIN: usize = 3;
const FOREIGN_ENV: &[u8] = b"phantomsreignited.net";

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

const EXIT_ANNOUNCED: &[u8] = b"logs its normal exit";
const EXIT_MARK: &[u8] = b"game exits normally";
const GAME_LOG_TAIL: u64 = 1 << 20;

pub fn note_exit(game_dir: &Path, started: SystemTime, code: i32, run: &str, account: &str) {
    if run.is_empty() { return; }
    let now = SystemTime::now();
    if let Some(text) = exit_report(game_dir, started, now, code) {
        let name = format!("Exception_GRPExit_{}_{}.txt", code, stamp(now));
        match std::fs::write(game_dir.join(&name), text) {
            Ok(()) => log(&format!("game closed without its own report (code {}): {} written", code, name)),
            Err(e) => log(&format!("game closed without its own report (code {}): {} not written: {}", code, name, e)),
        }
    }
    let dir = game_dir.join(crate::integrity::DIR);
    let snapshot = dir.join(format!("diag-{run}.json"));
    let _ = std::fs::remove_file(dir.join(format!("diag-{run}.json.tmp")));
    let Some(info) = module_info(&snapshot, run) else {
        let _ = std::fs::remove_file(snapshot);
        return;
    };
    for r in pending(game_dir, &[], now).into_iter().filter(|r| r.modified >= started) {
        let tail = if modified_since(&game_dir.join("grp-client.log"), started) {
            read_tail(&game_dir.join("grp-client.log"))
        } else { Vec::new() };
        if let Err(e) = save_log(&r, account, &info, &tail) {
            log(&format!("could not save crash context: {e}"));
        }
    }
    let _ = std::fs::remove_file(snapshot);
}

fn module_info(snapshot: &Path, run: &str) -> Option<Vec<u8>> {
    let meta = snapshot.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 192 << 10 { return None; }
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(snapshot).ok()?).ok()?;
    if data.get("run")?.as_str()? != run { return None; }
    let modules = data.get("modules")?.as_array()?;
    if modules.is_empty() || modules.len() > 256 { return None; }
    let mut safe = Vec::new();
    for m in modules {
        let Some(sha) = m["sha256"].as_str() else { continue };
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) || !matches!(m["origin"].as_str(), Some("game" | "other")) {
            continue;
        }
        let mut row = serde_json::json!({"sha256": sha, "origin": m["origin"]});
        for key in ["size", "base", "imageSize", "age"] {
            if let Some(n) = m[key].as_u64() { row[key] = n.into(); }
        }
        for key in ["name", "pdb", "guid", "OriginalFilename", "CompanyName", "ProductName", "FileVersion", "signature", "signer"] {
            if let Some(v) = m[key].as_str().filter(|v| v.len() <= 164 && !v.contains(['/', '\\', ':']) && v.bytes().all(|b| (32..=126).contains(&b))) {
                row[key] = v.into();
            }
        }
        if row["name"].is_string() { safe.push(row); }
    }
    if safe.is_empty() { return None; }
    let truncated = data["truncated"] == true || safe.len() != modules.len();
    serde_json::to_vec(&serde_json::json!({"run": run, "modules": safe, "truncated": truncated})).ok()
}

const MODULES: &[u8] = b"GRP-Modules/1 ";

fn saved_log(r: &Report) -> PathBuf {
    r.report.with_file_name(format!("{}.grp-log", file_name(&r.report)))
}

fn save_log(r: &Report, account: &str, info: &[u8], tail: &[u8]) -> std::io::Result<()> {
    let path = saved_log(r);
    let tmp = path.with_extension("grp-log.tmp");
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    writeln!(file, "{}", account.to_ascii_lowercase())?;
    file.write_all(MODULES)?;
    file.write_all(info)?;
    file.write_all(b"\n")?;
    let room = MAX_LOG.saturating_sub(MODULES.len() + info.len() + 1);
    file.write_all(&tail[tail.len().saturating_sub(room)..])?;
    drop(file);
    std::fs::rename(tmp, path)
}

fn attached_log(r: &Report, account: &str) -> std::io::Result<Option<Vec<u8>>> {
    let path = saved_log(r);
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !meta.is_file() || meta.len() > MAX_LOG as u64 + 256 || meta.modified()? < r.modified { return Ok(None); }
    let bytes = std::fs::read(path)?;
    let Some(end) = bytes.iter().position(|b| *b == b'\n') else { return Ok(None) };
    let (owner, log) = (&bytes[..end], &bytes[end + 1..]);
    if !owner.eq_ignore_ascii_case(account.as_bytes()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok((log.starts_with(MODULES) && log.len() <= MAX_LOG).then(|| log.to_vec()))
}

fn contains(buf: &[u8], what: &[u8]) -> bool {
    buf.windows(what.len()).any(|w| w == what)
}

fn modified_since(p: &Path, since: SystemTime) -> bool {
    std::fs::metadata(p).and_then(|m| m.modified()).map(|m| m >= since).unwrap_or(false)
}

fn report_since(game_dir: &Path, since: SystemTime) -> bool {
    [(game_dir.join("BloombergReports"), true), (game_dir.to_path_buf(), false)].iter().any(|(dir, bloomberg)| {
        std::fs::read_dir(dir)
            .map(|es| es.flatten().any(|e| is_report(&e.file_name().to_string_lossy(), *bloomberg) && modified_since(&e.path(), since)))
            .unwrap_or(false)
    })
}

fn exit_report(game_dir: &Path, started: SystemTime, now: SystemTime, code: i32) -> Option<Vec<u8>> {
    if report_since(game_dir, started) {
        return None;
    }
    let dll_log = game_dir.join("grp-client.log");
    let dll_text = if modified_since(&dll_log, started) { std::fs::read(&dll_log).unwrap_or_default() } else { Vec::new() };
    let announced = contains(&dll_text, EXIT_ANNOUNCED);
    let clean = announced && contains(&dll_text, EXIT_MARK);
    if code == 0 && (clean || !announced) {
        return None;
    }
    let ran = now.duration_since(started).map(|d| d.as_secs()).unwrap_or(0);
    let why = if code != 0 { format!("exit code {}", code) } else { "no normal exit in grp-client.log".to_string() };
    let mut out = format!("GRP launcher {}: the game closed after {} s without a report of its own ({}).\n", VERSION, ran, why).into_bytes();
    match game_log(game_dir, started) {
        Some((file, tail)) => {
            out.extend_from_slice(format!("Last {} bytes of Logs/{}:\n", tail.len(), file).as_bytes());
            out.extend_from_slice(&tail);
        }
        None => out.extend_from_slice(b"No game log written during this run.\n"),
    }
    Some(out)
}

fn game_log(game_dir: &Path, since: SystemTime) -> Option<(String, Vec<u8>)> {
    let entries = std::fs::read_dir(game_dir.join("Logs")).ok()?;
    let newest = entries
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("main_") && n.ends_with(".dlog")
        })
        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok().filter(|m| *m >= since).map(|m| (m, e.path())))
        .max_by_key(|(m, _)| *m)?
        .1;
    let mut f = std::fs::File::open(&newest).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(GAME_LOG_TAIL))).ok()?;
    let mut buf = Vec::new();
    f.take(GAME_LOG_TAIL).read_to_end(&mut buf).ok()?;
    Some((file_name(&newest), buf))
}

fn stamp(t: SystemTime) -> String {
    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}_{:02}_{:02}_{:02}h{:02}m{:02}s_UTC", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

fn send_pending(game_dir: &Path, name: &str, token: &str, before: SystemTime) {
    clean_expired_context(game_dir, before);
    let sent = read_sent();
    let todo = pending(game_dir, &sent, SystemTime::now());
    if todo.is_empty() {
        return;
    }
    let dll = dll_hash(game_dir);
    let mut attempts = 0;
    for r in todo.into_iter().filter(|r| r.modified <= before) {
        if attempts == PER_PASS { break; }
        let saved = match attached_log(&r, name) {
            Ok(log) => log,
            Err(_) => continue,
        };
        attempts += 1;
        let file = file_name(&r.report);
        match send_one(game_dir, &r, name, token, &dll, saved) {
            Ok(answer) => {
                log(&format!("crash report {}: {}", file, answer));
                mark_sent(&file);
                let _ = std::fs::remove_file(saved_log(&r));
            }
            Err(e) => {
                log(&format!("crash report {} not sent, tried again later: {}", file, e));
                return;
            }
        }
    }
}

fn clean_expired_context(game_dir: &Path, now: SystemTime) {
    for dir in [game_dir.to_path_buf(), game_dir.join("BloombergReports"), game_dir.join(crate::integrity::DIR)] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let file = e.file_name();
            let name = file.to_string_lossy();
            let base = name.strip_suffix(".tmp").unwrap_or(&name);
            let ours = if dir.ends_with(crate::integrity::DIR) {
                base.strip_prefix("diag-").and_then(|s| s.strip_suffix(".json"))
                    .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            } else {
                base.strip_suffix(".grp-log").is_some_and(|s| is_report(s, dir != game_dir))
            };
            if ours && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > MAX_AGE)) {
                let _ = std::fs::remove_file(e.path());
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

fn is_foreign_report(path: &Path) -> bool {
    let Ok(f) = std::fs::File::open(path) else { return false };
    let mut buf = Vec::new();
    let _ = f.take(MAX_FILE).read_to_end(&mut buf);
    contains(&buf, FOREIGN_ENV)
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
            if bloomberg && is_foreign_report(&report) {
                continue;
            }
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
    read_tail(&file)
}

fn read_tail(file: &Path) -> Vec<u8> {
    let Ok(mut f) = std::fs::File::open(file) else { return Vec::new() };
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

fn bounded_file(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 32 << 20 { return Ok(None); }
    let mut src = std::fs::File::open(path)?.take(meta.len() + 1);
    let mut out = Vec::new();
    if meta.len() <= MAX_FILE {
        src.read_to_end(&mut out)?;
    } else {
        if path.extension().is_some_and(|e| e == "gz") { return Ok(None); }
        flate2::read::GzEncoder::new(&mut src, flate2::Compression::fast()).take(MAX_FILE + 1).read_to_end(&mut out)?;
        if out.len() as u64 > MAX_FILE { return Ok(None); }
    }
    if src.limit() != 1 { return Err(std::io::ErrorKind::UnexpectedEof.into()); }
    Ok(Some(out))
}

fn crash_form(r: &Report, name: &str, token: &str, dll: &str, tail: &[u8]) -> Result<String, String> {
    let mut file = file_name(&r.report);
    let report = match bounded_file(&r.report).map_err(|e| e.to_string())? {
        Some(data) => data,
        None => {
            log(&format!("crash report {file}: over size limit, sending context only"));
            file = format!("Exception_GRPExit_large_{}.txt", stamp(r.modified));
            b"Report exceeds the upload limit. See attached log for available diagnostics.".to_vec()
        }
    };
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
        match bounded_file(dump) {
            Ok(Some(bytes)) => {
                let mut filename = file_name(dump);
                if filename.ends_with(".dmp") && bytes.starts_with(&[0x1f, 0x8b]) { filename.push_str(".gz"); }
                form.push_str(&format!("&dumpfile={}&dump={}", crate::core::escape(&filename), b64(&bytes)));
            }
            Ok(None) => log(&format!("crash report {file}: minidump exceeds upload limit")),
            Err(e) => log(&format!("crash report {file}: minidump unavailable: {e}")),
        }
    }
    if !tail.is_empty() {
        form.push_str(&format!("&log={}", b64(tail)));
    }
    Ok(form)
}

fn send_one(game_dir: &Path, r: &Report, name: &str, token: &str, dll: &str, saved: Option<Vec<u8>>) -> Result<String, String> {
    let tail = saved.unwrap_or_else(|| log_tail(game_dir, r.modified));
    let form = crash_form(r, name, token, dll, &tail)?;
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
    fn the_stamp_is_the_utc_date_and_time() {
        assert_eq!(stamp(std::time::UNIX_EPOCH + Duration::from_secs(1796150150)), "2026_12_01_18h35m50s_UTC");
        assert_eq!(stamp(std::time::UNIX_EPOCH), "1970_01_01_00h00m00s_UTC");
    }

    #[test]
    fn a_close_without_a_report_is_written_only_when_it_was_not_a_normal_exit() {
        let dir = std::env::temp_dir().join(format!("grp-exit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Logs")).unwrap();
        let started = SystemTime::now() - Duration::from_secs(5);
        let now = SystemTime::now();
        std::fs::write(dir.join("Logs").join("main_[X]_0.part1.dlog"), b"ENTITY BOT-India\n").unwrap();
        std::fs::write(dir.join("grp-client.log"), b"[ 0 ms] grp-client loaded, logs its normal exit\n[9 ms] game exits normally\n").unwrap();
        assert!(exit_report(&dir, started, now, 0).is_none());
        let r = exit_report(&dir, started, now, 3).expect("a nonzero code is told");
        assert!(contains(&r, b"exit code 3") && contains(&r, b"ENTITY BOT-India"));
        std::fs::write(dir.join("grp-client.log"), b"[ 0 ms] grp-client loaded, logs its normal exit\n").unwrap();
        let r = exit_report(&dir, started, now, 0).expect("a game that never logged its exit is told");
        assert!(contains(&r, b"no normal exit"));
        std::fs::write(dir.join("grp-client.log"), b"[ 0 ms] grp-client loaded\n").unwrap();
        assert!(exit_report(&dir, started, now, 0).is_none(), "an older DLL never writes the exit line");
        std::fs::write(dir.join("Exception_0x1_2026_12_01.txt"), b"x").unwrap();
        assert!(exit_report(&dir, started, now, 3).is_none(), "the game's own report goes as before");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_run_survives_log_rotation_and_retries_but_is_not_sent_as_another_account() {
        let dir = std::env::temp_dir().join(format!("grp-snapshot-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ig = dir.join(crate::integrity::DIR);
        std::fs::create_dir_all(&ig).unwrap();
        let started = SystemTime::now() - Duration::from_secs(2);
        let run = "0123456789abcdef";
        let snap = ig.join(format!("diag-{run}.json"));
        let data = serde_json::json!({"run":run, "modules":[
            {"name":"probe.dll", "origin":"other", "sha256":"a".repeat(64), "pdb":"sample.pdb",
             "signer":"example", "FileVersion":"1.2", "CompanyName":"C:\\Users\\private", "path":"secret"},
            {"name":"system.dll", "origin":"system", "sha256":"b".repeat(64)}]});
        std::fs::write(&snap, data.to_string()).unwrap();
        assert!(module_info(&snap, "0000000000000000").is_none());
        let log = dir.join("grp-client.log");
        std::fs::write(&log, b"Crash: stack from first run\n").unwrap();
        note_exit(&dir, started, -1, run, "player");
        assert!(!snap.exists());
        let reports = pending(&dir, &[], SystemTime::now());
        assert_eq!(reports.len(), 1);
        let r = &reports[0];
        std::fs::write(&log, b"unrelated second run").unwrap();
        assert!(attached_log(r, "other").is_err());
        let bytes = attached_log(r, "PLAYER").unwrap().unwrap();
        assert_eq!(bytes, attached_log(r, "player").unwrap().unwrap());
        assert!(bytes.starts_with(MODULES) && bytes.ends_with(b"Crash: stack from first run\n"));
        assert!(contains(&bytes, b"sample.pdb") && contains(&bytes, b"example"));
        for value in ["private", "secret", "system.dll", "second run", "player"] {
            assert!(!contains(&bytes, value.as_bytes()));
        }
        let form = crash_form(r, "player", "token", "abcdef12", &bytes).unwrap();
        assert!(form.ends_with(&format!("&log={}", b64(&bytes))));
        assert!(!form.contains("sample.pdb"));
        clean_expired_context(&dir, SystemTime::now() + MAX_AGE + Duration::from_secs(5));
        assert!(!saved_log(r).exists() && r.report.exists() && log.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_native_report_keeps_its_bytes_and_log_budget_and_a_clean_exit_discards_the_snapshot() {
        let dir = std::env::temp_dir().join(format!("grp-native-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bb = dir.join("BloombergReports");
        let ig = dir.join(crate::integrity::DIR);
        std::fs::create_dir_all(&bb).unwrap();
        std::fs::create_dir_all(&ig).unwrap();
        let run = "1234567890abcdef";
        let snap = ig.join(format!("diag-{run}.json"));
        let data = serde_json::json!({"run":run,"modules":[{"name":"probe.dll", "origin":"other", "sha256":"a".repeat(64)}]});
        std::fs::write(&snap, data.to_string()).unwrap();
        let start = SystemTime::now() - Duration::from_secs(2);
        note_exit(&dir, start, 0, run, "player");
        assert!(!snap.exists() && pending(&dir, &[], SystemTime::now()).is_empty());
        std::fs::write(&snap, data.to_string()).unwrap();
        std::fs::write(dir.join("grp-client.log"), vec![b'x'; MAX_LOG + 1]).unwrap();
        std::fs::write(bb.join("Exception_testreport.breport"), b"BIN8").unwrap();
        std::fs::write(bb.join("Exception_otherreport.breport"), FOREIGN_ENV).unwrap();
        note_exit(&dir, start, 1, run, "player");
        let reports = pending(&dir, &[], SystemTime::now());
        assert_eq!(reports.len(), 1);
        let r = &reports[0];
        assert!(!bb.join("Exception_otherreport.breport.grp-log").exists());
        let log = attached_log(r, "player").unwrap().unwrap();
        assert_eq!(log.len(), MAX_LOG);
        assert!(log.starts_with(MODULES) && log.ends_with(b"xxx"));
        assert_eq!(bounded_file(&r.report).unwrap().unwrap(), b"BIN8");
        let large = vec![42u8; MAX_FILE as usize + 1];
        std::fs::write(&r.report, &large).unwrap();
        let compressed = bounded_file(&r.report).unwrap().unwrap();
        let mut decoded = vec![];
        flate2::read::GzDecoder::new(&compressed[..]).read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, large);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn crash_reports_and_their_dumps_are_found_and_the_sent_ones_left() {
        let dir = std::env::temp_dir().join(format!("grp-crash-test-{}", std::process::id()));
        let bb = dir.join("BloombergReports");
        std::fs::create_dir_all(&bb).unwrap();
        let a = "Exception_0x50fe8a5_2026_11_29_12h19m19s__report.breport";
        let b = "Exception_0x50fe8a5_2026_11_28_10h00m00s__report.breport";
        let foreign = "Exception_0x3c6102bf_2026_12_02_18h43m09s__report.breport";
        for f in [a, b, "Exception_0x50fe8a5_2026_11_29_12h19m19s__.dmp.gz", "Stats_0x65db2199_2026_11_26_22h09m40s__report.breport"] {
            std::fs::write(bb.join(f), b"x").unwrap();
        }
        std::fs::write(bb.join(foreign), b"BIN8 Environment: rendezvous.phantomsreignited.net.").unwrap();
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
