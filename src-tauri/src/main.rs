#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod crash;
mod integrity;
mod attest;
mod machine;
mod telemetry;
mod notes;
mod pipe;

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

static PLAYING: AtomicBool = AtomicBool::new(false);
static UPDATE: Mutex<Option<UpdateView>> = Mutex::new(None);

#[derive(Serialize, Clone)]
struct UpdateView {
    text: String,
    fraction: f64,
    error: bool,
}

fn show_update(app: &tauri::AppHandle, view: UpdateView) {
    *UPDATE.lock().unwrap() = Some(view.clone());
    let _ = app.emit("update", view);
}

#[tauri::command]
fn get_update() -> Option<UpdateView> {
    UPDATE.lock().unwrap().clone()
}

fn update_in_background(app: tauri::AppHandle) {
    let Some(u) = core::pending_update() else { return };
    let mb = |b: u64| format!("{:.1}", b as f64 / 1_048_576.0);
    let text = |done: u64| {
        format!(
            "{} {}...  ({} {} {} MB)",
            core::tr("Actualizando el launcher a la versión", "Updating the launcher to version"),
            u.version,
            mb(done),
            core::tr("de", "of"),
            mb(u.size)
        )
    };
    let mut done = 0u64;
    let mut shown = -1i64;
    let mut report = |n: u64| {
        done += n;
        let pct = (done * 100 / u.size.max(1)) as i64;
        if pct != shown && !PLAYING.load(Ordering::Relaxed) {
            shown = pct;
            show_update(&app, UpdateView { text: text(done), fraction: done as f64 / u.size.max(1) as f64, error: false });
        }
    };
    report(0);
    let fetched = u.fetch(&mut report);
    while PLAYING.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let r = fetched.and_then(|()| {
        show_update(&app, UpdateView { text: core::tr("Reiniciando el launcher...", "Restarting the launcher...").into(), fraction: -1.0, error: false });
        u.install(&["--after".into(), std::process::id().to_string()])
    });
    match r {
        Ok(()) => {
            core::log(&format!("launcher {} installed, restarting", u.version));
            app.exit(0);
        }
        Err(e) => {
            core::log(&format!("launcher update failed: {}", e));
            let text = format!(
                "{} {}",
                core::tr("No se pudo actualizar el launcher. Bájalo de nuevo desde", "The launcher could not update itself. Download it again from"),
                core::manual_download_url()
            );
            show_update(&app, UpdateView { text, fraction: -1.0, error: true });
        }
    }
}

fn wait_for_exit(pid: u32) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 15_000);
            CloseHandle(h);
        }
    }
    #[cfg(not(windows))]
    for _ in 0..150 {
        if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[derive(Serialize)]
struct State {
    version: u32,
    name: String,
    gamedir: String,
    resolution: String,
    windowed: bool,
    mousesens: String,
    maxfps: String,
    fov: String,
    focallength: bool,
    replayui: bool,
    killcam: bool,
    adsmult: String,
    scopemult: String,
    sidebutton1: String,
    sidebutton2: String,
    dxvk: bool,
    classbuttons: bool,
    tunnel: bool,
    server: String,
    lang: String,
    remember: bool,
    keptname: String,
    telemetry: bool,
}

struct SavedClientMods {
    maxfps: String,
    fov: String,
    focallength: bool,
    replayui: bool,
    killcam: bool,
    adsmult: String,
    scopemult: String,
    sidebuttons: [String; 2],
}

fn saved_client_mods(s: &std::collections::HashMap<String, String>) -> SavedClientMods {
    SavedClientMods {
        maxfps: s.get("maxfps").cloned().unwrap_or_default(),
        fov: s.get("fov").cloned().unwrap_or_default(),
        focallength: s.get("focallength").map(|v| v == "1").unwrap_or(false),
        replayui: s.get("replayui").map_or(true, |v| v != "0"),
        killcam: s.get("killcam").map_or(true, |v| v != "0"),
        adsmult: s.get("adsmult").cloned().unwrap_or_default(),
        scopemult: s.get("scopemult").cloned().unwrap_or_default(),
        sidebuttons: ["sidebutton1", "sidebutton2"].map(|k| s.get(k).map(|v| core::parse_side_key(v)).unwrap_or_default()),
    }
}

fn saved_dxvk(s: &std::collections::HashMap<String, String>) -> bool {
    s.get("dxvk").map_or(true, |v| v != "0")
}

fn saved_class_buttons(s: &std::collections::HashMap<String, String>) -> bool {
    s.get("classbuttons").map_or(true, |v| v != "0")
}

fn saved_tunnel(s: &std::collections::HashMap<String, String>) -> bool {
    s.get("tunnelon").map(|v| v == "1").unwrap_or_else(|| core::config().tunnel)
}

#[tauri::command]
fn get_state() -> State {
    let s = core::settings();
    let cm = saved_client_mods(&s);
    let [sidebutton1, sidebutton2] = cm.sidebuttons;
    State {
        version: core::VERSION,
        name: s.get("name").cloned().unwrap_or_default(),
        gamedir: s.get("gamedir").filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| core::default_game_dir().to_string_lossy().into_owned()),
        resolution: s.get("resolution").cloned().unwrap_or_else(|| "auto".into()),
        windowed: s.get("windowed").map(|v| v == "1").unwrap_or(false),
        mousesens: s.get("mousesens").cloned().unwrap_or_default(),
        maxfps: cm.maxfps,
        fov: cm.fov,
        focallength: cm.focallength,
        replayui: cm.replayui,
        killcam: cm.killcam,
        adsmult: cm.adsmult,
        scopemult: cm.scopemult,
        sidebutton1,
        sidebutton2,
        dxvk: saved_dxvk(&s),
        classbuttons: saved_class_buttons(&s),
        tunnel: saved_tunnel(&s),
        server: core::config().server.clone(),
        lang: s.get("lang").cloned().unwrap_or_default(),
        remember: s.get("remember").map(|v| v != "0").unwrap_or(true),
        keptname: core::kept_name().unwrap_or_default(),
        telemetry: telemetry::on(),
    }
}

#[tauri::command]
fn set_lang(lang: String) {
    let lang = if lang == "en" { "en" } else { "es" };
    core::set_english(lang == "en");
    core::save_settings(&[("lang", lang.to_string())]);
}

#[tauri::command]
fn open_link(which: String) {
    let url = match which.as_str() {
        "status" => "https://grp.limacashout.pro/status/",
        "discord" => "https://discord.gg/6mPabWKjuV",
        "source" => "https://github.com/Aquilabot/GRPLauncher",
        "support" => "https://ko-fi.com/aquilabot",
        _ => return,
    };
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        core::log(&format!("link {} not opened: {}", which, e));
    }
}

#[tauri::command]
fn set_telemetry(on: bool) {
    core::save_settings(&[("telemetry", if on { "1" } else { "0" }.to_string())]);
}

#[tauri::command(async)]
fn set_killcam(on: bool) {
    core::set_killcam_pref(on);
}

#[derive(Deserialize)]
struct PlayArgs {
    name: String,
    password: String,
    #[serde(default = "yes")]
    remember: bool,
    #[serde(default)]
    create: bool,
    invite: Option<String>,
    gamedir: String,
    resolution: String,
    width: u32,
    height: u32,
    windowed: bool,
    #[serde(default)]
    mousesens: String,
    maxfps: String,
    #[serde(default)]
    fov: String,
    #[serde(default)]
    focallength: bool,
    #[serde(default = "yes")]
    replayui: bool,
    #[serde(default = "yes")]
    killcam: bool,
    #[serde(default)]
    adsmult: String,
    #[serde(default)]
    scopemult: String,
    #[serde(default)]
    sidebutton1: String,
    #[serde(default)]
    sidebutton2: String,
    dxvk: bool,
    #[serde(default = "yes")]
    classbuttons: bool,
    #[serde(default)]
    tunnel: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Clone)]
struct Status {
    text: String,
    fraction: f64,
}

#[derive(Serialize, Clone)]
struct Done {
    error: Option<String>,
    need_invite: bool,
}

#[tauri::command]
fn play(app: tauri::AppHandle, args: PlayArgs) {
    PLAYING.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        core::save_settings(&[
            ("name", args.name.clone()),
            ("gamedir", args.gamedir.clone()),
            ("resolution", args.resolution.clone()),
            ("windowed", if args.windowed { "1" } else { "0" }.to_string()),
            ("mousesens", args.mousesens.clone()),
            ("maxfps", args.maxfps.clone()),
            ("fov", args.fov.clone()),
            ("focallength", if args.focallength { "1" } else { "0" }.to_string()),
            ("replayui", if args.replayui { "1" } else { "0" }.to_string()),
            ("killcam", if args.killcam { "1" } else { "0" }.to_string()),
            ("adsmult", args.adsmult.clone()),
            ("scopemult", args.scopemult.clone()),
            ("sidebutton1", core::parse_side_key(&args.sidebutton1)),
            ("sidebutton2", core::parse_side_key(&args.sidebutton2)),
            ("dxvk", if args.dxvk { "1" } else { "0" }.to_string()),
            ("classbuttons", if args.classbuttons { "1" } else { "0" }.to_string()),
            ("tunnelon", if args.tunnel { "1" } else { "0" }.to_string()),
            ("remember", if args.remember { "1" } else { "0" }.to_string()),
        ]);
        let progress_app = app.clone();
        let progress = move |text: &str, fraction: f64| {
            let _ = progress_app.emit("status", Status { text: text.to_string(), fraction });
        };
        let mut error = None;
        let mut need_invite = false;
        let invite = args.invite.as_deref().map(str::trim).unwrap_or("");
        if args.create || !invite.is_empty() {
            progress(core::tr("Creando cuenta...", "Creating account..."), -1.0);
            let r = core::register(invite, &args.name, &args.password);
            core::log(&format!("register {}: {}", args.name, core::loggable(&r)));
            if let Some(key) = core::recovery_key(&r) {
                let _ = app.emit("recovery", key);
            } else if r != "OK" {
                need_invite = r == "ERR invite";
                error = Some(core::explain(&r));
            }
        }
        if error.is_none() {
            let playing_app = app.clone();
            let client = core::client_mods(core::client_mods_on(), &args.maxfps, &args.fov, args.focallength, args.replayui, &args.adsmult, &args.scopemult, [&args.sidebutton1, &args.sidebutton2]);
            let mouse_sens = core::parse_mouse_sens(&args.mousesens);
            let opts = core::PlayOptions { sync: true, width: args.width, height: args.height, windowed: args.windowed, mouse_sens, client, dxvk: args.dxvk, class_buttons: args.classbuttons, killcam: args.killcam, tunnel: args.tunnel, run: true };
            error = core::play(&args.name, &args.password, args.remember, std::path::Path::new(&args.gamedir), &opts, &progress, &move || {
                let _ = playing_app.emit("playing", ());
            })
            .err();
            let synced_kc = core::settings().get("killcam").map_or(true, |v| v != "0");
            let _ = app.emit("killcam", synced_kc);
        }
        PLAYING.store(false, Ordering::Relaxed);
        let _ = app.emit("done", Done { error, need_invite });
    });
}

#[tauri::command(async)]
fn reset_password(name: String, code: String, password: String) -> Result<(), String> {
    let r = core::reset_password(&name, &code, &password);
    core::log(&format!("password reset {}: {}", name, r));
    if r == "OK" {
        Ok(())
    } else {
        Err(core::explain(&r))
    }
}

#[tauri::command(async)]
fn change_password(name: String, password: String, new_password: String) -> Result<(), String> {
    let r = core::change_password(&name, &password, &new_password);
    core::log(&format!("password change {}: {}", name, r));
    if r == "OK" {
        Ok(())
    } else {
        Err(core::explain(&r))
    }
}

#[tauri::command(async)]
fn new_recovery_key(name: String, password: String) -> Result<String, String> {
    let r = core::new_recovery_key(&name, &password);
    core::log(&format!("new recovery key {}: {}", name, core::loggable(&r)));
    core::recovery_key(&r).ok_or_else(|| core::explain(&r))
}

#[derive(Serialize)]
struct Notes {
    notes: Vec<notes::Note>,
    seen: u32,
}

#[tauri::command(async)]
fn get_notes() -> Notes {
    Notes { notes: notes::fetch(), seen: core::settings().get("notesseen").and_then(|v| v.parse().ok()).unwrap_or(0) }
}

#[tauri::command(async)]
fn sign_out() {
    core::sign_out();
}

#[tauri::command(async)]
fn get_history(name: String, password: String, filter: String, limit: u32) -> Result<serde_json::Value, String> {
    core::fetch_history(&name, &password, &filter, limit)
}

#[tauri::command]
fn mark_notes_seen(id: u32) {
    let seen: u32 = core::settings().get("notesseen").and_then(|v| v.parse().ok()).unwrap_or(0);
    if id > seen {
        core::save_settings(&[("notesseen", id.to_string())]);
    }
}

#[tauri::command]
fn pick_folder(app: tauri::AppHandle, current: String) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().set_title(core::tr("Elige la carpeta de instalación del juego (~4 GB)", "Choose the game installation folder (~4 GB)"));
    if std::path::Path::new(&current).is_dir() {
        d = d.set_directory(&current);
    }
    d.blocking_pick_folder().map(|p| p.to_string())
}

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1).cloned())
}

#[cfg(windows)]
fn inside_temp_folder() -> bool {
    let full = |p: std::path::PathBuf| p.canonicalize().ok().map(|p| p.to_string_lossy().to_lowercase());
    match (std::env::current_exe().ok().and_then(full), full(std::env::temp_dir())) {
        (Some(exe), Some(temp)) => exe.starts_with(&format!("{}\\", temp.trim_end_matches('\\'))),
        _ => false,
    }
}

fn is_valid_webview2_version(v: &str) -> bool {
    let t = v.trim();
    !t.is_empty() && t != "0.0.0.0"
}

#[cfg(windows)]
pub(crate) fn read_reg_sz(root: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value_name: &str, flags: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, REG_SZ, REG_VALUE_TYPE};
    let sub: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let val: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, flags, &mut hkey) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let mut ty: REG_VALUE_TYPE = 0;
    let mut bytes: u32 = 0;
    let query_len = unsafe { RegQueryValueExW(hkey, val.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut bytes) };
    if query_len != ERROR_SUCCESS || ty != REG_SZ || bytes < 2 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize + 1) / 2];
    let query_val = unsafe { RegQueryValueExW(hkey, val.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut bytes) };
    unsafe { RegCloseKey(hkey) };
    if query_val != ERROR_SUCCESS || ty != REG_SZ {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

#[cfg(windows)]
fn webview2_installed() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    if let Ok(v) = std::env::var("GRP_WEBVIEW2_CHECK") {
        match v.trim().to_ascii_lowercase().as_str() {
            "present" => return true,
            "missing" => return false,
            _ => {}
        }
    }
    if let Ok(folder) = std::env::var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER") {
        if !folder.trim().is_empty() && std::path::Path::new(folder.trim()).is_dir() {
            return true;
        }
    }
    const CLIENT_KEY: &str = r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    const USER_KEY: &str = r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let probes = [
        (HKEY_LOCAL_MACHINE, CLIENT_KEY, KEY_READ | KEY_WOW64_32KEY),
        (HKEY_LOCAL_MACHINE, CLIENT_KEY, KEY_READ | KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, USER_KEY, KEY_READ),
    ];
    probes.into_iter().any(|(root, key, flags)| read_reg_sz(root, key, "pv", flags).is_some_and(|v| is_valid_webview2_version(&v)))
}

#[cfg(windows)]
fn show_missing_webview2_dialog() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_YESNO};
    const WEBVIEW2_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";
    let text: Vec<u16> = "Falta Microsoft Edge WebView2 Runtime en este equipo, por lo que no se puede abrir la ventana de GRP Launcher.\n\nUsa el instalador GRPLauncher-Setup.exe (lo instala automáticamente) o pulsa Sí para descargar Microsoft Edge WebView2 Runtime ahora.\n\nMicrosoft Edge WebView2 Runtime is missing on this PC, so the GRP Launcher window cannot open.\n\nUse the GRPLauncher-Setup.exe installer (it installs WebView2 automatically) or click Yes to download Microsoft Edge WebView2 Runtime now."
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let title: Vec<u16> = "GRP Launcher".encode_utf16().chain(Some(0)).collect();
    let res = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONWARNING) };
    if res == IDYES {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", WEBVIEW2_URL]).spawn();
    }
}

#[cfg(windows)]
fn show_startup_error_dialog(err: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let text: Vec<u16> = format!(
        "No se pudo abrir GRP Launcher:\n{}\n\nCould not open GRP Launcher:\n{}",
        err, err
    )
    .encode_utf16()
    .chain(Some(0))
    .collect();
    let title: Vec<u16> = "GRP Launcher".encode_utf16().chain(Some(0)).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if args.first().map(String::as_str) == Some("--vulkan-check") {
        let r = core::vulkan_probe();
        println!("{}", r.as_ref().map_or_else(|e| format!("no {}", e), |d| format!("ok {}", d)));
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    core::log(&format!("launcher {} started, server {}", core::VERSION, core::config().server));
    #[cfg(windows)]
    if inside_temp_folder() {
        core::log("started from the temporary folder (inside a zip opened with WinRAR or Explorer): asked to extract it first");
        let text: Vec<u16> = "GRP Launcher se abrió directamente desde dentro del archivo .zip.\n\nPrimero descomprime todo el contenido en una carpeta (por ejemplo, en Documentos) y ejecuta GRPLauncher.exe desde ahí.\n\nGRP Launcher was opened directly from inside the .zip file.\n\nExtract all files to a folder first (e.g. Documents) and run GRPLauncher.exe from there."
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = "GRP Launcher".encode_utf16().chain(Some(0)).collect();
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
        return;
    }
    let gui = arg(&args, "--session").is_none() && arg(&args, "--user").is_none();
    if !gui && core::self_update(&args) {
        return;
    }
    if let Some(pid) = arg(&args, "--after").and_then(|p| p.parse().ok()) {
        wait_for_exit(pid);
    }
    if let Some(session) = arg(&args, "--session") {
        let dir = arg(&args, "--gamedir").map(std::path::PathBuf::from).unwrap_or_else(core::default_game_dir);
        let tunnel_on = std::env::var("GRP_TUNNEL").ok().as_deref() == Some("1");
        let crash_run = std::env::var("GRP_CRASH_RUN").unwrap_or_default();
        if let Err(e) = core::run_game(&dir, &session, tunnel_on, &crash_run, &|_, _| {}, &|| {}) {
            core::log(&format!("failed: {}", e));
            std::process::exit(1);
        }
        let code = core::LAST_EXIT.load(std::sync::atomic::Ordering::Relaxed);
        if code != 0 {
            std::process::exit(code);
        }
        return;
    }
    if let Some(name) = arg(&args, "--user") {
        let pw = arg(&args, "--password").unwrap_or_default();
        if args.iter().any(|a| a == "--signout") {
            core::sign_out();
            return;
        }
        if let Some(code) = arg(&args, "--reset") {
            let r = core::reset_password(&name, &code, &pw);
            core::log(&format!("password reset {}: {}", name, r));
            std::process::exit(if r == "OK" { 0 } else { 2 });
        }
        let invite = arg(&args, "--invite");
        if args.iter().any(|a| a == "--create") || invite.is_some() {
            let r = core::register(invite.as_deref().unwrap_or(""), &name, &pw);
            core::log(&format!("register {}: {}", name, core::loggable(&r)));
            if r != "OK" && core::recovery_key(&r).is_none() {
                std::process::exit(2);
            }
        }
        let dir = arg(&args, "--gamedir").map(std::path::PathBuf::from).unwrap_or_else(core::default_game_dir);
        let last = std::sync::Mutex::new(String::new());
        let saved = core::settings();
        let cm = saved_client_mods(&saved);
        let client = core::client_mods(core::client_mods_on(), &cm.maxfps, &cm.fov, cm.focallength, cm.replayui, &cm.adsmult, &cm.scopemult, [&cm.sidebuttons[0], &cm.sidebuttons[1]]);
        let mouse_sens = saved.get("mousesens").and_then(|v| core::parse_mouse_sens(v));
        let opts = core::PlayOptions {
            sync: !args.iter().any(|a| a == "--nosync"),
            width: 0,
            height: 0,
            windowed: true,
            mouse_sens,
            client,
            dxvk: saved_dxvk(&saved),
            class_buttons: saved_class_buttons(&saved),
            killcam: cm.killcam,
            tunnel: saved_tunnel(&saved),
            run: !args.iter().any(|a| a == "--prepare-only"),
        };
        let r = core::play(
            &name,
            &pw,
            args.iter().any(|a| a == "--remember"),
            &dir,
            &opts,
            &|text, _| {
                let mut l = last.lock().unwrap();
                if *l != text {
                    core::log(&format!("status: {}", text));
                    *l = text.to_string();
                }
            },
            &|| {},
        );
        if let Err(e) = r {
            core::log(&format!("failed: {}", e));
            std::process::exit(1);
        }
        return;
    }
    core::set_english(core::settings().get("lang").map(String::as_str) == Some("en"));
    #[cfg(windows)]
    if !webview2_installed() {
        core::log("WebView2 Runtime not found in registry; asked the user to install it");
        show_missing_webview2_dialog();
        return;
    }
    if let Err(e) = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            core::log("launcher opened again: brought the open window to the front");
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || update_in_background(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_update, get_state, set_lang, open_link, get_notes, mark_notes_seen, get_history, sign_out, set_telemetry, set_killcam, play, pick_folder, reset_password, change_password, new_recovery_key])
        .run(tauri::generate_context!())
    {
        let msg = e.to_string();
        core::log(&format!("launcher window failed to start: {}", msg));
        #[cfg(windows)]
        show_startup_error_dialog(&msg);
        #[cfg(not(windows))]
        eprintln!("error while running the launcher: {}", msg);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_valid_webview2_version, saved_tunnel};

    #[test]
    fn tunnel_is_on_unless_chosen_off_since_launcher_39() {
        let s = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert!(saved_tunnel(&s(&[])));
        assert!(saved_tunnel(&s(&[("tunnel", "0")])));
        assert!(!saved_tunnel(&s(&[("tunnel", "0"), ("tunnelon", "0")])));
        assert!(saved_tunnel(&s(&[("tunnelon", "1")])));
    }

    #[test]
    fn recognizes_valid_webview2_versions() {
        assert!(is_valid_webview2_version("131.0.2903.112"));
        assert!(is_valid_webview2_version(" 120.0.2210.91 "));
        assert!(!is_valid_webview2_version(""));
        assert!(!is_valid_webview2_version("   "));
        assert!(!is_valid_webview2_version("0.0.0.0"));
        assert!(!is_valid_webview2_version(" 0.0.0.0 "));
    }
}
