use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn tr<'a>(es: &'a str, en: &'a str) -> &'a str {
    if english() { en } else { es }
}

pub const VERSION: u32 = 47;
pub const GAME_EXE: &str = "GhostReconPhantoms.exe";
pub const DEFAULT_TUNNEL_KEY: &str = "5daa8847d9bb184252e8a942c830ac0a7814103574cd35a69e5464cd121d046f";

pub struct Config {
    pub server: String,
    pub account_host: String,
    pub account_port: u16,
    pub account_url: String,
    pub port: u16,
    pub access_key: String,
    pub sign_key: String,
    pub language: String,
    pub prefix: String,
    pub proton: String,
    pub tunnel: bool,
    pub tunnel_port: u16,
    pub tunnel_ports: String,
    pub tunnel_key: String,
}

pub fn read_pairs(file: &Path) -> HashMap<String, String> {
    let mut d = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(file) {
        for line in text.lines() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                d.insert(k.trim().to_lowercase(), v.trim().to_string());
            }
        }
    }
    d
}

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

pub fn config() -> &'static Config {
    static C: OnceLock<Config> = OnceLock::new();
    C.get_or_init(|| {
        let d = read_pairs(&exe_dir().join("launcher.ini"));
        let get = |k: &str, def: &str| d.get(k).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| def.to_string());
        Config {
            server: get("server", "56.127.0.17"),
            account_host: get("accounthost", ""),
            account_port: get("accountport", "21080").parse().unwrap_or(21080),
            account_url: get("accounturl", ""),
            port: get("port", "21031").parse().unwrap_or(21031),
            access_key: get("accesskey", "8dtRv2oj"),
            sign_key: get("signkey", ""),
            language: get("language", "english"),
            prefix: get("prefix", ""),
            proton: get("proton", "GE-Proton"),
            tunnel: get("tunnel", "1") == "1",
            tunnel_port: get("tunnelport", "21035").parse().unwrap_or(21035),
            tunnel_ports: get("tunnelports", "21030-21034"),
            tunnel_key: get("tunnelkey", DEFAULT_TUNNEL_KEY),
        }
    })
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir())
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    return env_dir("APPDATA").join("GRPLauncher");
    #[cfg(not(windows))]
    return std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("GRPLauncher");
}

pub fn settings() -> HashMap<String, String> {
    read_pairs(&data_dir().join("settings.txt"))
}

pub fn save_settings(changes: &[(&str, String)]) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOCK.lock();
    let mut s: std::collections::BTreeMap<String, String> = settings().into_iter().collect();
    for (k, v) in changes {
        s.insert(k.to_string(), v.clone());
    }
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("settings.txt"), s.iter().map(|(k, v)| format!("{}={}\n", k, v)).collect::<String>());
}

#[cfg(not(windows))]
fn share_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local").join("share")).join("GRPLauncher")
}

pub fn default_game_dir() -> PathBuf {
    #[cfg(windows)]
    return env_dir("LOCALAPPDATA").join("GRP").join("Ghost Recon Phantoms");
    #[cfg(not(windows))]
    return share_dir().join("Ghost Recon Phantoms");
}

const HOME_SERVER: &str = "56.127.0.17";
const HOME_ACCOUNT_URL: &str = "https://grp.limacashout.pro";

pub fn base_url() -> String {
    let c = config();
    if !c.account_url.is_empty() {
        return c.account_url.trim_end_matches('/').to_string();
    }
    if c.account_host.is_empty() && (c.server == HOME_SERVER || c.server == "grp.limacashout.pro") {
        return HOME_ACCOUNT_URL.to_string();
    }
    format!("http://{}:{}", if c.account_host.is_empty() { &c.server } else { &c.account_host }, c.account_port)
}

pub fn log(s: &str) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOCK.lock();
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("launcher.log")) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{} {}", t, s);
    }
}

fn secret(name: &str, password: &str) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password.as_bytes(), format!("grp2016:{}", name.to_lowercase()).as_bytes(), 50000, &mut out);
    hex::encode(out)
}

pub(crate) fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' { (b as char).to_string() } else { format!("%{:02X}", b) }).collect()
}

fn post(path: &str, form: &str) -> String {
    let r = ureq::post(&format!("{}{}", base_url(), path))
        .timeout(Duration::from_secs(12))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(form);
    match r {
        Ok(resp) => resp.into_string().map(|s| s.trim().to_string()).unwrap_or_else(|e| format!("NET {}", e)),
        Err(ureq::Error::Status(_, resp)) => resp.into_string().map(|s| s.trim().to_string()).unwrap_or_else(|e| format!("NET {}", e)),
        Err(e) => format!("NET {}", e),
    }
}

pub fn register(invite: &str, name: &str, password: &str) -> String {
    let invite = invite.trim();
    let body = if invite.is_empty() {
        format!("name={}&secret={}&recovery=1&machine={}", escape(name), secret(name, password), escape(crate::machine::ids()))
    } else {
        format!("invite={}&name={}&secret={}&recovery=1&machine={}", escape(invite), escape(name), secret(name, password), escape(crate::machine::ids()))
    };
    post("/register", &body)
}

pub fn recovery_key(answer: &str) -> Option<String> {
    answer.strip_prefix("OK ").map(str::trim).filter(|k| !k.is_empty() && !k.contains(' ')).map(str::to_string)
}

pub fn loggable(answer: &str) -> &str {
    if recovery_key(answer).is_some() { "OK (recovery key shown to the player)" } else { answer }
}

pub fn change_password(name: &str, password: &str, new_password: &str) -> String {
    post("/password", &format!("name={}&secret={}&newsecret={}", escape(name), secret(name, password), secret(name, new_password)))
}

pub fn new_recovery_key(name: &str, password: &str) -> String {
    post("/recovery", &format!("name={}&secret={}", escape(name), secret(name, password)))
}

fn login(name: &str, password: &str, remember: bool) -> String {
    post("/login", &format!("name={}&secret={}&v={}&machine={}{}", escape(name), secret(name, password), VERSION, escape(crate::machine::ids()), if remember { "&remember=1" } else { "" }))
}

fn kept_file() -> PathBuf {
    data_dir().join("session.txt")
}

fn kept() -> Option<(String, String)> {
    let d = read_pairs(&kept_file());
    match (d.get("name"), d.get("remember")) {
        (Some(n), Some(k)) if !n.is_empty() && !k.is_empty() => Some((n.clone(), k.clone())),
        _ => None,
    }
}

pub fn kept_name() -> Option<String> {
    kept().map(|(n, _)| n)
}

fn kept_for(name: &str) -> Option<String> {
    kept().filter(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, k)| k)
}

fn save_kept(name: &str, key: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(kept_file(), format!("name={}\nremember={}\n", name, key));
}

fn drop_kept() {
    let _ = std::fs::remove_file(kept_file());
}

pub fn sign_out() {
    if let Some((n, k)) = kept() {
        let r = post("/logout", &format!("name={}&remember={}", escape(&n), escape(&k)));
        log(&format!("signed out of the kept session: {}", loggable(&r)));
    }
    drop_kept();
    clear_session();
}

fn sign_out_quietly() {
    if let Some((n, k)) = kept() {
        let _ = post("/logout", &format!("name={}&remember={}", escape(&n), escape(&k)));
    }
    drop_kept();
}

fn resume(name: &str, key: &str) -> String {
    post("/resume", &format!("name={}&remember={}&v={}&machine={}", escape(name), escape(key), VERSION, escape(crate::machine::ids())))
}

fn resume_kept(name: &str) -> Result<Option<Vec<String>>, String> {
    let Some(key) = kept_for(name) else { return Ok(None) };
    let answer = resume(name, &key);
    let a: Vec<String> = answer.split(' ').map(String::from).collect();
    if a.len() >= 5 && a[0] == "OK" {
        save_kept(&a[1], &a[4]);
        remember_session(&a[1], &a[2]);
        return Ok(Some(a));
    }
    if answer.starts_with("NET ") {
        return Err(explain(&answer));
    }
    log(&format!("kept session refused: {}", loggable(&answer)));
    drop_kept();
    if answer.starts_with("ERR banned") || answer == "ERR update" {
        return Err(explain(&answer));
    }
    Ok(None)
}

fn session_cache() -> &'static std::sync::Mutex<Option<(String, String)>> {
    static CACHE: OnceLock<std::sync::Mutex<Option<(String, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn remember_session(name: &str, token: &str) {
    if let Ok(mut g) = session_cache().lock() {
        *g = Some((name.to_string(), token.to_string()));
    }
}

fn cached_session(name: &str) -> Option<(String, String)> {
    let want = name.trim();
    if want.is_empty() {
        return None;
    }
    session_cache()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|(n, _)| n.eq_ignore_ascii_case(want))
}

fn clear_session() {
    if let Ok(mut g) = session_cache().lock() {
        *g = None;
    }
}

pub fn parse_killcam_pref(resp: &str) -> Option<bool> {
    serde_json::from_str::<serde_json::Value>(resp).ok()?.get("killcam")?.as_bool()
}

pub fn sync_killcam_pref(user: &str, token: &str, local_killcam: bool) -> bool {
    let dirty = settings().get("killcam_dirty").map(String::as_str) == Some("1");
    let body = if dirty {
        format!("name={}&token={}&killcam={}", escape(user), escape(token), if local_killcam { "1" } else { "0" })
    } else {
        format!("name={}&token={}", escape(user), escape(token))
    };
    let resp = post("/prefs", &body);
    if let Some(val) = parse_killcam_pref(&resp) {
        if dirty {
            save_settings(&[("killcam", if val { "1" } else { "0" }.to_string()), ("killcam_dirty", "0".to_string())]);
            log(&format!("prefs: pushed killcam={}", if val { "1" } else { "0" }));
        } else {
            save_settings(&[("killcam", if val { "1" } else { "0" }.to_string())]);
            log(&format!("prefs: server killcam={}", if val { "1" } else { "0" }));
        }
        return val;
    }
    local_killcam
}

pub fn set_killcam_pref(on: bool) {
    let val = if on { "1" } else { "0" };
    save_settings(&[("killcam", val.to_string()), ("killcam_dirty", "1".to_string())]);
    if let Some((stored, tok)) = session_cache().lock().ok().and_then(|g| g.clone()) {
        let resp = post("/prefs", &format!("name={}&token={}&killcam={}", escape(&stored), escape(&tok), val));
        if parse_killcam_pref(&resp).is_some() {
            save_settings(&[("killcam_dirty", "0".to_string())]);
            log(&format!("prefs: updated killcam={} on server", val));
        }
    }
}

pub fn fetch_history(name: &str, password: &str, filter: &str, limit: u32) -> Result<serde_json::Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("NEED_AUTH".into());
    }
    let flt = match filter {
        "pvp" => "pvp",
        "bots" => "bots",
        _ => "all",
    };
    let lim = limit.clamp(1, 50);
    let mut used_token = false;
    let resp = if let Some((stored, tok)) = cached_session(name) {
        used_token = true;
        post("/history", &format!("name={}&token={}&limit={}&filter={}", escape(&stored), escape(&tok), lim, flt))
    } else if !password.is_empty() {
        post("/history", &format!("name={}&secret={}&limit={}&filter={}", escape(name), secret(name, password), lim, flt))
    } else if let Some(a) = resume_kept(name)? {
        used_token = true;
        post("/history", &format!("name={}&token={}&limit={}&filter={}", escape(&a[1]), escape(&a[2]), lim, flt))
    } else {
        return Err("NEED_AUTH".into());
    };
    let resp = if resp == "ERR auth" && used_token {
        clear_session();
        if !password.is_empty() {
            post("/history", &format!("name={}&secret={}&limit={}&filter={}", escape(name), secret(name, password), lim, flt))
        } else {
            return Err("NEED_AUTH".into());
        }
    } else {
        resp
    };
    if resp == "ERR auth" {
        return Err("NEED_AUTH".into());
    }
    if resp.starts_with("ERR ") || resp.starts_with("NET ") {
        return Err(explain(&resp));
    }
    serde_json::from_str::<serde_json::Value>(&resp).map_err(|_| explain(&resp))
}

pub fn reset_password(name: &str, code: &str, password: &str) -> String {
    post("/reset", &format!("name={}&code={}&secret={}", escape(name), escape(code), secret(name, password)))
}

fn banned(rest: &str) -> String {
    let (until, reason) = rest.split_once(' ').unwrap_or((rest, ""));
    let until: u64 = until.parse().unwrap_or(0);
    let when = if until == 0 {
        tr("de forma permanente.", "permanently.").to_string()
    } else {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let span = left(until.saturating_sub(now));
        if english() { format!("and will be active again in {}.", span) } else { format!("y volverá a estar activa en {}.", span) }
    };
    let reason = reason.trim();
    let why = if reason.is_empty() { String::new() } else { format!("\n{}: {}", tr("Motivo", "Reason"), reason) };
    format!("{} {}{}", tr("Tu cuenta está suspendida", "Your account is suspended"), when, why)
}

fn left(seconds: u64) -> String {
    let unit = |n: u64, one: &str, many: &str| format!("{} {}", n, if n == 1 { one } else { many });
    let minutes = seconds.div_ceil(60).max(1);
    let (d, h, m) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    let parts = if d > 0 {
        vec![unit(d, tr("día", "day"), tr("días", "days")), unit(h, tr("hora", "hour"), tr("horas", "hours"))]
    } else if h > 0 {
        vec![unit(h, tr("hora", "hour"), tr("horas", "hours")), unit(m, tr("minuto", "minute"), tr("minutos", "minutes"))]
    } else {
        vec![unit(m, tr("minuto", "minute"), tr("minutos", "minutes"))]
    };
    parts.into_iter().filter(|p| !p.starts_with("0 ")).collect::<Vec<_>>().join(tr(" y ", " and "))
}

pub fn explain(answer: &str) -> String {
    match answer {
        "ERR code" => tr("El código o la clave de recuperación no es válido, ya fue usado o caducó. Pide un código nuevo a un administrador.", "Invalid, already used, or expired code or recovery key. Ask an admin for a new code.").into(),
        "ERR secret" => tr("La nueva contraseña no es válida.", "The new password is not valid.").into(),
        a if a.starts_with("ERR banned ") => banned(&a[11..]),
        "ERR invite" => tr("El registro requiere un código de invitación válido (o el código ya fue usado).", "Registration requires a valid invitation code, or this code has already been used.").into(),
        "ERR name" => tr("El nickname debe tener de 3 a 16 caracteres: letras, números, guion y guion bajo.", "Nickname must be 3–16 characters: letters, numbers, hyphens, or underscores.").into(),
        "ERR taken" => tr("Ese nickname ya está en uso.", "That nickname is already taken.").into(),
        "ERR login" => tr("Nickname o contraseña incorrectos.", "Incorrect nickname or password.").into(),
        "ERR slow" => tr("Demasiados intentos. Espera un minuto.", "Too many attempts. Please wait a minute.").into(),
        "ERR update" => format!("{} {}", tr("Esta versión del launcher está desactualizada y no terminó de actualizarse sola. Bájala de nuevo desde", "This launcher is out of date and could not finish updating itself. Download it again from"), manual_download_url()),
        a if a.starts_with("NET ") => format!("{}: {}", tr("No se pudo conectar con el servidor", "Could not reach the server"), &a[4..]),
        a if a.starts_with("ERR ") => format!("{} ({}).", tr("El servidor rechazó la solicitud", "The server refused the request"), a),
        a => format!("{}: {}", tr("Respuesta inesperada del servidor", "Unexpected response from the server"), a.chars().take(80).collect::<String>()),
    }
}

pub fn get_text(url: &str, seconds: u64) -> Result<String, String> {
    ureq::get(url).timeout(Duration::from_secs(seconds)).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())
}

const HOME_SIGN_KEY: &str = "7938bd6dfb02299ad8193f2624808cd1d3997d5bac3d093b64a46025d018a3db";

fn list_key() -> Result<Option<[u8; 32]>, String> {
    let c = config();
    let hex_key = if base_url() == HOME_ACCOUNT_URL { HOME_SIGN_KEY } else { c.sign_key.as_str() };
    if hex_key.is_empty() {
        return Ok(None);
    }
    let mut key = [0u8; 32];
    hex::decode_to_slice(hex_key, &mut key).map_err(|_| "signkey in launcher.ini is not 64 hex digits".to_string())?;
    Ok(Some(key))
}

fn verify_list(key: &[u8; 32], name: &str, text: &[u8], sig_hex: &str) -> Result<(), String> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let mut sig = [0u8; 64];
    hex::decode_to_slice(sig_hex.trim(), &mut sig).map_err(|_| format!("{}.sig is not a signature", name))?;
    let key = VerifyingKey::from_bytes(key).map_err(|_| "the signing key is not a key".to_string())?;
    let mut msg = Vec::with_capacity(name.len() + 1 + text.len());
    msg.extend_from_slice(name.as_bytes());
    msg.push(b'\n');
    msg.extend_from_slice(text);
    key.verify_strict(&msg, &Signature::from_bytes(&sig)).map_err(|_| format!("{} does not carry the publisher's signature", name))
}

fn get_list(root: &str, name: &str, seconds: u64) -> Result<String, String> {
    get_list_with(list_key()?.as_ref(), root, name, seconds)
}

fn get_list_with(key: Option<&[u8; 32]>, root: &str, name: &str, seconds: u64) -> Result<String, String> {
    let Some(key) = key else {
        return get_text(&format!("{}{}", root, name), seconds);
    };
    let mut last = String::new();
    for attempt in 0..2 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
        let text = get_text(&format!("{}{}", root, name), seconds)?;
        let sig = get_text(&format!("{}{}.sig", root, name), seconds).map_err(|e| format!("{}.sig: {}", name, e))?;
        match verify_list(key, name, text.as_bytes(), &sig) {
            Ok(()) => return Ok(text),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub(crate) fn sha256_file(file: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(file)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn http() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .max_idle_connections_per_host(2 * PARALLEL_DOWNLOADS)
            .build()
    })
}

const PARALLEL_DOWNLOADS: usize = 4;
const SEGMENT_SIZE: u64 = 32 << 20;

fn hash_prefix(file: &Path, len: u64) -> Result<Sha256, String> {
    let mut h = Sha256::new();
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut r = f.take(len);
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h)
}

fn download(url: &str, file: &Path, size: u64, sha: &str, progress: &mut dyn FnMut(u64)) -> Result<(), String> {
    let part = PathBuf::from(format!("{}.part", file.display()));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(segments_file(&part));
    let mut last = String::new();
    for _attempt in 0..6 {
        let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have > size {
            let _ = std::fs::remove_file(&part);
            have = 0;
        }
        let attempt = (|| -> Result<(u64, String), String> {
            if have >= size {
                return Ok((have, sha256_file(&part).map_err(|e| e.to_string())?));
            }
            let mut req = http().get(url);
            if have > 0 {
                req = req.set("Range", &format!("bytes={}-", have));
            }
            let resp = req.call().map_err(|e| e.to_string())?;
            let append = have > 0 && resp.status() == 206;
            let mut h = if append { hash_prefix(&part, have)? } else { Sha256::new() };
            let mut len = if append { have } else { 0 };
            let mut f = std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&part).map_err(|e| e.to_string())?;
            let mut reader = resp.into_reader();
            let mut buf = vec![0u8; 1 << 16];
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                h.update(&buf[..n]);
                len += n as u64;
                progress(n as u64);
            }
            Ok((len, hex::encode(h.finalize())))
        })();
        match attempt {
            Err(e) => {
                last = e;
                std::thread::sleep(Duration::from_secs(2));
            }
            Ok((len, got)) => {
                if len == size && got == sha {
                    let _ = std::fs::remove_file(file);
                    return std::fs::rename(&part, file).map_err(|e| e.to_string());
                }
                let _ = std::fs::remove_file(&part);
                last = tr("el archivo descargado no coincide", "downloaded file checksum mismatch").into();
            }
        }
    }
    Err(format!("{} {}: {}", tr("No se pudo descargar", "Could not download"), file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), last))
}

fn segments_file(part: &Path) -> PathBuf {
    PathBuf::from(format!("{}.segs", part.display()))
}

enum SegmentedOutcome {
    Done,
    RangeUnsupported(String),
}

fn segments_already_done(part: &Path, segs: &Path, size: u64, seg_size: u64, n: usize) -> Vec<bool> {
    let part_len = std::fs::metadata(part).map(|m| m.len()).ok();
    let mut done = vec![false; n];
    match (part_len, std::fs::read_to_string(segs)) {
        (Some(len), Ok(text)) if len == size => {
            for i in text.lines().filter_map(|l| l.trim().parse::<usize>().ok()) {
                if i < n {
                    done[i] = true;
                }
            }
        }
        (Some(len), Err(_)) if len <= size => {
            for (i, d) in done.iter_mut().enumerate() {
                let end = std::cmp::min((i as u64 + 1) * seg_size, size);
                *d = end <= len;
            }
        }
        _ => {}
    }
    done
}

fn fetch_segment(url: &str, part: &Path, start: u64, end: u64, cancel: &std::sync::atomic::AtomicBool, progress: &(dyn Fn(u64) + Sync)) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    let mut written = 0u64;
    let mut last = String::new();
    for _attempt in 0..6 {
        if cancel.load(Ordering::Relaxed) {
            return Err(last);
        }
        let attempt = (|| -> Result<(), String> {
            let resp = http().get(url).set("Range", &format!("bytes={}-{}", start + written, end - 1)).call().map_err(|e| e.to_string())?;
            if resp.status() != 206 {
                return Err(format!("RANGE:server returned HTTP {} instead of 206 Partial Content", resp.status()));
            }
            let mut f = std::fs::OpenOptions::new().write(true).open(part).map_err(|e| e.to_string())?;
            f.seek(SeekFrom::Start(start + written)).map_err(|e| e.to_string())?;
            let mut reader = resp.into_reader().take(end - start - written);
            let mut buf = vec![0u8; 1 << 16];
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                written += n as u64;
                progress(n as u64);
            }
            if written != end - start {
                return Err(format!("short range response: {} of {} bytes", written, end - start));
            }
            f.sync_data().map_err(|e| e.to_string())
        })();
        match attempt {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with("RANGE:") => return Err(e),
            Err(e) => {
                last = e;
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
    Err(last)
}

fn download_segmented(url: &str, file: &Path, size: u64, sha: &str, seg_size: u64, parallel: usize, progress: &(dyn Fn(u64) + Sync)) -> Result<SegmentedOutcome, String> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let part = PathBuf::from(format!("{}.part", file.display()));
    let segs = segments_file(&part);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let n = size.div_ceil(seg_size) as usize;
    let mut last = String::new();
    for _round in 0..2 {
        let done = segments_already_done(&part, &segs, size, seg_size, n);
        let mut record = std::fs::File::create(&segs).map_err(|e| e.to_string())?;
        for (i, _) in done.iter().enumerate().filter(|(_, d)| **d) {
            writeln!(record, "{}", i).map_err(|e| e.to_string())?;
        }
        record.sync_data().map_err(|e| e.to_string())?;
        std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&part).and_then(|f| f.set_len(size)).map_err(|e| e.to_string())?;
        let pending: Vec<usize> = (0..n).filter(|i| !done[*i]).collect();
        let next = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let record = std::sync::Mutex::new(record);
        let first_err: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        std::thread::scope(|s| {
            for _ in 0..parallel.max(1).min(pending.len().max(1)) {
                s.spawn(|| loop {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = pending.get(k) else { return };
                    let start = i as u64 * seg_size;
                    let end = std::cmp::min(start + seg_size, size);
                    match fetch_segment(url, &part, start, end, &cancel, progress) {
                        Ok(()) => {
                            let mut r = record.lock().unwrap();
                            let _ = writeln!(r, "{}", i).and_then(|_| r.sync_data());
                        }
                        Err(e) => {
                            cancel.store(true, Ordering::Relaxed);
                            first_err.lock().unwrap().get_or_insert(e);
                            return;
                        }
                    }
                });
            }
        });
        if let Some(e) = first_err.into_inner().unwrap() {
            if let Some(why) = e.strip_prefix("RANGE:") {
                let _ = std::fs::remove_file(&segs);
                let _ = std::fs::remove_file(&part);
                return Ok(SegmentedOutcome::RangeUnsupported(why.to_string()));
            }
            return Err(format!("{} {}: {}", tr("No se pudo descargar", "Could not download"), file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), e));
        }
        if sha256_file(&part).map(|h| h == sha).unwrap_or(false) {
            let _ = std::fs::remove_file(&segs);
            let _ = std::fs::remove_file(file);
            std::fs::rename(&part, file).map_err(|e| e.to_string())?;
            return Ok(SegmentedOutcome::Done);
        }
        let _ = std::fs::remove_file(&segs);
        let _ = std::fs::remove_file(&part);
        last = tr("el archivo descargado no coincide", "downloaded file checksum mismatch").into();
    }
    Err(format!("{} {}: {}", tr("No se pudo descargar", "Could not download"), file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), last))
}

fn update_files() -> (&'static str, &'static str) {
    if cfg!(windows) {
        ("version.txt", "GRPLauncher.exe")
    } else {
        ("version-linux.txt", "GRPLauncher-linux")
    }
}

pub fn manual_download_url() -> String {
    format!("{}/launcher/{}", base_url(), if cfg!(windows) { "GRPLauncher.zip" } else { "GRPLauncher-linux" })
}

pub struct LauncherUpdate {
    pub version: u32,
    pub size: u64,
    sha: String,
    url: String,
    exe: PathBuf,
    fresh: PathBuf,
}

pub fn pending_update() -> Option<LauncherUpdate> {
    let exe = std::env::current_exe().ok()?;
    let (ver_file, bin_file) = update_files();
    let key = match list_key() {
        Ok(k) => k,
        Err(e) => {
            log(&format!("launcher update check failed: {}", e));
            return None;
        }
    };
    pending_update_at(&base_url(), key.as_ref(), &exe, VERSION, ver_file, bin_file)
}

fn published_size(fields: &[&str], url: &str) -> Result<u64, String> {
    if let Some(n) = fields.get(2).and_then(|x| x.parse().ok()) {
        return Ok(n);
    }
    let resp = ureq::head(url).timeout(Duration::from_secs(15)).call().map_err(|e| e.to_string())?;
    resp.header("Content-Length").and_then(|v| v.trim().parse().ok()).ok_or_else(|| format!("{} has no size", url))
}

fn pending_update_at(base: &str, key: Option<&[u8; 32]>, exe: &Path, current_version: u32, ver_file: &str, bin_file: &str) -> Option<LauncherUpdate> {
    let _ = std::fs::remove_file(PathBuf::from(format!("{}.old", exe.display())));
    let text = match get_list_with(key, &format!("{}/", base), &format!("launcher/{}", ver_file), 6) {
        Ok(t) => t,
        Err(e) => {
            log(&format!("launcher update check failed: {}", e));
            return None;
        }
    };
    let v: Vec<&str> = text.split_whitespace().collect();
    let version: u32 = v.first().and_then(|x| x.parse().ok()).unwrap_or(0);
    if v.len() < 2 || version <= current_version {
        return None;
    }
    let url = format!("{}/launcher/{}", base, bin_file);
    let size = match published_size(&v, &url) {
        Ok(n) => n,
        Err(e) => {
            log(&format!("launcher {} available, size unknown: {}", version, e));
            return None;
        }
    };
    log(&format!("launcher {} available (this is {})", version, current_version));
    Some(LauncherUpdate { version, size, sha: v[1].to_lowercase(), url, exe: exe.to_path_buf(), fresh: PathBuf::from(format!("{}.new", exe.display())) })
}

impl LauncherUpdate {
    pub fn fetch(&self, progress: &mut dyn FnMut(u64)) -> Result<(), String> {
        let have = std::fs::metadata(format!("{}.part", self.fresh.display())).map(|m| m.len()).unwrap_or(0);
        if have > 0 {
            log(&format!("launcher {}: resuming the download at {} of {} bytes", self.version, have, self.size));
            progress(have.min(self.size));
        }
        if sha256_file(&self.fresh).map(|h| h != self.sha).unwrap_or(true) {
            download(&self.url, &self.fresh, self.size, &self.sha, progress)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.fresh, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn install(&self, args: &[String]) -> Result<(), String> {
        let old = PathBuf::from(format!("{}.old", self.exe.display()));
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&self.exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&self.fresh, &self.exe) {
            let _ = std::fs::rename(&old, &self.exe);
            return Err(e.to_string());
        }
        std::process::Command::new(&self.exe).args(args).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn self_update(args: &[String]) -> bool {
    let Some(u) = pending_update() else { return false };
    finish_update(&u, args)
}

fn finish_update(u: &LauncherUpdate, args: &[String]) -> bool {
    match u.fetch(&mut |_| {}).and_then(|()| u.install(args)) {
        Ok(()) => true,
        Err(e) => {
            log(&format!("launcher update failed: {}", e));
            false
        }
    }
}

#[cfg(test)]
fn self_update_at(base: &str, key: Option<&[u8; 32]>, exe: &Path, current_version: u32, ver_file: &str, bin_file: &str, args: &[String]) -> bool {
    pending_update_at(base, key, exe, current_version, ver_file, bin_file).is_some_and(|u| finish_update(&u, args))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BlockList {
    block_size: u64,
    hashes: Vec<String>,
}

struct Entry {
    must_match: bool,
    sha: String,
    size: u64,
    path: String,
    blocks: Option<BlockList>,
}

fn parse_manifest(text: &str) -> (String, Vec<Entry>) {
    let mut entries: Vec<Entry> = Vec::new();
    let mut vault = String::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        if let Some(rest) = trimmed.strip_prefix("b ") {
            if let Some(last) = entries.last_mut() {
                if last.must_match && last.size > 0 && last.blocks.is_none() {
                    if let Some(bl) = parse_block_line(rest, last.size) {
                        last.blocks = Some(bl);
                    }
                }
            }
            continue;
        }
        let a: Vec<&str> = trimmed.splitn(4, ' ').collect();
        if a.len() == 2 && a[0] == "vault" {
            vault = a[1].to_string();
        }
        if a.len() == 4 && (a[0] == "f" || a[0] == "d") {
            let p = a[3];
            if p.contains("..") || p.starts_with('/') || p.starts_with('\\') || p.contains(':') {
                continue;
            }
            if let Ok(size) = a[2].parse() {
                entries.push(Entry { must_match: a[0] == "f", sha: a[1].to_string(), size, path: p.to_string(), blocks: None });
            }
        }
    }
    (vault, entries)
}

fn parse_block_line(rest: &str, file_size: u64) -> Option<BlockList> {
    let mut parts = rest.split_whitespace();
    let block_size: u64 = parts.next()?.parse().ok()?;
    if block_size == 0 {
        return None;
    }
    let expected = file_size.div_ceil(block_size) as usize;
    let hashes: Vec<String> = parts.map(|s| s.to_lowercase()).collect();
    if hashes.len() != expected || !hashes.iter().all(|h| is_sha(h)) {
        return None;
    }
    Some(BlockList { block_size, hashes })
}

fn fetch_range(url: &str, start: u64, len: usize) -> Result<Vec<u8>, String> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let end = start + (len as u64) - 1;
    let resp = http().get(url).set("Range", &format!("bytes={}-{}", start, end)).call().map_err(|e| e.to_string())?;
    if resp.status() != 206 {
        return Err(format!("server returned HTTP {} instead of 206 Partial Content", resp.status()));
    }
    let mut buf = Vec::with_capacity(len);
    resp.into_reader().take((len as u64) + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() != len {
        return Err(format!("short or oversized range response: expected {} bytes, got {}", len, buf.len()));
    }
    Ok(buf)
}

fn swap_file_into_place(src: &Path, dst: &Path) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        std::fs::rename(src, dst).map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        let backup = PathBuf::from(format!("{}.old", dst.display()));
        let _ = std::fs::remove_file(&backup);
        let had_dst = dst.exists();
        if had_dst {
            std::fs::rename(dst, &backup).map_err(|e| e.to_string())?;
        }
        if let Err(e) = std::fs::rename(src, dst) {
            if had_dst {
                let _ = std::fs::rename(&backup, dst);
            }
            return Err(e.to_string());
        }
        if had_dst {
            let _ = std::fs::remove_file(&backup);
        }
        Ok(())
    }
}

enum DeltaOutcome {
    Patched { reused_blocks: usize, fetched_blocks: usize, fetched_bytes: u64 },
    FallbackFull(String),
}

fn download_blocks(
    url: &str,
    file: &Path,
    size: u64,
    sha: &str,
    blocks: &BlockList,
    progress: &mut dyn FnMut(u64),
) -> Result<DeltaOutcome, String> {
    let local_len = match std::fs::metadata(file) {
        Ok(m) if m.is_file() => m.len(),
        _ => return Ok(DeltaOutcome::FallbackFull("no local file".into())),
    };
    let n = blocks.hashes.len();
    let bsz = blocks.block_size;
    let block_len = |i: usize| -> usize {
        let start = (i as u64) * bsz;
        std::cmp::min(bsz, size - start) as usize
    };

    let mut src = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut matched = vec![false; n];
    let mut reused_blocks = 0usize;
    let mut scratch = vec![0u8; std::cmp::min(bsz as usize, 4 << 20)];
    for (i, want_hash) in blocks.hashes.iter().enumerate() {
        let blen = block_len(i);
        let start = (i as u64) * bsz;
        if start + (blen as u64) > local_len {
            break;
        }
        let mut h = Sha256::new();
        let mut rem = blen;
        while rem > 0 {
            let take = std::cmp::min(rem, scratch.len());
            src.read_exact(&mut scratch[..take]).map_err(|e| e.to_string())?;
            h.update(&scratch[..take]);
            rem -= take;
        }
        if hex::encode(h.finalize()) == *want_hash {
            matched[i] = true;
            reused_blocks += 1;
        }
    }
    if reused_blocks == 0 {
        return Ok(DeltaOutcome::FallbackFull("0 local blocks match".into()));
    }

    let part = PathBuf::from(format!("{}.delta.part", file.display()));
    let _ = std::fs::remove_file(&part);
    let max_range_bytes: u64 = 16 << 20;

    let build = (|| -> Result<(usize, u64), String> {
        let mut dst = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut fetched_blocks = 0usize;
        let mut fetched_bytes = 0u64;
        let mut i = 0usize;
        while i < n {
            if matched[i] {
                let start = (i as u64) * bsz;
                let mut rem = block_len(i);
                src.seek(std::io::SeekFrom::Start(start)).map_err(|e| e.to_string())?;
                while rem > 0 {
                    let take = std::cmp::min(rem, scratch.len());
                    src.read_exact(&mut scratch[..take]).map_err(|e| e.to_string())?;
                    dst.write_all(&scratch[..take]).map_err(|e| e.to_string())?;
                    rem -= take;
                }
                i += 1;
                continue;
            }
            let run_start = i;
            let mut run_bytes = 0usize;
            while i < n && !matched[i] {
                let bl = block_len(i);
                if run_bytes > 0 && (run_bytes as u64) + (bl as u64) > max_range_bytes {
                    break;
                }
                run_bytes += bl;
                i += 1;
            }
            let byte_offset = (run_start as u64) * bsz;
            let mut data = None;
            let mut last_err = String::new();
            let mut range_unsupported = false;
            for _attempt in 0..6 {
                match fetch_range(url, byte_offset, run_bytes) {
                    Ok(buf) => {
                        let mut pos = 0usize;
                        let mut ok = true;
                        for bi in run_start..i {
                            let bl = block_len(bi);
                            if sha256_bytes(&buf[pos..pos + bl]) != blocks.hashes[bi] {
                                ok = false;
                                last_err = format!("block {} checksum mismatch", bi);
                                break;
                            }
                            pos += bl;
                        }
                        if ok {
                            data = Some(buf);
                            break;
                        }
                    }
                    Err(e) => {
                        if e.contains("instead of 206") {
                            range_unsupported = true;
                            last_err = e;
                            break;
                        }
                        last_err = e;
                    }
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if range_unsupported {
                return Err(format!("FALLBACK:{}", last_err));
            }
            let buf = data.ok_or_else(|| format!("block range {}..{} failed: {}", run_start, i, last_err))?;
            dst.write_all(&buf).map_err(|e| e.to_string())?;
            fetched_blocks += i - run_start;
            fetched_bytes += buf.len() as u64;
            progress(buf.len() as u64);
        }
        dst.flush().map_err(|e| e.to_string())?;
        Ok((fetched_blocks, fetched_bytes))
    })();

    drop(src);
    let (fetched_blocks, fetched_bytes) = match build {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            if let Some(reason) = e.strip_prefix("FALLBACK:") {
                return Ok(DeltaOutcome::FallbackFull(reason.to_string()));
            }
            return Err(e);
        }
    };

    let ok = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0) == size
        && sha256_file(&part).map(|h| h == sha).unwrap_or(false);
    if !ok {
        let _ = std::fs::remove_file(&part);
        return Err(tr("el archivo parcheado no coincide con el hash final", "patched file full checksum mismatch").into());
    }
    swap_file_into_place(&part, file)?;
    Ok(DeltaOutcome::Patched { reused_blocks, fetched_blocks, fetched_bytes })
}

fn mtime(file: &Path) -> u128 {
    std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)
}

fn sync_game(vault_key: &str, game_dir: &Path, patches: &[SlotPatch], progress: &dyn Fn(&str, f64)) -> Result<(), String> {
    let base = format!("{}/files/{}/", base_url(), vault_key);
    let key = list_key()?;
    sync_game_at(&base, key.as_ref(), game_dir, patches, progress)
}

fn sync_game_at(base: &str, key: Option<&[u8; 32]>, game_dir: &Path, patches: &[SlotPatch], progress: &dyn Fn(&str, f64)) -> Result<(), String> {
    let text = get_list_with(key, base, "manifest.txt", 30).map_err(|e| format!("{}: {}", tr("No se pudo leer la lista de archivos del servidor", "Could not read the server's file list"), e))?;
    let (vault, entries) = parse_manifest(&text);
    if entries.is_empty() {
        return Err(tr("El servidor no publicó la lista de archivos del juego.", "The server did not publish the list of game files.").into());
    }
    log(&format!("vault {}: {} files", vault, entries.len()));
    std::fs::create_dir_all(game_dir).map_err(|e| format!("{}:\n{}\n{}", tr("No se pudo crear la carpeta del juego", "Could not create the game folder"), game_dir.display(), e))?;

    let cache_file = game_dir.join(".grp-files");
    let mut cache: HashMap<String, String> = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(&cache_file) {
        for l in t.lines() {
            if let Some((k, v)) = l.split_once('\t') {
                cache.insert(k.to_string(), v.to_string());
            }
        }
    }
    let local = |e: &Entry| game_dir.join(e.path.replace('/', std::path::MAIN_SEPARATOR_STR));
    let mut need = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if i % 20 == 0 {
            progress(tr("Comprobando archivos del juego...", "Checking game files..."), i as f64 / entries.len() as f64);
        }
        let file = local(e);
        if !e.must_match && file.exists() {
            continue;
        }
        let size = std::fs::metadata(&file).map(|m| m.len()).ok();
        let mut same = false;
        if size == Some(e.size) {
            let key = format!("{}|{}|{}", e.size, mtime(&file), e.sha);
            if cache.get(&e.path) == Some(&key) {
                same = true;
            } else if sha256_file(&file).map(|h| h == e.sha).unwrap_or(false) || patched_equals(&file, &e.path, &e.sha, patches) {
                cache.insert(e.path.clone(), key);
                same = true;
            }
        }
        if !same {
            need.push(e);
        }
    }
    let total: u64 = need.iter().map(|e| e.size).sum();
    log(&format!("{} files to get, {} MB", need.len(), total >> 20));
    let save_cache = |cache: &HashMap<String, String>| {
        let text: String = cache.iter().map(|(k, v)| format!("{}\t{}\n", k, v)).collect();
        let _ = std::fs::write(&cache_file, text);
    };
    let urls: Vec<String> = need.iter().map(|e| format!("{}files/{}", base, e.path.split('/').map(escape).collect::<Vec<_>>().join("/"))).collect();
    let names: Vec<String> = need.iter().map(|e| local(e).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    let (tx, rx) = std::sync::mpsc::channel::<Fetched>();
    let result = std::thread::scope(|s| {
        let need = &need;
        let urls = &urls;
        let local = &local;
        s.spawn(move || fetch_all(need, urls, local, tx));
        let (mut done, mut fetched) = (0u64, 0u32);
        let mut got = vec![0u64; need.len()];
        let mut failure = None;
        for ev in rx {
            match ev {
                Fetched::Bytes(i, n) => {
                    got[i] += n;
                    done += n;
                    let shown = std::cmp::min(done, total);
                    let fraction = if total == 0 { 1.0 } else { shown as f64 / total as f64 };
                    progress(&format!("{} {}  ({} {} {} MB)", tr("Descargando", "Downloading"), names[i], shown >> 20, tr("de", "of"), total >> 20), fraction);
                }
                Fetched::File(i, note) => {
                    let e = need[i];
                    if let Some(note) = note {
                        log(&note);
                    }
                    done += e.size.saturating_sub(got[i]);
                    got[i] = e.size;
                    fetched += 1;
                    cache.insert(e.path.clone(), format!("{}|{}|{}", e.size, mtime(&local(e)), e.sha));
                }
                Fetched::Note(note) => log(&note),
                Fetched::Failed(err) => {
                    failure.get_or_insert(err);
                }
            }
        }
        match failure {
            Some(err) => Err(err),
            None => Ok(fetched),
        }
    });
    let fetched = match result {
        Ok(n) => n,
        Err(err) => {
            save_cache(&cache);
            log(&format!("sync failed: {}", err));
            return Err(err);
        }
    };
    save_cache(&cache);
    log(&format!("game folder ready: {} downloaded", fetched));
    Ok(())
}

enum Fetched {
    Bytes(usize, u64),
    File(usize, Option<String>),
    Note(String),
    Failed(String),
}

fn fetch_one(e: &Entry, url: &str, file: &Path, i: usize, tx: &std::sync::mpsc::Sender<Fetched>, whole_only: bool) -> Result<Option<String>, String> {
    let step = |n: u64| {
        let _ = tx.send(Fetched::Bytes(i, n));
    };
    if let (Some(bl), false) = (&e.blocks, whole_only) {
        if file.is_file() {
            match download_blocks(url, file, e.size, &e.sha, bl, &mut |n| step(n))? {
                DeltaOutcome::Patched { reused_blocks, fetched_blocks, fetched_bytes } => {
                    return Ok(Some(format!("{}: delta-patched ({} blocks reused, {} fetched, {} KB)", e.path, reused_blocks, fetched_blocks, fetched_bytes >> 10)));
                }
                DeltaOutcome::FallbackFull(why) => {
                    let _ = tx.send(Fetched::Note(format!("{}: delta fallback ({}), fetching full file", e.path, why)));
                }
            }
        }
    }
    if e.size >= 2 * SEGMENT_SIZE {
        match download_segmented(url, file, e.size, &e.sha, SEGMENT_SIZE, PARALLEL_DOWNLOADS, &step)? {
            SegmentedOutcome::Done => return Ok(None),
            SegmentedOutcome::RangeUnsupported(why) => {
                let _ = tx.send(Fetched::Note(format!("{}: segmented fallback ({}), fetching in one stream", e.path, why)));
            }
        }
    }
    download(url, file, e.size, &e.sha, &mut |n| step(n)).map(|_| None)
}

fn fetch_all(need: &[&Entry], urls: &[String], local: &(dyn Fn(&Entry) -> PathBuf + Sync), tx: std::sync::mpsc::Sender<Fetched>) {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let (small, large): (Vec<usize>, Vec<usize>) = (0..need.len()).partition(|&i| need[i].size < 2 * SEGMENT_SIZE || (need[i].blocks.is_some() && local(need[i]).is_file()));
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    std::thread::scope(|s| {
        for _ in 0..PARALLEL_DOWNLOADS {
            let tx = tx.clone();
            let (small, next, failed) = (&small, &next, &failed);
            s.spawn(move || loop {
                if failed.load(Ordering::Relaxed) {
                    return;
                }
                let Some(&i) = small.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
                match fetch_one(need[i], &urls[i], &local(need[i]), i, &tx, false) {
                    Ok(note) => {
                        let _ = tx.send(Fetched::File(i, note));
                    }
                    Err(err) => {
                        failed.store(true, Ordering::Relaxed);
                        let _ = tx.send(Fetched::Failed(err));
                        return;
                    }
                }
            });
        }
    });
    if failed.load(Ordering::Relaxed) {
        return;
    }
    for i in large {
        match fetch_one(need[i], &urls[i], &local(need[i]), i, &tx, true) {
            Ok(note) => {
                let _ = tx.send(Fetched::File(i, note));
            }
            Err(err) => {
                let _ = tx.send(Fetched::Failed(err));
                return;
            }
        }
    }
}

#[derive(Clone)]
pub struct SlotPatch {
    path: String,
    offset: u64,
    len: usize,
    file_size: u64,
    sha_orig: String,
    sha_new: String,
    orig: Vec<u8>,
    new: Vec<u8>,
}

fn sha256_bytes(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn get_bytes(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let resp = ureq::get(url).timeout(Duration::from_secs(30)).call().map_err(|e| e.to_string())?;
    let mut b = Vec::new();
    resp.into_reader().take(max).read_to_end(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_slot_line(line: &str) -> Option<SlotPatch> {
    let a: Vec<&str> = line.split_whitespace().collect();
    if a.len() != 6 || a[0].contains("..") || a[0].starts_with('/') || a[0].starts_with('\\') || a[0].contains(':') || !is_sha(a[4]) || !is_sha(a[5]) {
        return None;
    }
    let len: usize = a[2].parse().ok()?;
    if len == 0 || len > 1 << 24 {
        return None;
    }
    Some(SlotPatch { path: a[0].into(), offset: a[1].parse().ok()?, len, file_size: a[3].parse().ok()?, sha_orig: a[4].to_lowercase(), sha_new: a[5].to_lowercase(), orig: Vec::new(), new: Vec::new() })
}

fn fetch_slot_patches_from(vault_key: &str, listing: &str) -> Vec<SlotPatch> {
    let base = format!("{}/files/{}/client/ui/", base_url(), vault_key);
    let text = match get_list(&format!("{}/files/{}/", base_url(), vault_key), &format!("client/ui/{}", listing), 10) {
        Ok(t) => t,
        Err(e) => {
            log(&format!("ui patches: no client/ui/{} ({})", listing, e));
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Some(mut p) = parse_slot_line(line) else {
            log(&format!("ui patches: bad line in {}: {}", listing, line.chars().take(120).collect::<String>()));
            continue;
        };
        let fetch = |sha: &str| get_bytes(&format!("{}{}.bin", base, sha), p.len as u64 + 1).ok().filter(|b| b.len() == p.len && sha256_bytes(b) == sha);
        match (fetch(&p.sha_orig), fetch(&p.sha_new)) {
            (Some(o), Some(n)) => {
                p.orig = o;
                p.new = n;
                out.push(p);
            }
            _ => log(&format!("ui patches: the bytes of {} in {} could not be fetched or are wrong", p.path, listing)),
        }
    }
    out
}

#[derive(Debug, PartialEq)]
enum SlotState {
    Original,
    Patched,
    Other(String),
}

fn slot_state(file: &Path, p: &SlotPatch) -> SlotState {
    let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    if size != p.file_size {
        return SlotState::Other(format!("size {} instead of {}", size, p.file_size));
    }
    let mut b = vec![0u8; p.len];
    let read = std::fs::File::open(file).and_then(|mut f| {
        f.seek(SeekFrom::Start(p.offset))?;
        f.read_exact(&mut b)
    });
    if let Err(e) = read {
        return SlotState::Other(e.to_string());
    }
    match sha256_bytes(&b) {
        h if h == p.sha_orig => SlotState::Original,
        h if h == p.sha_new => SlotState::Patched,
        h => SlotState::Other(format!("unknown bytes ({})", &h[..12])),
    }
}

fn sha256_file_with_slots(file: &Path, reps: &[(u64, &[u8])]) -> std::io::Result<String> {
    let mut f = std::fs::File::open(file)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut at = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let end_chunk = at + n as u64;
        for &(offset, bytes) in reps {
            let end = offset + bytes.len() as u64;
            let (from, to) = (offset.max(at), end.min(end_chunk));
            if from < to {
                let (a, b) = ((from - at) as usize, (to - at) as usize);
                buf[a..b].copy_from_slice(&bytes[(from - offset) as usize..(to - offset) as usize]);
            }
        }
        h.update(&buf[..n]);
        at = end_chunk;
    }
    Ok(hex::encode(h.finalize()))
}

fn patched_equals(file: &Path, path: &str, sha: &str, patches: &[SlotPatch]) -> bool {
    let mut active: Vec<(u64, &[u8])> = Vec::new();
    for p in patches.iter().filter(|p| p.path == path) {
        if slot_state(file, p) == SlotState::Patched && !active.iter().any(|&(off, b)| off == p.offset && b.len() == p.len) {
            active.push((p.offset, &p.orig));
        }
    }
    if active.is_empty() {
        return false;
    }
    let ok = sha256_file_with_slots(file, &active).map(|h| h == sha).unwrap_or(false);
    if ok {
        log(&format!("{}: patched ({} UI slot(s)), otherwise as the vault has it", path, active.len()));
    }
    ok
}

fn apply_slot(file: &Path, p: &SlotPatch, on: bool) -> bool {
    let (to, what) = match (slot_state(file, p), on) {
        (SlotState::Original, true) => (&p.new, "class buttons put in"),
        (SlotState::Patched, false) => (&p.orig, "class buttons taken out, original bytes back"),
        (SlotState::Other(why), _) => {
            log(&format!("class buttons: {} left alone: {}", p.path, why));
            return false;
        }
        _ => return false,
    };
    let r = std::fs::OpenOptions::new().write(true).open(file).and_then(|mut f| {
        f.seek(SeekFrom::Start(p.offset))?;
        f.write_all(to)?;
        f.sync_all()
    });
    match r {
        Ok(()) => {
            log(&format!("{}: {}", p.path, what));
            true
        }
        Err(e) => {
            log(&format!("class buttons: could not write {}: {}", p.path, e));
            false
        }
    }
}

fn set_class_buttons(game_dir: &Path, patches: &[SlotPatch], on: bool) {
    let cache_file = game_dir.join(".grp-files");
    for p in patches {
        let file = game_dir.join(p.path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !apply_slot(&file, p, on) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&cache_file) else { continue };
        let lines: Vec<String> = text
            .lines()
            .map(|l| match l.split_once('\t') {
                Some((k, v)) if k == p.path => {
                    let sha = v.rsplit('|').next().unwrap_or("");
                    format!("{}\t{}|{}|{}", k, p.file_size, mtime(&file), sha)
                }
                _ => l.to_string(),
            })
            .collect();
        let _ = std::fs::write(&cache_file, lines.join("\n") + "\n");
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientMods {
    pub max_fps: Option<u32>,
    pub fov: Option<u32>,
    pub focal_length: bool,
    pub replay_ui: bool,
    pub ads_mult: Option<f32>,
    pub scope_mult: Option<f32>,
    pub side_keys: [String; 2],
    pub telemetry: bool,
}

const CLIENT_DLL: &str = "version.dll";
const CLIENT_INI: &str = "grp-client.ini";

fn parse_fov(s: &str) -> Option<u32> {
    let v = s.trim().replace(',', ".").parse::<f32>().ok()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    Some((v.round() as i32).clamp(70, 110) as u32)
}

fn parse_mult(s: &str) -> Option<f32> {
    let v = s.trim().replace(',', ".").parse::<f32>().ok()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    Some(v.clamp(0.1, 3.0))
}

pub fn parse_side_key(s: &str) -> String {
    const NAMED: [&str; 18] = [
        "Insert", "Delete", "Home", "End", "Prior", "Next", "Capital", "Grave", "Minus", "Equals", "LBracket", "RBracket",
        "Backslash", "Semicolon", "Apostrophe", "Comma", "Period", "Slash",
    ];
    let s = s.trim();
    let s = if s.len() > 4 && s[..4].eq_ignore_ascii_case("key_") { &s[4..] } else { s };
    let up = s.to_ascii_uppercase();
    let b = up.as_bytes();
    let known = match b {
        [c] => c.is_ascii_uppercase() || c.is_ascii_digit(),
        [b'F', d] => (b'1'..=b'9').contains(d),
        [b'F', b'1', d] => (b'0'..=b'2').contains(d),
        [b'N', b'U', b'M', b'P', b'A', b'D', d] => d.is_ascii_digit(),
        _ => false,
    };
    if known {
        return if b.len() == 7 { format!("Numpad{}", &up[6..]) } else { up };
    }
    NAMED.iter().find(|n| n.eq_ignore_ascii_case(s)).map(|n| n.to_string()).unwrap_or_default()
}

pub fn client_mods_on() -> bool {
    std::env::var_os("GRP_NO_CLIENT_MODS").is_none()
}

pub fn client_mods(on: bool, max_fps: &str, fov: &str, focal_length: bool, replay_ui: bool, ads_mult: &str, scope_mult: &str, side_keys: [&str; 2]) -> Option<ClientMods> {
    on.then(|| ClientMods {
        max_fps: max_fps.trim().parse().ok(),
        fov: parse_fov(fov),
        focal_length,
        replay_ui,
        ads_mult: parse_mult(ads_mult),
        scope_mult: parse_mult(scope_mult),
        side_keys: side_keys.map(parse_side_key),
        telemetry: true,
    })
}

fn format_client_ini(m: &ClientMods, old: &str) -> String {
    let max_fps = m.max_fps.map(|n| n.to_string()).unwrap_or_default();
    let fov = m.fov.map(|n| n.to_string()).unwrap_or_default();
    let focal = if m.focal_length { 1 } else { 0 };
    let ads = m.ads_mult.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "1.0".into());
    let scope = m.scope_mult.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "1.0".into());
    let managed = [
        ("MaxFps", max_fps),
        ("UnlockResolutions", "1".to_string()),
        ("UnlockMouseCap", "1".to_string()),
        ("Fov", fov),
        ("FocalLengthScaling", focal.to_string()),
        ("AdsMultiplier", ads),
        ("ScopeMultiplier", scope),
        ("SideButton1", m.side_keys[0].clone()),
        ("SideButton2", m.side_keys[1].clone()),
        ("ReplayUi", if m.replay_ui { "1" } else { "0" }.to_string()),
        ("Telemetry", if m.telemetry { "1" } else { "0" }.to_string()),
    ];
    merge_client_ini(old, &managed)
}

fn merge_client_ini(old: &str, managed: &[(&str, String)]) -> String {
    let lines: Vec<&str> = old.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut done = vec![false; managed.len()];
    let mut in_client = false;
    let mut seen_client = false;
    fn flush(out: &mut Vec<String>, managed: &[(&str, String)], done: &mut [bool]) {
        let mut at = out.len();
        while at > 0 && out[at - 1].trim().is_empty() {
            at -= 1;
        }
        let missing: Vec<String> = managed.iter().enumerate().filter(|(i, _)| !done[*i]).map(|(_, (k, v))| format!("{}={}", k, v)).collect();
        done.iter_mut().for_each(|d| *d = true);
        out.splice(at..at, missing);
    }
    for line in lines {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            if in_client {
                flush(&mut out, managed, &mut done);
            }
            in_client = t[1..t.len() - 1].trim().eq_ignore_ascii_case("Client");
            seen_client |= in_client;
            out.push(line.to_string());
            continue;
        }
        if in_client {
            if let Some((key, _)) = t.split_once('=') {
                if let Some(i) = managed.iter().position(|(k, _)| k.eq_ignore_ascii_case(key.trim())) {
                    if !done[i] {
                        done[i] = true;
                        out.push(format!("{}={}", managed[i].0, managed[i].1));
                    }
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if in_client {
        flush(&mut out, managed, &mut done);
    } else if !seen_client {
        while out.last().map_or(false, |l| l.trim().is_empty()) {
            out.pop();
        }
        out.push("[Client]".to_string());
        flush(&mut out, managed, &mut done);
    }
    out.iter().map(|l| format!("{}\r\n", l)).collect()
}

fn fetch_client_dll(vault_key: &str, dll: &Path) -> Result<(), String> {
    let name = dll.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let listing = format!("{}.txt", name.trim_end_matches(".dll"));
    let base = format!("{}/files/{}/client/", base_url(), vault_key);
    let text = get_list(&format!("{}/files/{}/", base_url(), vault_key), &format!("client/{}", listing), 10)?;
    let mut v = text.split_whitespace();
    let (sha, size) = match (v.next(), v.next().and_then(|s| s.parse::<u64>().ok())) {
        (Some(sha), Some(size)) if sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) => (sha.to_lowercase(), size),
        _ => return Err(format!("bad client/{}: {}", listing, text.chars().take(80).collect::<String>())),
    };
    if sha256_file(dll).map(|h| h == sha).unwrap_or(false) {
        return Ok(());
    }
    download(&format!("{}{}", base, name), dll, size, &sha, &mut |_| {})?;
    log(&format!("client {} {} installed", name, &sha[..12]));
    Ok(())
}

const WEAPON_STATS: &str = "grp-weapon-stats.txt";
const WEAPON_STATS_LIST: &str = "client/weapon-stats.txt";

fn fetch_weapon_stats(vault_key: &str, file: &Path) -> Result<bool, String> {
    fetch_weapon_stats_at(list_key()?.as_ref(), &format!("{}/files/{}/", base_url(), vault_key), file)
}

fn fetch_weapon_stats_at(key: Option<&[u8; 32]>, root: &str, file: &Path) -> Result<bool, String> {
    let text = get_list_with(key, root, WEAPON_STATS_LIST, 10)?;
    if std::fs::read(file).map(|b| b == text.as_bytes()).unwrap_or(false) {
        return Ok(false);
    }
    let part = PathBuf::from(format!("{}.part", file.display()));
    std::fs::write(&part, text.as_bytes()).map_err(|e| format!("{}: {}", part.display(), e))?;
    std::fs::rename(&part, file).map_err(|e| format!("{}: {}", file.display(), e))?;
    Ok(true)
}

fn set_client_mods(vault_key: Option<&str>, game_dir: &Path, mods: Option<ClientMods>, progress: &dyn Fn(&str, f64)) {
    let (dll, ini) = (game_dir.join(CLIENT_DLL), game_dir.join(CLIENT_INI));
    let Some(m) = mods else {
        log("client improvements off (GRP_NO_CLIENT_MODS)");
        remove_files("client improvements off", &[dll.clone(), ini, PathBuf::from(format!("{}.part", dll.display())), game_dir.join(WEAPON_STATS)]);
        return;
    };
    if let Some(key) = vault_key {
        progress(tr("Comprobando mejoras del cliente...", "Checking client improvements..."), -1.0);
        if let Err(e) = fetch_client_dll(key, &dll) {
            log(&format!("client dll not updated: {}", e));
        }
        match fetch_weapon_stats(key, &game_dir.join(WEAPON_STATS)) {
            Ok(true) => log("weapon stats file updated"),
            Ok(false) => {}
            Err(e) => log(&format!("weapon stats file not updated: {}", e)),
        }
    }
    let old = std::fs::read(&ini).map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string()).unwrap_or_default();
    let _ = std::fs::write(&ini, format_client_ini(&m, &old));
    let max_fps = m.max_fps.map(|n| n.to_string()).unwrap_or_else(|| "auto".into());
    let fov = m.fov.map(|n| n.to_string()).unwrap_or_else(|| "stock".into());
    log(&format!(
        "client improvements on: max fps {}, fov {}, focal {}, replay ui {}, ads {:.2}, scope {:.2}, side buttons '{}' '{}'",
        max_fps,
        fov,
        if m.focal_length { 1 } else { 0 },
        if m.replay_ui { 1 } else { 0 },
        m.ads_mult.unwrap_or(1.0),
        m.scope_mult.unwrap_or(1.0),
        m.side_keys[0],
        m.side_keys[1]
    ));
}

fn remove_files(why: &str, files: &[PathBuf]) {
    for f in files {
        match std::fs::remove_file(f) {
            Ok(()) => log(&format!("{}: removed {}", why, f.display())),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => log(&format!("could not remove {}: {}", f.display(), e)),
            Err(_) => {}
        }
    }
}

#[cfg(windows)]
const DXVK_DLL: &str = "d3d9.dll";
#[cfg(windows)]
const DXVK_LICENSE: &str = "DXVK-LICENSE.txt";
#[cfg(windows)]
const DXVK_LOG: &str = "GhostReconPhantoms_d3d9.log";
#[cfg(any(windows, test))]
const DXVK_PRESENTING: &str = "Presenter: Actual swapchain properties";

#[cfg(windows)]
fn dxvk_files(game_dir: &Path) -> [PathBuf; 3] {
    [game_dir.join(DXVK_DLL), game_dir.join(format!("{}.part", DXVK_DLL)), game_dir.join(DXVK_LICENSE)]
}

#[cfg(windows)]
fn set_dxvk(vault_key: Option<&str>, game_dir: &Path, on: bool, progress: &dyn Fn(&str, f64)) {
    let dll = game_dir.join(DXVK_DLL);
    if dll.is_file() && !is_dxvk_file(&dll) {
        log(&format!("{} is not DXVK (the player's own?): left as it is, the launcher does not place DXVK", dll.display()));
        return;
    }
    if !on {
        remove_files("vulkan (dxvk) off", &dxvk_files(game_dir));
        return;
    }
    progress(tr("Comprobando Vulkan...", "Checking Vulkan..."), -1.0);
    let device = match vulkan_ready() {
        Ok(device) => device,
        Err(why) => {
            log(&format!("dxvk not used, the game runs on Direct3D 9: {}", why));
            remove_files("dxvk not used", &dxvk_files(game_dir));
            return;
        }
    };
    log(&format!("vulkan ok: {}", device));
    let dll = game_dir.join(DXVK_DLL);
    if let Some(key) = vault_key {
        if let Err(e) = fetch_client_dll(key, &dll) {
            log(&format!("dxvk not updated: {}", e));
        }
    }
    if dll.is_file() {
        let _ = std::fs::write(game_dir.join(DXVK_LICENSE), include_str!("../../third-party/DXVK-LICENSE.txt"));
        log("dxvk on: the game runs on Vulkan");
    } else {
        log("dxvk on but there is no d3d9.dll: the game runs on Direct3D 9");
    }
}

#[cfg(windows)]
fn vulkan_ready() -> Result<String, String> {
    match std::env::var("GRP_VULKAN_CHECK").as_deref() {
        Ok("pass") => return Ok("not checked (GRP_VULKAN_CHECK=pass)".into()),
        Ok("fail") => return Err("not checked (GRP_VULKAN_CHECK=fail)".into()),
        _ => {}
    }
    let loader = windows_dir().join("SysWOW64").join("vulkan-1.dll");
    if !loader.is_file() {
        return Err(format!("no 32-bit Vulkan loader ({})", loader.display()));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg("--vulkan-check")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("the Vulkan check did not start: {}", e))?;
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the Vulkan check did not finish in 20 s".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    let out = out.trim();
    match out.strip_prefix("ok ") {
        Some(device) if status.success() => Ok(device.to_string()),
        _ if out.is_empty() => Err(format!("the Vulkan check failed ({})", status)),
        _ => Err(out.trim_start_matches("no ").to_string()),
    }
}

#[cfg(any(windows, test))]
const VK_API_1_3: u32 = (1 << 22) | (3 << 12);
#[cfg(any(windows, test))]
const DXVK_EXTENSIONS: [&str; 6] =
    ["VK_KHR_swapchain", "VK_EXT_robustness2", "VK_KHR_maintenance5", "VK_KHR_maintenance6", "VK_KHR_load_store_op_none", "VK_EXT_depth_clip_enable"];
#[cfg(any(windows, test))]
const VK_DEVICE_TYPE_CPU: i32 = 4;

#[cfg(any(windows, test))]
fn vk_version(v: u32) -> String {
    format!("{}.{}.{}", (v >> 22) & 0x7f, (v >> 12) & 0x3ff, v & 0xfff)
}

#[cfg(any(windows, test))]
fn dxvk_device_problem(api_version: u32, device_type: i32, extensions: &[String]) -> Option<String> {
    if device_type == VK_DEVICE_TYPE_CPU {
        return Some("software renderer".into());
    }
    if api_version < VK_API_1_3 {
        return Some(format!("Vulkan {}, DXVK needs 1.3", vk_version(api_version)));
    }
    let missing: Vec<&str> = DXVK_EXTENSIONS.into_iter().filter(|e| !extensions.iter().any(|x| x == e)).collect();
    (!missing.is_empty()).then(|| format!("no {}", missing.join(", ")))
}

#[cfg(windows)]
pub fn vulkan_probe() -> Result<String, String> {
    use std::ffi::{c_char, c_void, CStr};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type Handle = *mut c_void;
    #[repr(C)]
    struct AppInfo {
        s_type: i32,
        next: *const c_void,
        app_name: *const c_char,
        app_version: u32,
        engine_name: *const c_char,
        engine_version: u32,
        api_version: u32,
    }
    #[repr(C)]
    struct InstanceInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        app: *const AppInfo,
        layer_count: u32,
        layers: *const *const c_char,
        extension_count: u32,
        extensions: *const *const c_char,
    }
    #[repr(C)]
    struct ExtensionProperties {
        name: [c_char; 256],
        spec_version: u32,
    }
    type GetInstanceProcAddr = unsafe extern "system" fn(Handle, *const c_char) -> *const c_void;
    type EnumerateInstanceVersion = unsafe extern "system" fn(*mut u32) -> i32;
    type CreateInstance = unsafe extern "system" fn(*const InstanceInfo, *const c_void, *mut Handle) -> i32;
    type DestroyInstance = unsafe extern "system" fn(Handle, *const c_void);
    type EnumeratePhysicalDevices = unsafe extern "system" fn(Handle, *mut u32, *mut Handle) -> i32;
    type GetPhysicalDeviceProperties = unsafe extern "system" fn(Handle, *mut u64);
    type EnumerateDeviceExtensionProperties = unsafe extern "system" fn(Handle, *const c_char, *mut u32, *mut ExtensionProperties) -> i32;

    let name = |raw: &[c_char]| unsafe { CStr::from_ptr(raw.as_ptr()) }.to_string_lossy().into_owned();
    unsafe {
        let wide: Vec<u16> = "vulkan-1.dll".encode_utf16().chain(Some(0)).collect();
        let lib = LoadLibraryW(wide.as_ptr());
        if lib.is_null() {
            return Err("no Vulkan driver (vulkan-1.dll did not load)".into());
        }
        let gipa: GetInstanceProcAddr = match GetProcAddress(lib, c"vkGetInstanceProcAddr".as_ptr().cast()) {
            Some(f) => std::mem::transmute(f),
            None => return Err("vulkan-1.dll has no vkGetInstanceProcAddr".into()),
        };
        let get = |instance: Handle, f: &CStr| -> Result<*const c_void, String> {
            let p = gipa(instance, f.as_ptr());
            if p.is_null() {
                Err(format!("the Vulkan loader has no {}", f.to_string_lossy()))
            } else {
                Ok(p)
            }
        };
        let enumerate_version: EnumerateInstanceVersion = std::mem::transmute(get(null_mut(), c"vkEnumerateInstanceVersion").map_err(|_| "Vulkan 1.0 loader, DXVK needs 1.3".to_string())?);
        let mut loader = 0u32;
        enumerate_version(&mut loader);
        if loader < VK_API_1_3 {
            return Err(format!("Vulkan {} loader, DXVK needs 1.3", vk_version(loader)));
        }
        let app = AppInfo { s_type: 0, next: null(), app_name: c"GRPLauncher".as_ptr(), app_version: 0, engine_name: null(), engine_version: 0, api_version: VK_API_1_3 };
        let info = InstanceInfo { s_type: 1, next: null(), flags: 0, app: &app, layer_count: 0, layers: null(), extension_count: 0, extensions: null() };
        let create: CreateInstance = std::mem::transmute(get(null_mut(), c"vkCreateInstance")?);
        let mut instance: Handle = null_mut();
        let r = create(&info, null(), &mut instance);
        if r != 0 {
            return Err(format!("vkCreateInstance failed ({})", r));
        }
        let result = (|| -> Result<String, String> {
            let enumerate: EnumeratePhysicalDevices = std::mem::transmute(get(instance, c"vkEnumeratePhysicalDevices")?);
            let properties: GetPhysicalDeviceProperties = std::mem::transmute(get(instance, c"vkGetPhysicalDeviceProperties")?);
            let extensions_of: EnumerateDeviceExtensionProperties = std::mem::transmute(get(instance, c"vkEnumerateDeviceExtensionProperties")?);
            let mut count = 0u32;
            enumerate(instance, &mut count, null_mut());
            let mut devices: Vec<Handle> = vec![null_mut(); count as usize];
            enumerate(instance, &mut count, devices.as_mut_ptr());
            devices.truncate(count as usize);
            let mut skipped = Vec::new();
            for d in devices {
                let mut p = [0u64; 128];
                properties(d, p.as_mut_ptr());
                let bytes = std::slice::from_raw_parts(p.as_ptr().cast::<u8>(), 1024);
                let api = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
                let kind = i32::from_le_bytes(bytes[16..20].try_into().unwrap());
                let device = format!("{} (Vulkan {})", name(std::slice::from_raw_parts(bytes[20..].as_ptr().cast::<c_char>(), 256)), vk_version(api));
                let mut n = 0u32;
                extensions_of(d, null(), &mut n, null_mut());
                let mut list: Vec<ExtensionProperties> = (0..n).map(|_| ExtensionProperties { name: [0; 256], spec_version: 0 }).collect();
                extensions_of(d, null(), &mut n, list.as_mut_ptr());
                let names: Vec<String> = list.iter().take(n as usize).map(|e| name(&e.name)).collect();
                match dxvk_device_problem(api, kind, &names) {
                    None => return Ok(device),
                    Some(why) => skipped.push(format!("{}: {}", device, why)),
                }
            }
            Err(if skipped.is_empty() { "no Vulkan device".into() } else { skipped.join("; ") })
        })();
        if let Ok(destroy) = get(instance, c"vkDestroyInstance") {
            std::mem::transmute::<*const c_void, DestroyInstance>(destroy)(instance, null());
        }
        result
    }
}

#[cfg(any(windows, test))]
fn dxvk_failure(dxvk_log: Option<&str>) -> Option<String> {
    let Some(text) = dxvk_log else { return Some("DXVK wrote no log".into()) };
    if text.contains(DXVK_PRESENTING) {
        return None;
    }
    Some(text.lines().find(|l| l.starts_with("err:")).map(|l| l.trim().to_string()).unwrap_or_else(|| "DXVK never showed a frame".into()))
}

#[cfg(windows)]
const DXVK_FAILED: &str = "El juego no pudo abrirse con Vulkan (DXVK) en este equipo. Se desactivó «Vulkan (DXVK)» en Ajustes \
para usar DirectX 9. Pulsa Jugar de nuevo.";
#[cfg(windows)]
const DXVK_FAILED_EN: &str = "The game failed to launch with Vulkan (DXVK) on this PC. “Vulkan (DXVK)” has been turned off in \
Settings so it will use DirectX 9 instead. Press Play again.";

#[cfg(not(windows))]
fn prefix_d3d9(prefix: &Path) -> String {
    let file = prefix.join("drive_c").join("windows").join("syswow64").join("d3d9.dll");
    let kind = std::fs::read(&file).map(|b| d3d9_kind(&b).to_string()).unwrap_or_else(|e| format!("unreadable ({})", e));
    let wined3d = std::env::var("PROTON_USE_WINED3D").map(|v| format!(", PROTON_USE_WINED3D={}", v)).unwrap_or_default();
    format!("{} ({}){}", kind, file.display(), wined3d)
}

#[cfg(windows)]
fn is_dxvk_file(dll: &Path) -> bool {
    std::fs::read(dll).map(|b| d3d9_kind(&b) == D3D9_DXVK).unwrap_or(false)
}

const D3D9_DXVK: &str = "DXVK (Vulkan)";

fn d3d9_kind(dll: &[u8]) -> &'static str {
    let has = |s: &[u8]| dll.windows(s.len()).any(|w| w == s);
    if has(b"Wine builtin DLL") {
        "WineD3D (Wine's own d3d9, not DXVK)"
    } else if has(b"dxvk") {
        D3D9_DXVK
    } else {
        "unknown d3d9.dll"
    }
}

pub struct PlayOptions {
    pub sync: bool,
    pub width: u32,
    pub height: u32,
    pub windowed: bool,
    pub mouse_sens: Option<f32>,
    pub client: Option<ClientMods>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub dxvk: bool,
    pub class_buttons: bool,
    pub killcam: bool,
    pub tunnel: bool,
    pub run: bool,
}

pub fn parse_mouse_sens(s: &str) -> Option<f32> {
    let v = s.trim().replace(',', ".").parse::<f32>().ok()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    Some(v.clamp(0.001, 10.0))
}

fn patch_mouse_sensitivity(text: &str, sens: f32) -> String {
    let entry = format!("MouseSensitivity={:.6}", sens);
    let mut lines: Vec<String> = text.lines().map(|l| l.trim_end_matches('\r').to_string()).collect();
    let mut replaced = false;
    for l in &mut lines {
        if l.trim_start().get(..17).map(|p| p.eq_ignore_ascii_case("MouseSensitivity=")).unwrap_or(false) {
            *l = entry.clone();
            replaced = true;
            break;
        }
    }
    if !replaced {
        if let Some(pos) = lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[Parameter]")) {
            lines.insert(pos + 1, entry);
        } else {
            lines.push("[Parameter]".into());
            lines.push(entry);
        }
    }
    lines.join("\r\n") + "\r\n"
}

fn set_mouse_sensitivity(game_dir: &Path, sens: Option<f32>) {
    let Some(v) = sens else { return };
    let file = game_dir.join("KeyMappingsPC.ini");
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(_) => return,
    };
    let _ = std::fs::write(&file, patch_mouse_sensitivity(&text, v));
    log(&format!("mouse sensitivity {:.6}", v));
}

fn set_resolution(game_dir: &Path, o: &PlayOptions) {
    if o.width == 0 || o.height == 0 {
        return;
    }
    let file = game_dir.join("GraphicSettings.ini");
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(_) => return,
    };
    let o = &PlayOptions { windowed: o.windowed || cfg!(target_os = "linux"), client: o.client.clone(), ..*o };
    let mut seen = [false; 3];
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = l.trim_end_matches('\r');
            if l.starts_with("DisplayWidth=") {
                seen[0] = true;
                format!("DisplayWidth={}", o.width)
            } else if l.starts_with("DisplayHeight=") {
                seen[1] = true;
                format!("DisplayHeight={}", o.height)
            } else if l.starts_with("Windowed=") {
                seen[2] = true;
                format!("Windowed={}", if o.windowed { 1 } else { 0 })
            } else {
                l.to_string()
            }
        })
        .collect();
    if !seen[0] {
        lines.push(format!("DisplayWidth={}", o.width));
    }
    if !seen[1] {
        lines.push(format!("DisplayHeight={}", o.height));
    }
    if !seen[2] {
        lines.push(format!("Windowed={}", if o.windowed { 1 } else { 0 }));
    }
    let _ = std::fs::write(&file, lines.join("\r\n") + "\r\n");
    log(&format!("resolution {}x{}{}", o.width, o.height, if o.windowed { " windowed" } else { "" }));
}

pub fn play(name: &str, password: &str, remember: bool, game_dir: &Path, o: &PlayOptions, progress: &dyn Fn(&str, f64), playing: &dyn Fn()) -> Result<(), String> {
    progress(tr("Iniciando sesión...", "Signing in..."), -1.0);
    let owned: Vec<String> = if password.is_empty() {
        match resume_kept(name)? {
            Some(a) => {
                log(&format!("signed in as {} (kept session)", a[1]));
                a
            }
            None => return Err(tr("Tu sesión guardada terminó. Escribe tu contraseña.", "Your saved session ended. Enter your password.").into()),
        }
    } else {
        let answer = login(name, password, remember);
        let a: Vec<String> = answer.split(' ').map(String::from).collect();
        if a.len() < 3 || a[0] != "OK" {
            log(&format!("login refused: {}", if answer.starts_with("OK") { "bad answer" } else { answer.as_str() }));
            return Err(explain(&answer));
        }
        log(&format!("signed in as {}", a[1]));
        remember_session(&a[1], &a[2]);
        if remember && a.len() >= 5 {
            if kept().is_some_and(|(n, _)| !n.eq_ignore_ascii_case(&a[1])) {
                sign_out_quietly();
            }
            save_kept(&a[1], &a[4]);
        } else if kept_for(&a[1]).is_some() {
            sign_out_quietly();
        }
        a
    };
    let mut a: Vec<&str> = owned.iter().map(String::as_str).collect();
    a.truncate(4);
    if a.len() == 4 && a[3] == "-" {
        a.truncate(3);
    }
    crate::crash::send_soon(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string(), Duration::from_secs(5));
    crate::telemetry::send_soon(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string(), Duration::from_secs(8), Some(std::time::SystemTime::now()));
    crate::integrity::send_soon(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string(), Duration::from_secs(10), Some(std::time::SystemTime::now()));
    let class_patches = if o.sync && a.len() >= 4 { fetch_slot_patches_from(a[3], "ui.txt") } else { Vec::new() };
    let profile_patches = if o.sync && a.len() >= 4 { fetch_slot_patches_from(a[3], "ui-profile.txt") } else { Vec::new() };
    let mut all_patches: Vec<SlotPatch> = Vec::with_capacity(class_patches.len() + profile_patches.len());
    all_patches.extend(class_patches.iter().cloned());
    all_patches.extend(profile_patches.iter().cloned());
    if o.sync && a.len() >= 4 {
        sync_game(a[3], game_dir, &all_patches, progress)?;
    }
    if !game_dir.join(GAME_EXE).is_file() {
        return Err(format!("{}:\n{}", tr("No se encontró el ejecutable del juego en", "Game executable not found at"), game_dir.join(GAME_EXE).display()));
    }
    set_resolution(game_dir, o);
    set_mouse_sensitivity(game_dir, o.mouse_sens);
    let vault_key = if o.sync { a.get(3).copied() } else { None };
    let _ = sync_killcam_pref(a[1], a[2], o.killcam);
    let client = o.client.clone().map(|mut m| { m.telemetry = crate::telemetry::on(); m });
    let mods_off = client.is_none();
    set_client_mods(vault_key, game_dir, client, progress);
    #[cfg(windows)]
    set_dxvk(vault_key, game_dir, o.dxvk, progress);
    set_class_buttons(game_dir, &class_patches, o.class_buttons);
    set_class_buttons(game_dir, &profile_patches, o.client.is_some());
    if !o.run {
        log("prepared, not started (--prepare-only)");
        return Ok(());
    }
    if mods_off {
        log("not started: client improvements off (GRP_NO_CLIENT_MODS)");
        return Err(tr("Las mejoras del cliente son obligatorias para jugar.", "Client improvements are required to play.").to_string());
    }
    let started = std::time::SystemTime::now();
    let crash_run = crate::crash::run_id(started);
    let integrity_watch = crate::integrity::Watcher::start(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string());
    let attester = crate::attest::Attester::start(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string());
    let r = run_game(game_dir, &format!("{}.{}", a[1], a[2]), o.tunnel, &crash_run, progress, playing);
    crate::crash::note_exit(game_dir, started, LAST_EXIT.load(std::sync::atomic::Ordering::Relaxed), &crash_run, a[1]);
    attester.finish();
    integrity_watch.finish();
    let r = match r {
        Ok(()) if crate::crash::video_memory_failure(game_dir, started) => {
            log("game closed: out of video memory");
            Err(tr(
                "El juego se cerró porque se quedó sin memoria de vídeo. Baja la calidad de las texturas y la resolución en las opciones del juego. En Linux, usa Proton en lugar de Wine a secas (o DXVK).",
                "The game closed because it ran out of video memory. Lower the texture quality and the resolution in the game's options. On Linux, use Proton rather than plain Wine (or DXVK).",
            )
            .to_string())
        }
        other => other,
    };
    crate::crash::send_soon(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string(), Duration::from_secs(5));
    crate::telemetry::send_soon(game_dir.to_path_buf(), a[1].to_string(), a[2].to_string(), Duration::from_secs(5), None);
    r
}

pub static LAST_EXIT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(windows)]
const DX_DLLS: [&str; 2] = ["d3dx9_43.dll", "xinput1_3.dll"];

#[cfg(windows)]
fn dx_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("GRP_DX_CHECK") {
        return PathBuf::from(dir);
    }
    let windows = windows_dir();
    let wow = windows.join("SysWOW64");
    if wow.is_dir() {
        wow
    } else {
        windows.join("System32")
    }
}

#[cfg(windows)]
fn windows_dir() -> PathBuf {
    std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

#[cfg(windows)]
fn ensure_directx(game_dir: &Path, progress: &dyn Fn(&str, f64)) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    let dir = dx_dir();
    let missing: Vec<&str> = DX_DLLS.into_iter().filter(|f| !dir.join(f).is_file()).collect();
    if missing.is_empty() || INSTALLED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let setup = game_dir.join("DXRedist").join("DXSETUP.exe");
    log(&format!("directx: {} missing in {}", missing.join(", "), dir.display()));
    if !setup.is_file() {
        return Err(format!("{} ({}) {}:\n{}", tr("Falta DirectX 9", "DirectX 9 is missing"), missing.join(", "), tr("y su instalador no está en la carpeta del juego", "and its installer is not in the game folder"), setup.display()));
    }
    progress(tr("Instalando DirectX 9 (solo la primera vez)... Si Windows ofrece instalar .NET Framework 3.5, puedes omitirlo.", "Installing DirectX 9 (first launch only)... If Windows offers to install .NET Framework 3.5, you can skip it."), -1.0);
    let by_hand = format!("{}:\n{}", tr("Para instalarlo manualmente, ejecuta DXSETUP.exe en la carpeta DXRedist del juego y vuelve a pulsar Jugar", "To install it manually, run DXSETUP.exe inside the game's DXRedist folder and press Play again"), setup.display());
    match run_elevated(&setup, "/silent") {
        Ok(0) => {
            log("directx: DXSETUP finished");
            INSTALLED.store(true, Ordering::Relaxed);
            Ok(())
        }
        Ok(code) => {
            log(&format!("directx: DXSETUP exit code {}", code));
            Err(format!("{} ({}). {}\n{}", tr("La instalación de DirectX 9 falló", "DirectX 9 installation failed"), code as i32, tr("El juego no puede iniciarse sin él.", "The game cannot start without it."), by_hand))
        }
        Err(windows_sys::Win32::Foundation::ERROR_CANCELLED) => {
            log("directx: UAC prompt declined");
            Err(format!("{}\n{}", tr("El juego necesita DirectX 9 y su instalación pide permiso de administrador. Vuelve a pulsar Jugar y acepta el aviso de Windows.", "The game requires DirectX 9, which needs administrator permission to install. Press Play again and accept the Windows prompt."), by_hand))
        }
        Err(e) => {
            log(&format!("directx: DXSETUP did not start, error {}", e));
            Err(format!("{} (error {}).\n{}", tr("No se pudo abrir el instalador de DirectX 9", "Could not open the DirectX 9 installer"), e, by_hand))
        }
    }
}

#[cfg(windows)]
fn run_elevated(exe: &Path, args: &str) -> Result<u32, u32> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide("runas".as_ref());
    let file = wide(exe.as_os_str());
    let params = wide(args.as_ref());
    let dir = wide(exe.parent().unwrap_or(exe).as_os_str());
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.lpDirectory = dir.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(GetLastError());
        }
        if info.hProcess.is_null() {
            return Err(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn start_tunnel(account: &str, session: &str, enabled: bool) -> Option<grp_tunnel::client::ClientRelay> {
    let c = config();
    if !enabled {
        return None;
    }
    let ports = match grp_tunnel::parse_ports(&c.tunnel_ports) {
        Ok(p) => p,
        Err(e) => {
            log(&format!("tunnel off: tunnelports={} ({})", c.tunnel_ports, e));
            return None;
        }
    };
    use std::net::ToSocketAddrs;
    let Some(server) = (c.server.as_str(), c.tunnel_port).to_socket_addrs().ok().and_then(|mut a| a.next()) else {
        log(&format!("tunnel off: {} does not resolve", c.server));
        return None;
    };
    let mut cfg = grp_tunnel::client::ClientConfig::new(server, &ports);
    if !c.tunnel_key.is_empty() && !matches!(c.tunnel_key.as_str(), "none" | "off") {
        match grp_tunnel::noise::parse_key_hex(&c.tunnel_key) {
            Ok(pk) => {
                cfg.suite = std::sync::Arc::new(grp_tunnel::noise::NoiseNkClient::new(pk, session.as_bytes().to_vec()));
            }
            Err(e) => {
                log(&format!("tunnel off: bad tunnelkey ({})", e));
                return None;
            }
        }
    }
    cfg.label = account.to_string();
    cfg.log = std::sync::Arc::new(|s: &str| log(s));
    match grp_tunnel::client::ClientRelay::start(cfg) {
        Ok(relay) => {
            log(&format!("tunnel on: the game talks to 127.0.0.1, carried to {}", server));
            Some(relay)
        }
        Err(e) => {
            log(&format!("tunnel not available ({}): the game goes straight to the server", e));
            None
        }
    }
}

fn wine_app_overrides(dxvk: bool, shader_compiler: bool) -> [(&'static str, Option<&'static str>); 4] {
    let native = |on: bool| if on { Some("native,builtin") } else { None };
    [("version", Some("native,builtin")), ("d3d9", native(dxvk)), ("d3dcompiler_43", native(shader_compiler)), ("d3dx9_43", native(shader_compiler))]
}

#[cfg_attr(not(windows), allow(dead_code))]
struct ShaderDll {
    cab: &'static str,
    member: &'static str,
    file: &'static str,
    sha256: &'static str,
}

#[cfg_attr(not(windows), allow(dead_code))]
const SHADER_DLLS: [ShaderDll; 2] = [
    ShaderDll { cab: "Jun2010_D3DCompiler_43_x86.cab", member: "D3DCompiler_43.dll", file: "d3dcompiler_43.dll", sha256: "2f23182ec6f4889397ac4bf03d62536136c5bdba825c7d2c4ef08c827f3a8a1c" },
    ShaderDll { cab: "Jun2010_d3dx9_43_x86.cab", member: "d3dx9_43.dll", file: "d3dx9_43.dll", sha256: "0b28546be22c71834501f7d7185ede5d79742457331c7ee09efc14490dd64f5f" },
];

#[cfg_attr(not(windows), allow(dead_code))]
fn place_shader_compiler(game_dir: &Path) -> Result<(), String> {
    for d in &SHADER_DLLS {
        let to = game_dir.join(d.file);
        if sha256_file(&to).is_ok_and(|h| h == d.sha256) {
            continue;
        }
        let cab_path = game_dir.join("DXRedist").join(d.cab);
        let part = game_dir.join(format!("{}.part", d.file));
        let extracted = (|| -> Result<(), String> {
            let mut cab = cab::Cabinet::new(std::fs::File::open(&cab_path).map_err(|e| format!("{}: {}", cab_path.display(), e))?).map_err(|e| format!("{}: {}", d.cab, e))?;
            let mut reader = cab.read_file(d.member).map_err(|e| format!("{} in {}: {}", d.member, d.cab, e))?;
            let mut out = std::fs::File::create(&part).map_err(|e| format!("{}: {}", part.display(), e))?;
            std::io::copy(&mut reader, &mut out).map_err(|e| format!("{} from {}: {}", d.member, d.cab, e))?;
            Ok(())
        })();
        let checked = extracted.and_then(|()| match sha256_file(&part) {
            Ok(h) if h == d.sha256 => std::fs::rename(&part, &to).map_err(|e| format!("{}: {}", to.display(), e)),
            Ok(h) => Err(format!("{} from {} has sha256 {}", d.member, d.cab, h)),
            Err(e) => Err(format!("{}: {}", part.display(), e)),
        });
        if let Err(e) = checked {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn set_wine_app_overrides(dxvk: bool, shader_compiler: bool) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
    let wide = |t: &str| -> Vec<u16> { t.encode_utf16().chain(Some(0)).collect() };
    let sub = wide(&format!("Software\\Wine\\AppDefaults\\{}\\DllOverrides", GAME_EXE));
    let mut key: HKEY = std::ptr::null_mut();
    let status = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, std::ptr::null(), &mut key, std::ptr::null_mut()) };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW {}", status));
    }
    let mut failed = None;
    for (dll, value) in wine_app_overrides(dxvk, shader_compiler) {
        let name = wide(dll);
        let status = match value {
            Some(v) => {
                let data = wide(v);
                unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) }
            }
            None => match unsafe { RegDeleteValueW(key, name.as_ptr()) } {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                other => other,
            },
        };
        if status != ERROR_SUCCESS {
            failed = Some(format!("{}: {}", dll, status));
        }
    }
    unsafe { RegCloseKey(key) };
    failed.map_or(Ok(()), Err)
}

#[cfg(windows)]
pub(crate) fn wine_version() -> Option<String> {
    use std::ffi::{c_char, CStr};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    type WineGetVersion = unsafe extern "C" fn() -> *const c_char;
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if ntdll.is_null() {
            return None;
        }
        let f = GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast())?;
        let get: WineGetVersion = std::mem::transmute(f);
        let v = get();
        Some(if v.is_null() { "?".to_string() } else { CStr::from_ptr(v).to_string_lossy().into_owned() })
    }
}

#[cfg(windows)]
pub fn run_game(game_dir: &Path, session: &str, tunnel_on: bool, crash_run: &str, progress: &dyn Fn(&str, f64), playing: &dyn Fn()) -> Result<(), String> {
    ensure_directx(game_dir, progress)?;
    let dxvk = is_dxvk_file(&game_dir.join(DXVK_DLL));
    let dxvk_log = game_dir.join(DXVK_LOG);
    if dxvk {
        let _ = std::fs::remove_file(&dxvk_log);
    }
    crate::pipe::start(session.to_string());
    std::thread::sleep(Duration::from_millis(500));
    progress(tr("Iniciando el juego...", "Launching the game..."), -1.0);
    let c = config();
    let (hist_user, hist_token) = session.split_once('.').unwrap_or((session, ""));
    let tunnel = start_tunnel(hist_user, session, tunnel_on);
    let (sandbox, lobby_port) = match &tunnel {
        Some(t) => ("127.0.0.1".to_string(), t.local_port(c.port).unwrap_or(c.port)),
        None => (c.server.clone(), c.port),
    };
    let mut cmd = std::process::Command::new(game_dir.join(GAME_EXE));
    cmd.current_dir(game_dir)
        .env("GRP_CRASH_RUN", crash_run)
        .arg("/ForceDefaultSandbox=true")
        .arg(format!("/Sandbox={}", sandbox))
        .arg(format!("/Port={}", lobby_port))
        .arg(format!("/OnlineAccessKey={}", c.access_key))
        .arg(format!("/language={}", c.language));
    if !hist_user.is_empty() && !hist_token.is_empty() {
        cmd.env("GRP_HISTORY_URL", base_url()).env("GRP_HISTORY_USER", hist_user).env("GRP_HISTORY_TOKEN", hist_token);
    }
    if let Some(wine) = wine_version() {
        let shader_compiler = match place_shader_compiler(game_dir) {
            Ok(()) => true,
            Err(e) => {
                log(&format!("shader compiler not placed ({}): shaders missing from the cache show red under Wine", e));
                false
            }
        };
        match set_wine_app_overrides(dxvk, shader_compiler) {
            Ok(()) => log(&format!("running under Wine {}: {} loads version.dll{}{} from its folder (AppDefaults DllOverrides)", wine, GAME_EXE, if dxvk { ", d3d9.dll" } else { "" }, if shader_compiler { ", d3dcompiler_43.dll and d3dx9_43.dll" } else { "" })),
            Err(e) => log(&format!("running under Wine {}: AppDefaults DllOverrides not written ({}), Wine may load its own version.dll", wine, e)),
        }
    }
    let _port_hold = if std::env::var_os("GRP_KEEP_3074").is_some() { None } else {
        match std::net::UdpSocket::bind(("0.0.0.0", 3074)) {
            Ok(sock) => { log("UDP 3074 held while the game runs: it takes another port"); Some(sock) }
            Err(e) => { log(&format!("UDP 3074 not held ({}): the game takes what it finds", e)); None }
        }
    };
    let mut child = cmd.spawn().map_err(|e| {
            log(&format!("game start failed: {}", e));
            format!("{}: {}", tr("No se pudo iniciar el juego", "Could not launch the game"), e)
        })?;
    log(&format!("game started, pid {}, on {}", child.id(), if dxvk { "Vulkan (DXVK)" } else { "Direct3D 9" }));
    progress(tr("En juego. Esta ventana volverá cuando cierres el juego.", "In game. This window will return when you close the game."), -1.0);
    playing();
    let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
    log(&format!("game exited, code {}", code));
    LAST_EXIT.store(code, std::sync::atomic::Ordering::Relaxed);
    if let Some(t) = tunnel {
        t.stop();
    }
    if dxvk {
        let text = std::fs::read(&dxvk_log).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        if let Some(why) = dxvk_failure(text.as_deref()) {
            log(&format!("dxvk failed ({}): switched off, the next start uses Direct3D 9", why));
            remove_files("dxvk failed", &dxvk_files(game_dir));
            save_settings(&[("dxvk", "0".into())]);
            return Err(tr(DXVK_FAILED, DXVK_FAILED_EN).into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
const UMU_URL: &str = "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar";
#[cfg(not(windows))]
const UMU_SHA: &str = "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851";
#[cfg(not(windows))]
const UMU_SIZE: u64 = 430080;

#[cfg(not(windows))]
fn find_in_path(name: &str, path: Option<std::ffi::OsString>) -> Option<PathBuf> {
    std::env::split_paths(&path?).map(|d| d.join(name)).find(|f| f.is_file())
}

#[cfg(not(windows))]
fn ensure_umu_at(dir: &Path, url: &str, size: u64, sha: &str, path: Option<std::ffi::OsString>, progress: &dyn Fn(&str, f64)) -> Result<PathBuf, String> {
    if let Some(found) = find_in_path("umu-run", path.clone()) {
        return Ok(found);
    }
    let fail = |e: String| format!("{}: {}", tr("No se pudo instalar umu-run", "Could not install umu-run"), e);
    if find_in_path("python3", path).is_none() {
        return Err(fail(tr("umu-run necesita python3; instálalo con el gestor de paquetes de tu distribución", "umu-run needs python3; install it with your distribution's package manager").into()));
    }
    let exe = dir.join("umu").join("umu-run");
    let stamp = dir.join("umu.sha256");
    if exe.is_file() && std::fs::read_to_string(&stamp).map(|t| t.trim() == sha).unwrap_or(false) {
        return Ok(exe);
    }
    std::fs::create_dir_all(dir).map_err(|e| fail(e.to_string()))?;
    let tar = dir.join("umu-zipapp.tar");
    let mut done = 0u64;
    download(url, &tar, size, sha, &mut |n| {
        done += n;
        progress(tr("Descargando umu-run...", "Downloading umu-run..."), done as f64 / size.max(1) as f64);
    })
    .map_err(fail)?;
    let _ = std::fs::remove_dir_all(dir.join("umu"));
    let status = std::process::Command::new("tar").arg("xf").arg(&tar).arg("-C").arg(dir).status().map_err(|e| fail(e.to_string()))?;
    let _ = std::fs::remove_file(&tar);
    if !status.success() || !exe.is_file() {
        return Err(fail(format!("tar: {}", status)));
    }
    std::fs::write(&stamp, sha).map_err(|e| fail(e.to_string()))?;
    log(&format!("umu-run installed in {}", exe.display()));
    Ok(exe)
}

#[cfg(not(windows))]
pub fn run_game(game_dir: &Path, session: &str, tunnel_on: bool, crash_run: &str, progress: &dyn Fn(&str, f64), playing: &dyn Fn()) -> Result<(), String> {
    progress(tr("Preparando Proton...", "Preparing Proton..."), -1.0);
    let helper = share_dir().join("GRPLauncher.exe");
    let _ = std::fs::create_dir_all(share_dir());
    let no_helper = |e: String| format!("{}: {}", tr("No se pudo descargar el componente de Windows", "Could not download the Windows helper"), e);
    match get_list(&format!("{}/", base_url()), "launcher/version.txt", 10) {
        Ok(published) => {
            let want = published.split_whitespace().nth(1).unwrap_or("").to_lowercase();
            if !is_sha(&want) {
                return Err(no_helper("launcher/version.txt names no hash".into()));
            }
            if sha256_file(&helper).map(|h| h != want).unwrap_or(true) {
                let url = format!("{}/launcher/GRPLauncher.exe", base_url());
                let fields: Vec<&str> = published.split_whitespace().collect();
                let size = published_size(&fields, &url).map_err(no_helper)?;
                let mut done = 0u64;
                download(&url, &helper, size, &want, &mut |n| {
                    done += n;
                    progress(tr("Descargando el componente de Windows...", "Downloading the Windows helper..."), done as f64 / size.max(1) as f64);
                })
                .map_err(no_helper)?;
            }
        }
        Err(e) if helper.is_file() => log(&format!("windows helper not checked ({}), using the one here", e)),
        Err(e) => return Err(no_helper(e)),
    }
    let ini = exe_dir().join("launcher.ini");
    if ini.is_file() {
        let _ = std::fs::copy(&ini, share_dir().join("launcher.ini"));
    }
    let c = config();
    let prefix = if c.prefix.is_empty() { share_dir().join("prefix") } else { PathBuf::from(&c.prefix) };
    let win = |p: &Path| format!("Z:{}", p.to_string_lossy().replace('/', "\\"));
    let (hist_user, hist_token) = session.split_once('.').unwrap_or((session, ""));
    let umu = ensure_umu_at(&share_dir().join("umu"), UMU_URL, UMU_SIZE, UMU_SHA, std::env::var_os("PATH"), progress)?;
    progress(tr("Iniciando el juego...", "Launching the game..."), -1.0);
    let mut cmd = std::process::Command::new(&umu);
    cmd.env("WINEPREFIX", &prefix)
        .env("GRP_CRASH_RUN", crash_run)
        .env("GAMEID", "umu-default")
        .env("PROTONPATH", &c.proton)
        .env("WINEDLLOVERRIDES", "version=n,b")
        .arg(&helper)
        .arg("--session")
        .arg(session)
        .arg("--gamedir")
        .arg(win(game_dir));
    if !hist_user.is_empty() && !hist_token.is_empty() {
        cmd.env("GRP_HISTORY_URL", base_url()).env("GRP_HISTORY_USER", hist_user).env("GRP_HISTORY_TOKEN", hist_token);
    }
    if tunnel_on || c.tunnel {
        cmd.env("GRP_TUNNEL", "1");
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {}", tr("No se pudo ejecutar umu-run (¿está instalado?)", "Could not run umu-run (is it installed?)"), e))?;
    log(&format!("{} started, pid {}, prefix {}", umu.display(), child.id(), prefix.display()));
    progress(tr("En juego. Esta ventana volverá cuando cierres el juego.", "In game. This window will return when you close the game."), -1.0);
    playing();
    let running = std::sync::atomic::AtomicBool::new(true);
    let code = std::thread::scope(|s| {
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            s.spawn(|| fullscreen_on_hyprland(&running));
        }
        let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
        running.store(false, std::sync::atomic::Ordering::Relaxed);
        code
    });
    log(&format!("umu-run exited, code {}", code));
    LAST_EXIT.store(code, std::sync::atomic::Ordering::Relaxed);
    log(&format!("d3d9 in the prefix: {}", prefix_d3d9(&prefix)));
    Ok(())
}

#[cfg(not(windows))]
fn fullscreen_on_hyprland(running: &std::sync::atomic::AtomicBool) {
    let hyprctl = |args: &[&str]| std::process::Command::new("hyprctl").args(args).output().ok();
    let mut seen = std::collections::HashSet::new();
    while running.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        let Some(out) = hyprctl(&["clients", "-j"]) else { return };
        let clients: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
        for c in clients.iter().filter(|c| c["title"] == "Ghost Recon Phantoms" && c["xwayland"] == true) {
            let Some(address) = c["address"].as_str() else { continue };
            if !seen.insert(address.to_string()) || c["fullscreen"] != 0 {
                continue;
            }
            let lua = format!("hl.dsp.window.fullscreen({{ mode = \"fullscreen\", action = \"set\", window = \"address:{}\" }})", address);
            let classic = format!("dispatch focuswindow address:{}; dispatch fullscreenstate 2 2", address);
            let ok = |o: Option<std::process::Output>| o.map(|o| o.status.success()).unwrap_or(false);
            let done = ok(hyprctl(&["dispatch", &lua])) || ok(hyprctl(&["--batch", &classic]));
            log(&format!("hyprland fullscreen {}: {}", address, if done { "ok" } else { "failed" }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_wine_the_game_loads_our_version_dll_and_dxvk_from_its_folder() {
        let n = Some("native,builtin");
        assert_eq!(wine_app_overrides(false, false), [("version", n), ("d3d9", None), ("d3dcompiler_43", None), ("d3dx9_43", None)]);
        assert_eq!(wine_app_overrides(true, true), [("version", n), ("d3d9", n), ("d3dcompiler_43", n), ("d3dx9_43", n)]);
    }

    #[test]
    fn under_wine_the_shader_compiler_comes_out_of_the_games_directx_cabs() {
        let Some(redist) = std::env::var_os("GRP_TEST_DXREDIST") else { return };
        let dir = std::env::temp_dir().join(format!("grp-shader-dlls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("DXRedist")).unwrap();
        for d in &SHADER_DLLS {
            std::fs::copy(Path::new(&redist).join(d.cab), dir.join("DXRedist").join(d.cab)).unwrap();
        }
        std::fs::write(dir.join("d3dx9_43.dll"), b"stale").unwrap();
        place_shader_compiler(&dir).unwrap();
        for d in &SHADER_DLLS {
            assert_eq!(sha256_file(&dir.join(d.file)).unwrap(), d.sha256);
            assert!(!dir.join(format!("{}.part", d.file)).exists());
        }
        std::fs::remove_file(dir.join("DXRedist").join(SHADER_DLLS[0].cab)).unwrap();
        place_shader_compiler(&dir).unwrap();
        std::fs::remove_file(dir.join(SHADER_DLLS[0].file)).unwrap();
        assert!(place_shader_compiler(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn slot_fixture(name: &str) -> (PathBuf, SlotPatch) {
        let dir = std::env::temp_dir().join(format!("grp-slot-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let data: Vec<u8> = (0..4096u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(dir.join("Yeti.big"), &data).unwrap();
        let orig = data[1000..1100].to_vec();
        let new: Vec<u8> = orig.iter().map(|b| b ^ 0x5a).collect();
        let p = SlotPatch { path: "Yeti.big".into(), offset: 1000, len: 100, file_size: 4096, sha_orig: sha256_bytes(&orig), sha_new: sha256_bytes(&new), orig, new };
        (dir, p)
    }

    const TEST_KEY: &str = "f455a99c0820637797bdd6a348cfba01e963919cf01336895b8811f030f7c8be";
    const TEST_SIG: &str = "720d7df2fec26f48b2342aebe031299669eaaceb14060f869ab2fffe381de84d5f84834b03739e96e4b1da44088e6ea9c7a069ea5f59a9dbcdf6c69cad203209";

    fn test_key() -> [u8; 32] {
        let mut k = [0u8; 32];
        hex::decode_to_slice(TEST_KEY, &mut k).unwrap();
        k
    }

    #[test]
    fn a_list_signed_by_the_publisher_is_believed() {
        assert_eq!(verify_list(&test_key(), "launcher/version.txt", b"24 abc\n", TEST_SIG), Ok(()));
        assert_eq!(verify_list(&test_key(), "launcher/version.txt", b"24 abc\n", &format!("{}\n", TEST_SIG)), Ok(()));
    }

    #[test]
    fn a_changed_list_a_list_in_another_place_or_another_key_is_refused() {
        let k = test_key();
        assert!(verify_list(&k, "launcher/version.txt", b"25 abc\n", TEST_SIG).is_err());
        assert!(verify_list(&k, "launcher/version-linux.txt", b"24 abc\n", TEST_SIG).is_err());
        assert!(verify_list(&k, "launcher/version.txt", b"24 abc\n", &TEST_SIG.replace('7', "8")).is_err());
        assert!(verify_list(&k, "launcher/version.txt", b"24 abc\n", "").is_err());
        assert!(verify_list(&k, "launcher/version.txt", b"24 abc\n", "<html>404</html>").is_err());
        let mut other = [0u8; 32];
        hex::decode_to_slice(HOME_SIGN_KEY, &mut other).unwrap();
        assert!(verify_list(&other, "launcher/version.txt", b"24 abc\n", TEST_SIG).is_err());
    }

    #[test]
    fn class_buttons_go_in_once_and_come_out_to_the_original_bytes() {
        let (dir, p) = slot_fixture("cycle");
        let file = dir.join("Yeti.big");
        let before = sha256_file(&file).unwrap();
        assert_eq!(slot_state(&file, &p), SlotState::Original);
        assert!(apply_slot(&file, &p, true));
        assert_eq!(slot_state(&file, &p), SlotState::Patched);
        assert!(!apply_slot(&file, &p, true));
        assert!(patched_equals(&file, "Yeti.big", &before, std::slice::from_ref(&p)));
        assert!(!patched_equals(&file, "Yeti.big", &"0".repeat(64), std::slice::from_ref(&p)));
        assert!(apply_slot(&file, &p, false));
        assert_eq!(sha256_file(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiple_non_overlapping_slots_validate_together() {
        let (dir, p1) = slot_fixture("multi");
        let file = dir.join("Yeti.big");
        let data = std::fs::read(&file).unwrap();
        let before = sha256_file(&file).unwrap();
        let orig2 = data[2400..2560].to_vec();
        let new2: Vec<u8> = orig2.iter().map(|b| b ^ 0xa5).collect();
        let p2 = SlotPatch { path: "Yeti.big".into(), offset: 2400, len: 160, file_size: 4096, sha_orig: sha256_bytes(&orig2), sha_new: sha256_bytes(&new2), orig: orig2, new: new2 };
        let both = [p1.clone(), p2.clone()];
        assert!(apply_slot(&file, &p1, true));
        assert!(patched_equals(&file, "Yeti.big", &before, &both));
        assert!(apply_slot(&file, &p2, true));
        assert!(patched_equals(&file, "Yeti.big", &before, &both));
        assert!(apply_slot(&file, &p1, false));
        assert!(patched_equals(&file, "Yeti.big", &before, &both));
        assert!(apply_slot(&file, &p2, false));
        assert_eq!(sha256_file(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn class_buttons_leave_a_file_with_other_bytes_or_size_alone() {
        let (dir, p) = slot_fixture("other");
        let file = dir.join("Yeti.big");
        let mut data = std::fs::read(&file).unwrap();
        data[1050] ^= 1;
        std::fs::write(&file, &data).unwrap();
        assert!(matches!(slot_state(&file, &p), SlotState::Other(_)));
        assert!(!apply_slot(&file, &p, true));
        assert_eq!(std::fs::read(&file).unwrap(), data);
        data.push(0);
        std::fs::write(&file, &data).unwrap();
        assert!(!apply_slot(&file, &p, true));
        assert_eq!(std::fs::read(&file).unwrap(), data);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ui_txt_lines_are_checked() {
        let sha = "a".repeat(64);
        assert!(parse_slot_line(&format!("Yeti.big 702001816 92688 2769768168 {} {}", sha, sha)).is_some());
        assert!(parse_slot_line(&format!("../x 1 2 3 {} {}", sha, sha)).is_none());
        assert!(parse_slot_line(&format!("Yeti.big 1 0 3 {} {}", sha, sha)).is_none());
        assert!(parse_slot_line("Yeti.big 1 2 3 nothex nothex").is_none());
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn dxvk_takes_a_vulkan_1_3_gpu_with_its_extensions() {
        assert_eq!(dxvk_device_problem(VK_API_1_3 + 280, 2, &names(&DXVK_EXTENSIONS)), None);
    }

    #[test]
    fn dxvk_skips_old_drivers_software_renderers_and_missing_extensions() {
        let all = names(&DXVK_EXTENSIONS);
        assert_eq!(dxvk_device_problem((1 << 22) | (2 << 12) | 203, 2, &all).unwrap(), "Vulkan 1.2.203, DXVK needs 1.3");
        assert_eq!(dxvk_device_problem(VK_API_1_3, VK_DEVICE_TYPE_CPU, &all).unwrap(), "software renderer");
        let without = names(&["VK_KHR_swapchain", "VK_EXT_robustness2", "VK_KHR_maintenance5", "VK_KHR_load_store_op_none", "VK_EXT_depth_clip_enable"]);
        assert_eq!(dxvk_device_problem(VK_API_1_3, 1, &without).unwrap(), "no VK_KHR_maintenance6");
    }

    #[test]
    fn a_run_counts_as_working_once_dxvk_presented() {
        let log = "info:  DXVK: v3.1.1\ninfo:  Presenter: Actual swapchain properties:\ninfo:    Format:       VK_FORMAT_B8G8R8A8_UNORM\n";
        assert_eq!(dxvk_failure(Some(log)), None);
    }

    #[test]
    fn a_run_without_a_frame_counts_as_failed() {
        assert_eq!(dxvk_failure(None).unwrap(), "DXVK wrote no log");
        let log = "info:  Game: GhostReconPhantoms.exe\ninfo:  DXVK: v3.1.1\nerr:   Failed to load vulkan-1 library.\n";
        assert_eq!(dxvk_failure(Some(log)).unwrap(), "err:   Failed to load vulkan-1 library.");
        assert_eq!(dxvk_failure(Some("info:  DXVK: v3.1.1\n")).unwrap(), "DXVK never showed a frame");
    }

    #[test]
    fn tells_dxvk_from_wined3d() {
        assert_eq!(d3d9_kind(b"MZ\x90\0Wine builtin DLL\0..."), "WineD3D (Wine's own d3d9, not DXVK)");
        assert_eq!(d3d9_kind(b"MZ\x90\0...dxvk-cache..."), "DXVK (Vulkan)");
        assert_eq!(d3d9_kind(b"MZ\x90\0"), "unknown d3d9.dll");
    }

    #[test]
    fn client_ini_keeps_what_the_launcher_does_not_manage() {
        let m = client_mods(true, "144", "", false, false, "", "", ["", ""]).unwrap();
        let old = "; mine\r\n[Other]\r\nMaxFps=1\r\n[client]\r\nviewerbar=0\r\nmaxfps=60\r\nReplayToggle=F5\r\nMAXFPS=75\r\nReplayUi=1\r\n\r\n[Tail]\r\nx=y\r\n";
        let new = format_client_ini(&m, old);
        assert_eq!(
            new,
            "; mine\r\n[Other]\r\nMaxFps=1\r\n[client]\r\nviewerbar=0\r\nMaxFps=144\r\nReplayToggle=F5\r\nReplayUi=0\r\nUnlockResolutions=1\r\nUnlockMouseCap=1\r\nFov=\r\nFocalLengthScaling=0\r\nAdsMultiplier=1.0\r\nScopeMultiplier=1.0\r\nSideButton1=\r\nSideButton2=\r\nTelemetry=1\r\n\r\n[Tail]\r\nx=y\r\n"
        );
        assert_eq!(format_client_ini(&m, &new), new, "a second pass changes nothing");
        let lf = format_client_ini(&m, "[Other]\nz=1\n");
        assert!(lf.starts_with("[Other]\r\nz=1\r\n[Client]\r\nMaxFps=144\r\n") && !lf.replace("\r\n", "").contains('\n'));
        assert_eq!(format_client_ini(&m, ""), format_client_ini(&m, "\r\n"));
    }

    #[test]
    fn formats_client_ini_with_phase2_options() {
        let m = client_mods(true, "144", "100", true, true, "1,25", "0.75", ["f", "Key_numpad1"]).unwrap();
        assert_eq!(m.max_fps, Some(144));
        assert_eq!(m.fov, Some(100));
        assert!(m.focal_length);
        assert!(m.replay_ui);
        assert_eq!(m.ads_mult, Some(1.25));
        assert_eq!(m.scope_mult, Some(0.75));
        assert_eq!(
            format_client_ini(&m, ""),
            "[Client]\r\nMaxFps=144\r\nUnlockResolutions=1\r\nUnlockMouseCap=1\r\nFov=100\r\nFocalLengthScaling=1\r\nAdsMultiplier=1.25\r\nScopeMultiplier=0.75\r\nSideButton1=F\r\nSideButton2=Numpad1\r\nReplayUi=1\r\nTelemetry=1\r\n"
        );
        let def = client_mods(true, "", "", false, true, "", "", ["", "F13\r\nMaxFps=1"]).unwrap();
        assert_eq!(
            format_client_ini(&def, ""),
            "[Client]\r\nMaxFps=\r\nUnlockResolutions=1\r\nUnlockMouseCap=1\r\nFov=\r\nFocalLengthScaling=0\r\nAdsMultiplier=1.0\r\nScopeMultiplier=1.0\r\nSideButton1=\r\nSideButton2=\r\nReplayUi=1\r\nTelemetry=1\r\n"
        );
        assert_eq!(client_mods(false, "144", "100", true, true, "1.5", "0.5", ["F", "C"]), None);
        assert_eq!(parse_killcam_pref(r#"{"killcam":false,"auto_disabled":true,"reason":"slow"}"#), Some(false));
        assert_eq!(parse_killcam_pref(r#"{"killcam":true}"#), Some(true));
        assert_eq!(parse_killcam_pref("ERR path"), None);
        let prev = std::env::var_os("GRP_NO_CLIENT_MODS");
        std::env::remove_var("GRP_NO_CLIENT_MODS");
        assert!(client_mods_on());
        std::env::set_var("GRP_NO_CLIENT_MODS", "1");
        assert!(!client_mods_on());
        match prev {
            Some(v) => std::env::set_var("GRP_NO_CLIENT_MODS", v),
            None => std::env::remove_var("GRP_NO_CLIENT_MODS"),
        }
        for (given, kept) in [("q", "Q"), ("5", "5"), ("F9", "F9"), ("f12", "F12"), ("F0", ""), ("F13", ""), ("prior", "Prior"), ("Key_Home", "Home"), ("NUMPAD0", "Numpad0"), ("Escape", ""), ("QQ", "")] {
            assert_eq!(parse_side_key(given), kept, "{}", given);
        }
    }

    #[test]
    fn parses_mouse_sensitivity_and_clamps() {
        assert_eq!(parse_mouse_sens(""), None);
        assert_eq!(parse_mouse_sens("0"), None);
        assert_eq!(parse_mouse_sens("-0.5"), None);
        assert_eq!(parse_mouse_sens("abc"), None);
        assert_eq!(parse_mouse_sens("0,129154"), Some(0.129154));
        assert_eq!(parse_mouse_sens("0.0001"), Some(0.001));
        assert_eq!(parse_mouse_sens("25"), Some(10.0));
    }

    #[test]
    fn patches_keymappings_sensitivity_preserving_bindings() {
        let sample = "[Button Mappings 0]\r\nMove Forward=Key_W\r\n[Parameter]\r\nAimToggleable=0\r\nMouseSensitivity=0.600000\r\nInvertMouseYAxis=0\r\n[Input Set Selection]\r\nInputSetNumber=0\r\n";
        let out = patch_mouse_sensitivity(sample, 0.129154);
        assert_eq!(
            out,
            "[Button Mappings 0]\r\nMove Forward=Key_W\r\n[Parameter]\r\nAimToggleable=0\r\nMouseSensitivity=0.129154\r\nInvertMouseYAxis=0\r\n[Input Set Selection]\r\nInputSetNumber=0\r\n"
        );
        let no_key = "[Parameter]\r\nAimToggleable=0\r\n";
        assert_eq!(patch_mouse_sensitivity(no_key, 0.25), "[Parameter]\r\nMouseSensitivity=0.250000\r\nAimToggleable=0\r\n");
        let no_section = "[Button Mappings 0]\r\nMove Forward=Key_W\r\n";
        assert_eq!(
            patch_mouse_sensitivity(no_section, 0.5),
            "[Button Mappings 0]\r\nMove Forward=Key_W\r\n[Parameter]\r\nMouseSensitivity=0.500000\r\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn self_update_takes_only_a_version_list_the_publisher_signed() {
        use ed25519_dalek::{Signer, SigningKey};
        use std::net::TcpListener;
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("grp-signed-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("GRPLauncher");
        std::fs::write(&exe, b"#!/bin/sh\necho old\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let payload = b"#!/bin/sh\nexit 0\n".to_vec();
        let list = format!("23 {} {}\n", hex::encode(Sha256::digest(&payload)), payload.len());
        let publisher = SigningKey::from_bytes(&[7u8; 32]);
        let key = publisher.verifying_key().to_bytes();
        let sign = |who: &SigningKey, name: &str| hex::encode(who.sign(format!("{}\n{}", name, list).as_bytes()).to_bytes());

        let serve = |sig: Option<String>| -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let (list, payload) = (list.clone(), payload.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let mut req = [0u8; 1024];
                    let n = stream.read(&mut req).unwrap_or(0);
                    let line = String::from_utf8_lossy(&req[..n]).to_string();
                    let (status, body): (&str, Vec<u8>) = if line.starts_with("GET /launcher/version-linux.txt.sig") {
                        match &sig {
                            Some(s) => ("200 OK", s.clone().into_bytes()),
                            None => ("404 Not Found", Vec::new()),
                        }
                    } else if line.starts_with("GET /launcher/version-linux.txt") {
                        ("200 OK", list.clone().into_bytes())
                    } else {
                        ("200 OK", payload.clone())
                    };
                    let _ = stream.write_all(format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", status, body.len()).as_bytes());
                    let _ = stream.write_all(&body);
                }
            });
            base
        };
        let update = |base: &str| self_update_at(base, Some(&key), &exe, 22, "version-linux.txt", "GRPLauncher-linux", &[]);
        let untouched = || std::fs::read(&exe).unwrap() == b"#!/bin/sh\necho old\n";

        assert!(!update(&serve(None)) && untouched());
        assert!(!update(&serve(Some(sign(&SigningKey::from_bytes(&[8u8; 32]), "launcher/version-linux.txt")))) && untouched());
        assert!(!update(&serve(Some(sign(&publisher, "launcher/version.txt")))) && untouched());
        assert!(update(&serve(Some(sign(&publisher, "launcher/version-linux.txt")))));
        assert_eq!(std::fs::read(&exe).unwrap(), payload);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_interrupted_launcher_update_resumes_where_it_stopped() {
        use std::net::TcpListener;

        let dir = std::env::temp_dir().join(format!("grp-resume-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("GRPLauncher");
        std::fs::write(&exe, b"old").unwrap();
        let payload: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let half = payload.len() / 2;
        std::fs::write(dir.join("GRPLauncher.new.part"), &payload[..half]).unwrap();
        let list = format!("23 {} {}\n", hex::encode(Sha256::digest(&payload)), payload.len());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen_c = std::sync::Arc::clone(&seen);
        let served = payload.clone();
        std::thread::spawn(move || {
            let payload = served;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut req = [0u8; 2048];
                let n = stream.read(&mut req).unwrap_or(0);
                let text = String::from_utf8_lossy(&req[..n]).to_string();
                seen_c.lock().unwrap().push(text.clone());
                if text.starts_with("GET /launcher/version-linux.txt") {
                    let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", list.len(), list).as_bytes());
                } else if let Some(from) = text.lines().find_map(|l| l.strip_prefix("Range: bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok()) {
                    let body = &payload[from..];
                    let _ = stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", from, payload.len() - 1, payload.len(), body.len()).as_bytes());
                    let _ = stream.write_all(body);
                } else {
                    let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len()).as_bytes());
                    let _ = stream.write_all(&payload);
                }
            }
        });
        let u = pending_update_at(&base, None, &exe, 22, "version-linux.txt", "GRPLauncher-linux").expect("an update");
        assert_eq!(u.size, payload.len() as u64);
        let mut reported = 0u64;
        u.fetch(&mut |n| reported += n).unwrap();
        assert_eq!(reported, payload.len() as u64);
        assert_eq!(std::fs::read(dir.join("GRPLauncher.new")).unwrap(), payload);
        let binary: Vec<String> = seen.lock().unwrap().iter().filter(|r| r.starts_with("GET /launcher/GRPLauncher-linux")).cloned().collect();
        assert_eq!(binary.len(), 1);
        assert!(binary[0].contains(&format!("Range: bytes={}-", half)), "{}", binary[0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn self_update_replaces_and_runs_linux_binary() {
        use std::net::TcpListener;
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("grp-self-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("GRPLauncher");
        let marker = dir.join("ran.txt");
        std::fs::write(&exe, b"#!/bin/sh\necho old\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        let payload = format!("#!/bin/sh\nprintf '%s' \"$1\" > \"{}\"\n", marker.display()).into_bytes();
        let good_sha = hex::encode(Sha256::digest(&payload));

        let serve = |ver_body: String, bin_body: Vec<u8>, requests: usize| -> (String, std::thread::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let handle = std::thread::spawn(move || {
                for _ in 0..requests {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut req = [0u8; 1024];
                    let n = stream.read(&mut req).unwrap_or(0);
                    let line = String::from_utf8_lossy(&req[..n]);
                    let body: &[u8] = if line.starts_with("GET /launcher/version-linux.txt") {
                        ver_body.as_bytes()
                    } else {
                        &bin_body
                    };
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(body);
                }
            });
            (base, handle)
        };

        let (base, h) = serve(format!("22 {} {}\n", good_sha, payload.len()), payload.clone(), 1);
        assert!(!self_update_at(&base, None, &exe, 22, "version-linux.txt", "GRPLauncher-linux", &[]));
        h.join().unwrap();

        let (base, h) = serve(format!("23 {} {}\n", "0".repeat(64), payload.len()), payload.clone(), 2);
        assert!(!self_update_at(&base, None, &exe, 22, "version-linux.txt", "GRPLauncher-linux", &[]));
        h.join().unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"#!/bin/sh\necho old\n");
        assert!(!dir.join("GRPLauncher.new").exists());

        let (base, h) = serve(format!("23 {} {}\n", good_sha, payload.len()), payload.clone(), 2);
        assert!(self_update_at(&base, None, &exe, 22, "version-linux.txt", "GRPLauncher-linux", &["updated-ok".into()]));
        h.join().unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), payload);
        assert_eq!(std::fs::read(dir.join("GRPLauncher.old")).unwrap(), b"#!/bin/sh\necho old\n");
        assert_ne!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o111, 0);
        for _ in 0..40 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "updated-ok");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_blocks(data: &[u8], block_size: u64) -> BlockList {
        let hashes = data.chunks(block_size as usize).map(sha256_bytes).collect();
        BlockList { block_size, hashes }
    }

    #[test]
    fn parses_manifest_block_lines_and_ignores_malformed_ones() {
        let h0 = "a".repeat(64);
        let h1 = "b".repeat(64);
        let h2 = "c".repeat(64);
        let full = "d".repeat(64);
        let manifest = format!(
            "vault 1764000000\n\
             b 4096 {h0}\n\
             d {full} 100 GraphicSettings.ini\n\
             b 100 {h0}\n\
             f {full} 10000 Yeti.big\n\
             b 4096 {h0} {h1} {h2}\n\
             f {full} 5000 BadCount.bin\n\
             b 4096 {h0}\n\
             f {full} 5000 BadHex.bin\n\
             b 4096 {h0} not-a-sha\n"
        );
        let (vault, entries) = parse_manifest(&manifest);
        assert_eq!(vault, "1764000000");
        assert_eq!(entries.len(), 4);
        assert!(entries[0].blocks.is_none());
        assert_eq!(
            entries[1].blocks,
            Some(BlockList { block_size: 4096, hashes: vec![h0.clone(), h1.clone(), h2.clone()] })
        );
        assert!(entries[2].blocks.is_none());
        assert!(entries[3].blocks.is_none());
    }

    fn serve_vault(
        manifest: String,
        sig: Option<String>,
        file_bytes: Vec<u8>,
        honor_range: bool,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let req_log = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = text.lines().next().unwrap_or("").to_string();
                let range_hdr = text.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("range").then(|| v.trim().to_string())
                });
                req_log.lock().unwrap().push(format!("{} | {:?}", first, range_hdr));
                if first.starts_with("GET /manifest.txt.sig ") {
                    let (st, b) = match &sig {
                        Some(s) => ("200 OK", s.as_bytes()),
                        None => ("404 Not Found", &[][..]),
                    };
                    let _ = stream.write_all(format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", st, b.len()).as_bytes());
                    let _ = stream.write_all(b);
                } else if first.starts_with("GET /manifest.txt ") {
                    let b = manifest.as_bytes();
                    let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                    let _ = stream.write_all(b);
                } else if honor_range && range_hdr.is_some() {
                    let spec = range_hdr.unwrap();
                    let spec = spec.strip_prefix("bytes=").unwrap_or("");
                    let (s, e) = spec.split_once('-').unwrap_or(("0", ""));
                    let start: usize = s.parse().unwrap_or(0);
                    let end: usize = if e.is_empty() {
                        file_bytes.len().saturating_sub(1)
                    } else {
                        std::cmp::min(e.parse().unwrap_or(0), file_bytes.len().saturating_sub(1))
                    };
                    let slice = &file_bytes[start..=end];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        start,
                        end,
                        file_bytes.len(),
                        slice.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(slice);
                } else {
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", file_bytes.len());
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&file_bytes);
                }
            }
        });
        (base, requests)
    }

    fn serve_weapon_stats(body: String, sig: Option<String>) -> String {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let first = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
                let found = if first.starts_with("GET /client/weapon-stats.txt.sig ") { sig.clone() }
                            else if first.starts_with("GET /client/weapon-stats.txt ") { Some(body.clone()) } else { None };
                let (st, b) = match &found { Some(t) => ("200 OK", t.as_bytes().to_vec()), None => ("404 Not Found", Vec::new()) };
                let _ = stream.write_all(format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", st, b.len()).as_bytes());
                let _ = stream.write_all(&b);
            }
        });
        base
    }

    #[test]
    fn the_weapon_stats_file_is_written_only_with_the_publishers_signature() {
        use ed25519_dalek::{Signer, SigningKey};
        let dir = std::env::temp_dir().join(format!("grp-weapon-stats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(WEAPON_STATS);
        let signer = SigningKey::from_bytes(&[7u8; 32]);
        let key = signer.verifying_key().to_bytes();
        let body = "V 1\nD 10 25 50\nW 25 85 50 70 0.9 0.5 1 1 5 89.25 55 77\n".to_string();
        let good = hex::encode(signer.sign(format!("{}\n{}", WEAPON_STATS_LIST, body).as_bytes()).to_bytes());
        let signed_as_client_version = hex::encode(signer.sign(format!("client/version.txt\n{}", body).as_bytes()).to_bytes());
        let root = serve_weapon_stats(body.clone(), Some(signed_as_client_version));
        assert!(fetch_weapon_stats_at(Some(&key), &root, &file).is_err());
        assert!(!file.exists());
        let root = serve_weapon_stats(body.clone(), None);
        assert!(fetch_weapon_stats_at(Some(&key), &root, &file).is_err());
        assert!(!file.exists());
        let root = serve_weapon_stats(body.clone(), Some(good));
        assert_eq!(fetch_weapon_stats_at(Some(&key), &root, &file), Ok(true));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), body);
        assert_eq!(fetch_weapon_stats_at(Some(&key), &root, &file), Ok(false));
        assert!(!dir.join(format!("{}.part", WEAPON_STATS)).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_delta_fetches_only_changed_and_appended_blocks() {
        use ed25519_dalek::{Signer, SigningKey};

        let dir = std::env::temp_dir().join(format!("grp-delta-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bsz = 1024u64;
        let old_data: Vec<u8> = (0..8192usize).map(|i| ((i * 31 + 7) % 251) as u8).collect();
        let mut new_data = old_data.clone();
        new_data[16] ^= 0xFF;
        new_data.extend((0..1536usize).map(|i| ((i * 13 + 3) % 241) as u8));

        let local_file = dir.join("Yeti.big");
        std::fs::write(&local_file, &old_data).unwrap();

        let blocks = make_blocks(&new_data, bsz);
        let new_sha = sha256_bytes(&new_data);
        let manifest = format!(
            "vault 1764000001\nf {} {} Yeti.big\nb {} {}\n",
            new_sha,
            new_data.len(),
            bsz,
            blocks.hashes.join(" ")
        );
        let signer = SigningKey::from_bytes(&[11u8; 32]);
        let pubkey = signer.verifying_key().to_bytes();
        let sig = hex::encode(signer.sign(format!("manifest.txt\n{}", manifest).as_bytes()).to_bytes());
        let (base, reqs) = serve_vault(manifest, Some(sig), new_data.clone(), true);

        sync_game_at(&base, Some(&pubkey), &dir, &[], &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(&local_file).unwrap(), new_data);
        assert!(!dir.join("Yeti.big.delta.part").exists());

        let log = reqs.lock().unwrap();
        let file_reqs: Vec<&String> = log.iter().filter(|r| r.contains("/files/Yeti.big")).collect();
        assert_eq!(file_reqs.len(), 2, "expected 2 coalesced Range requests, got {:?}", file_reqs);
        assert!(file_reqs[0].contains("bytes=0-1023"), "{:?}", file_reqs);
        assert!(file_reqs[1].contains("bytes=8192-9727"), "{:?}", file_reqs);

        let before = log.len();
        drop(log);
        sync_game_at(&base, Some(&pubkey), &dir, &[], &|_, _| {}).unwrap();
        let after_file_reqs: Vec<String> = reqs.lock().unwrap()[before..]
            .iter()
            .filter(|r| r.contains("/files/Yeti.big"))
            .cloned()
            .collect();
        assert!(after_file_reqs.is_empty(), "second sync should fetch nothing: {:?}", after_file_reqs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_delta_keeps_original_intact_when_final_sha_mismatches() {
        let dir = std::env::temp_dir().join(format!("grp-delta-badsha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bsz = 1024u64;
        let old_data: Vec<u8> = (0..4096usize).map(|i| (i % 199) as u8).collect();
        let mut new_data = old_data.clone();
        new_data[3072] ^= 0x55;

        let local_file = dir.join("Yeti.big");
        std::fs::write(&local_file, &old_data).unwrap();

        let blocks = make_blocks(&new_data, bsz);
        let wrong_full_sha = "0".repeat(64);
        let (base, _) = serve_vault(String::new(), None, new_data.clone(), true);
        let url = format!("{}files/Yeti.big", base);

        let res = download_blocks(&url, &local_file, new_data.len() as u64, &wrong_full_sha, &blocks, &mut |_| {});
        assert!(res.is_err());
        assert_eq!(std::fs::read(&local_file).unwrap(), old_data, "original file must remain untouched");
        assert!(!dir.join("Yeti.big.delta.part").exists(), "temp delta copy must be cleaned up");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_delta_falls_back_to_full_download_when_server_ignores_range() {
        let dir = std::env::temp_dir().join(format!("grp-delta-norange-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bsz = 1024u64;
        let old_data: Vec<u8> = (0..4096usize).map(|i| (i % 173) as u8).collect();
        let mut new_data = old_data.clone();
        new_data[2048] ^= 0xAA;

        let local_file = dir.join("Yeti.big");
        std::fs::write(&local_file, &old_data).unwrap();

        let blocks = make_blocks(&new_data, bsz);
        let new_sha = sha256_bytes(&new_data);
        let manifest = format!(
            "vault 1764000002\nf {} {} Yeti.big\nb {} {}\n",
            new_sha,
            new_data.len(),
            bsz,
            blocks.hashes.join(" ")
        );
        let (base, _) = serve_vault(manifest, None, new_data.clone(), false);

        sync_game_at(&base, None, &dir, &[], &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(&local_file).unwrap(), new_data);
        assert!(!dir.join("Yeti.big.delta.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn serve_files(files: HashMap<String, Vec<u8>>, honor_range: bool) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let req_log = requests.clone();
        let files = std::sync::Arc::new(files);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let (files, req_log) = (files.clone(), req_log.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let first = text.lines().next().unwrap_or("").to_string();
                    let path = first.split(' ').nth(1).unwrap_or("").trim_start_matches('/').to_string();
                    let range = text.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("range").then(|| v.trim().trim_start_matches("bytes=").to_string())
                    });
                    req_log.lock().unwrap().push(format!("{} {}", path, range.clone().unwrap_or_default()));
                    let Some(body) = files.get(&path) else {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        return;
                    };
                    match range.filter(|_| honor_range) {
                        Some(spec) => {
                            let (a, b) = spec.split_once('-').unwrap();
                            let start: usize = a.parse().unwrap();
                            let end: usize = if b.is_empty() { body.len() - 1 } else { std::cmp::min(b.parse().unwrap(), body.len() - 1) };
                            let slice = &body[start..=end];
                            let _ = stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", start, end, body.len(), slice.len()).as_bytes());
                            let _ = stream.write_all(slice);
                        }
                        None => {
                            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                            let _ = stream.write_all(body);
                        }
                    }
                });
            }
        });
        (base, requests)
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grp-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn pattern(len: usize, seed: usize) -> Vec<u8> {
        (0..len).map(|i| ((i * (seed * 2 + 1) + seed) % 253) as u8).collect()
    }

    #[test]
    fn a_large_file_comes_down_in_parallel_segments() {
        let dir = test_dir("segmented");
        let data = pattern(10_000, 3);
        let (base, reqs) = serve_files(HashMap::from([("big.bin".to_string(), data.clone())]), true);
        let file = dir.join("big.bin");
        let counted = std::sync::atomic::AtomicU64::new(0);
        let out = download_segmented(&format!("{}big.bin", base), &file, data.len() as u64, &sha256_bytes(&data), 1024, 4, &|n| {
            counted.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
        })
        .unwrap();
        assert!(matches!(out, SegmentedOutcome::Done));
        assert_eq!(std::fs::read(&file).unwrap(), data);
        assert_eq!(counted.into_inner(), data.len() as u64);
        assert_eq!(reqs.lock().unwrap().len(), 10);
        assert!(!dir.join("big.bin.part").exists());
        assert!(!dir.join("big.bin.part.segs").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_segmented_download_resumes_after_the_part_an_older_launcher_left() {
        let dir = test_dir("segmented-resume");
        let data = pattern(10_000, 5);
        let (base, reqs) = serve_files(HashMap::from([("big.bin".to_string(), data.clone())]), true);
        let file = dir.join("big.bin");
        std::fs::write(dir.join("big.bin.part"), &data[..3500]).unwrap();
        download_segmented(&format!("{}big.bin", base), &file, data.len() as u64, &sha256_bytes(&data), 1024, 4, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), data);
        let mut got: Vec<String> = reqs.lock().unwrap().clone();
        got.sort();
        assert_eq!(got.len(), 7, "{:?}", got);
        assert!(got.iter().all(|r| !r.ends_with(" 0-1023") && !r.ends_with(" 2048-3071")), "{:?}", got);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_segmented_download_keeps_the_segments_it_recorded() {
        let dir = test_dir("segmented-recorded");
        let data = pattern(4096, 7);
        let (base, reqs) = serve_files(HashMap::from([("big.bin".to_string(), data.clone())]), true);
        let file = dir.join("big.bin");
        let mut part = vec![0u8; 4096];
        part[2048..3072].copy_from_slice(&data[2048..3072]);
        std::fs::write(dir.join("big.bin.part"), &part).unwrap();
        std::fs::write(dir.join("big.bin.part.segs"), "2\n").unwrap();
        download_segmented(&format!("{}big.bin", base), &file, data.len() as u64, &sha256_bytes(&data), 1024, 2, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), data);
        assert!(reqs.lock().unwrap().iter().all(|r| !r.ends_with(" 2048-3071")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_recorded_segment_costs_one_more_round_not_a_broken_file() {
        let dir = test_dir("segmented-bad");
        let data = pattern(4096, 9);
        let (base, _) = serve_files(HashMap::from([("big.bin".to_string(), data.clone())]), true);
        let file = dir.join("big.bin");
        std::fs::write(dir.join("big.bin.part"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("big.bin.part.segs"), "0\n1\n").unwrap();
        download_segmented(&format!("{}big.bin", base), &file, data.len() as u64, &sha256_bytes(&data), 1024, 2, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), data);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_without_ranges_sends_the_large_file_back_to_one_stream() {
        let dir = test_dir("segmented-norange");
        let data = pattern(4096, 11);
        let (base, _) = serve_files(HashMap::from([("big.bin".to_string(), data.clone())]), false);
        let file = dir.join("big.bin");
        let out = download_segmented(&format!("{}big.bin", base), &file, data.len() as u64, &sha256_bytes(&data), 1024, 2, &|_| {}).unwrap();
        assert!(matches!(out, SegmentedOutcome::RangeUnsupported(_)));
        assert!(!dir.join("big.bin.part").exists());
        assert!(!dir.join("big.bin.part.segs").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn many_files_come_down_together_and_the_progress_ends_at_the_total() {
        let dir = test_dir("parallel-sync");
        let mut files = HashMap::new();
        let mut manifest = String::from("vault 1764000003\n");
        let mut total = 0usize;
        for i in 0..24 {
            let data = pattern(500 + i * 97, i);
            total += data.len();
            manifest.push_str(&format!("f {} {} dir{}/file {}.pk\n", sha256_bytes(&data), data.len(), i % 3, i));
            files.insert(format!("files/dir{}/file%20{}.pk", i % 3, i), data);
        }
        files.insert("manifest.txt".to_string(), manifest.clone().into_bytes());
        let (base, _) = serve_files(files.clone(), true);
        std::fs::create_dir_all(dir.join("dir1")).unwrap();
        std::fs::write(dir.join("dir1").join("file 1.pk.part"), &files["files/dir1/file%201.pk"][..100]).unwrap();
        let last = std::sync::Mutex::new((String::new(), 0.0));
        sync_game_at(&base, None, &dir, &[], &|msg, f| *last.lock().unwrap() = (msg.to_string(), f)).unwrap();
        for i in 0..24 {
            let path = dir.join(format!("dir{}", i % 3)).join(format!("file {}.pk", i));
            assert_eq!(std::fs::read(&path).unwrap(), files[&format!("files/dir{}/file%20{}.pk", i % 3, i)]);
        }
        let (msg, fraction) = last.into_inner().unwrap();
        assert!(fraction <= 1.0, "{}", fraction);
        assert!(msg.contains(&format!("{} ", total >> 20)), "{}", msg);
        let cache = std::fs::read_to_string(dir.join(".grp-files")).unwrap();
        assert_eq!(cache.lines().count(), 24);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    #[test]
    fn umu_run_comes_from_the_path_or_is_installed_once_from_the_pinned_release() {
        let dir = test_dir("umu");
        let bin = dir.join("bin");
        let src = dir.join("src").join("umu");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(bin.join("python3"), "").unwrap();
        std::fs::write(src.join("umu-run"), "#!/usr/bin/env python3\n").unwrap();
        let tar = dir.join("umu.tar");
        assert!(std::process::Command::new("tar").arg("cf").arg(&tar).arg("-C").arg(dir.join("src")).arg("umu").status().unwrap().success());
        let bytes = std::fs::read(&tar).unwrap();
        let sha = sha256_bytes(&bytes);
        let (base, reqs) = serve_files(HashMap::from([("umu.tar".to_string(), bytes.clone())]), true);
        let url = format!("{}umu.tar", base);
        let home = dir.join("share");
        let path = Some(std::ffi::OsString::from(bin.as_os_str()));

        let got = ensure_umu_at(&home, &url, bytes.len() as u64, &sha, path.clone(), &|_, _| {}).unwrap();
        assert_eq!(got, home.join("umu").join("umu-run"));
        assert!(got.is_file());
        assert!(!home.join("umu-zipapp.tar").exists());
        assert_eq!(ensure_umu_at(&home, &url, bytes.len() as u64, &sha, path.clone(), &|_, _| {}).unwrap(), got);
        assert_eq!(reqs.lock().unwrap().len(), 1);

        std::fs::write(bin.join("umu-run"), "").unwrap();
        assert_eq!(ensure_umu_at(&home, &url, bytes.len() as u64, &sha, path, &|_, _| {}).unwrap(), bin.join("umu-run"));

        let no_python = Some(std::ffi::OsString::from(dir.join("nothing").as_os_str()));
        assert!(ensure_umu_at(&dir.join("share2"), &url, bytes.len() as u64, &sha, no_python, &|_, _| {}).unwrap_err().contains("python3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_tunnel_key_is_valid_noise_key() {
        assert!(grp_tunnel::noise::parse_key_hex(DEFAULT_TUNNEL_KEY).is_ok());
    }
}
