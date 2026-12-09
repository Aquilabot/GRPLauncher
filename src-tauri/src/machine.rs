use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::OnceLock;

const SALT: &str = "grp-machine-1";
const INSTALL_FILE: &str = "install-id";

const JUNK: &[&str] = &[
    "to be filled by o.e.m.", "default string", "system serial number", "base board serial number",
    "chassis serial number", "not specified", "not applicable", "not available", "none", "null", "n/a", "o.e.m.",
    "oem", "0123456789", "123456789", "1234567890", "serial", "invalid",
];

pub fn plausible(value: &str) -> bool {
    let v = value.trim().to_ascii_lowercase();
    if v.len() < 4 || JUNK.contains(&v.as_str()) {
        return false;
    }
    let first = v.chars().find(|c| c.is_ascii_alphanumeric());
    let Some(first) = first else { return false };
    !v.chars().filter(|c| c.is_ascii_alphanumeric()).all(|c| c == first || c == '0' || c == 'f')
}

pub fn hash(kind: &str, value: &str) -> Option<String> {
    let v = value.trim().to_ascii_lowercase();
    if !plausible(&v) {
        return None;
    }
    let mut h = Sha256::new();
    h.update(format!("{}|{}|{}", SALT, kind, v).as_bytes());
    Some(h.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

#[derive(Default, Debug, PartialEq)]
pub struct Smbios {
    pub uuid: Option<String>,
    pub system_serial: Option<String>,
    pub board_serial: Option<String>,
}

fn smbios_string(table: &[u8], strings_at: usize, index: u8) -> Option<String> {
    if index == 0 {
        return None;
    }
    let mut at = strings_at;
    for n in 1..=index {
        let end = at + table.get(at..)?.iter().position(|&b| b == 0)?;
        if end == at {
            return None;
        }
        if n == index {
            return Some(String::from_utf8_lossy(&table[at..end]).trim().to_string());
        }
        at = end + 1;
    }
    None
}

pub fn smbios(table: &[u8]) -> Smbios {
    let mut out = Smbios::default();
    let mut at = 8usize;
    while at + 4 <= table.len() {
        let kind = table[at];
        let len = table[at + 1] as usize;
        if len < 4 || at + len > table.len() || kind == 127 {
            break;
        }
        let strings_at = at + len;
        if kind == 1 && len >= 0x18 {
            let u = &table[at + 8..at + 0x18];
            out.uuid = Some(format!(
                "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                u[3], u[2], u[1], u[0], u[5], u[4], u[7], u[6], u[8], u[9], u[10], u[11], u[12], u[13], u[14], u[15]
            ));
            out.system_serial = smbios_string(table, strings_at, table[at + 7]);
        }
        if kind == 2 && len >= 8 {
            out.board_serial = smbios_string(table, strings_at, table[at + 7]);
        }
        let mut end = strings_at;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        at = end + 2;
    }
    out
}

pub fn physical_mac(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 6 || bytes[0] & 0x03 != 0 || bytes.iter().all(|&b| b == 0) {
        return None;
    }
    Some(bytes.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(":"))
}

pub fn virtual_adapter(description: &str) -> bool {
    let d = description.to_ascii_lowercase();
    ["virtual", "vpn", "tap-", "tap ", "tunnel", "hyper-v", "vmware", "virtualbox", "wireguard", "loopback", "wintun", "zerotier", "tailscale", "hamachi", "bluetooth", "wan miniport"]
        .iter()
        .any(|w| d.contains(w))
}

pub fn install_id(dir: &Path) -> Option<String> {
    let p = dir.join(INSTALL_FILE);
    if let Ok(s) = std::fs::read_to_string(&p) {
        let s = s.trim().to_string();
        if s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(s);
        }
    }
    let mut seed = [0u8; 16];
    getrandom(&mut seed)?;
    let s: String = seed.iter().map(|b| format!("{:02x}", b)).collect();
    let _ = std::fs::create_dir_all(dir);
    std::fs::write(&p, &s).ok()?;
    Some(s)
}

fn getrandom(buf: &mut [u8]) -> Option<()> {
    let mut h = Sha256::new();
    h.update(format!("{:?}{:?}{}", std::time::SystemTime::now(), std::thread::current().id(), std::process::id()).as_bytes());
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let mut extra = [0u8; 32];
        if f.read_exact(&mut extra).is_ok() {
            h.update(extra);
        }
    }
    let d = h.finalize();
    buf.copy_from_slice(&d[..buf.len()]);
    Some(())
}

pub fn field(ids: &[String]) -> String {
    ids.join(",")
}

pub fn ids() -> &'static str {
    static IDS: OnceLock<String> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut out: Vec<String> = Vec::new();
        for (kind, value) in sources() {
            if let Some(h) = hash(kind, &value) {
                if !out.contains(&h) {
                    out.push(h);
                }
            }
        }
        field(&out)
    })
}

fn sources() -> Vec<(&'static str, String)> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        if let Some(g) = crate::read_reg_sz(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Cryptography", "MachineGuid", KEY_READ | KEY_WOW64_64KEY) {
            v.push(("machineguid", g));
        }
        if let Some(t) = firmware_table() {
            let b = smbios(&t);
            if let Some(u) = b.uuid {
                v.push(("smbios", u));
            }
            if let Some(x) = b.system_serial {
                v.push(("system-serial", x));
            }
            if let Some(x) = b.board_serial {
                v.push(("board-serial", x));
            }
        }
        if let Some(x) = disk_serial() {
            v.push(("disk", x));
        }
        for m in macs() {
            v.push(("mac", m));
        }
        for g in nvidia_uuids() {
            v.push(("gpu", g));
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(s) = std::fs::read_to_string("/etc/machine-id") {
            v.push(("machine-id", s));
        }
        for (kind, file) in [("smbios", "product_uuid"), ("system-serial", "product_serial"), ("board-serial", "board_serial")] {
            if let Ok(s) = std::fs::read_to_string(format!("/sys/class/dmi/id/{}", file)) {
                v.push((kind, s));
            }
        }
        if let Some(x) = linux_disk_serial() {
            v.push(("disk", x));
        }
        for m in linux_macs() {
            v.push(("mac", m));
        }
        if let Ok(rd) = std::fs::read_dir("/proc/driver/nvidia/gpus") {
            let mut found: Vec<String> = rd
                .filter_map(Result::ok)
                .filter_map(|e| std::fs::read_to_string(e.path().join("information")).ok())
                .filter_map(|t| gpu_uuid_line(&t))
                .collect();
            found.sort();
            for g in found.into_iter().take(MAX_GPUS) {
                v.push(("gpu", g));
            }
        }
    }
    if let Some(s) = install_id(&crate::core::data_dir()) {
        v.push(("install", s));
    }
    v
}

#[cfg(not(windows))]
fn linux_disk_serial() -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir("/sys/block").ok()?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    names
        .into_iter()
        .filter(|n| !["loop", "ram", "zram", "dm-", "sr", "md"].iter().any(|p| n.starts_with(p)))
        .find_map(|n| std::fs::read_to_string(format!("/sys/block/{}/device/serial", n)).ok().filter(|s| plausible(s)))
}

#[cfg(not(windows))]
fn linux_macs() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Ok(dir) = std::fs::read_dir("/sys/class/net") else { return out };
    for e in dir.filter_map(|e| e.ok()) {
        let p = e.path();
        if !p.join("device").exists() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(p.join("address")) else { continue };
        let bytes: Vec<u8> = text.trim().split(':').filter_map(|h| u8::from_str_radix(h, 16).ok()).collect();
        if let Some(m) = physical_mac(&bytes) {
            out.push(m);
        }
    }
    out.sort();
    out.truncate(2);
    out
}

#[cfg(windows)]
fn disk_serial() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002d_1400;
    let path: Vec<u16> = r"\\.\PhysicalDrive0".encode_utf16().chain(Some(0)).collect();
    let h = unsafe { CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = [0u8; 12];
    let mut buf = vec![0u8; 1024];
    let mut got = 0u32;
    let ok = unsafe {
        DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, query.as_ptr().cast(), query.len() as u32, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got, std::ptr::null_mut())
    };
    unsafe { CloseHandle(h) };
    if ok == 0 || (got as usize) < 28 {
        return None;
    }
    buf.truncate(got as usize);
    storage_serial(&buf)
}

pub fn storage_serial(descriptor: &[u8]) -> Option<String> {
    let off = u32::from_le_bytes(descriptor.get(24..28)?.try_into().ok()?) as usize;
    if off == 0 || off >= descriptor.len() {
        return None;
    }
    let end = off + descriptor[off..].iter().position(|&b| b == 0).unwrap_or(descriptor.len() - off);
    let s = String::from_utf8_lossy(&descriptor[off..end]).trim().to_string();
    plausible(&s).then_some(s)
}

#[cfg(windows)]
fn macs() -> Vec<String> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersInfo, IP_ADAPTER_INFO};
    let mut out: Vec<String> = Vec::new();
    let mut size = 0u32;
    unsafe { GetAdaptersInfo(std::ptr::null_mut(), &mut size) };
    if size == 0 || size > 1 << 20 {
        return out;
    }
    let mut buf = vec![0u64; (size as usize + 7) / 8];
    let first = buf.as_mut_ptr() as *mut IP_ADAPTER_INFO;
    if unsafe { GetAdaptersInfo(first, &mut size) } != 0 {
        return out;
    }
    let mut p = first;
    while !p.is_null() {
        let a = unsafe { &*p };
        let desc: Vec<u8> = a.Description.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        let n = (a.AddressLength as usize).min(8);
        if (a.Type == 6 || a.Type == 71) && !virtual_adapter(&String::from_utf8_lossy(&desc)) {
            if let Some(m) = physical_mac(&a.Address[..n]) {
                out.push(m);
            }
        }
        p = a.Next;
    }
    out.sort();
    out.dedup();
    out.truncate(2);
    out
}

pub fn gpu_vendors<S: AsRef<str>>(device_ids: &[S]) -> String {
    let mut found: Vec<&str> = device_ids
        .iter()
        .filter_map(|id| {
            let up = id.as_ref().to_ascii_uppercase();
            let at = up.find("VEN_")?;
            let ven = up.get(at + 4..at + 8)?;
            Some(match ven {
                "10DE" => "nvidia",
                "1002" | "1022" => "amd",
                "8086" => "intel",
                "0000" => return None,
                _ => "other",
            })
        })
        .collect();
    found.sort();
    found.dedup();
    if found.is_empty() {
        "unknown".into()
    } else {
        found.join("+")
    }
}

pub fn gpu_vendor() -> String {
    gpu_vendors(&display_device_ids())
}

#[cfg(windows)]
fn display_device_ids() -> Vec<String> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    let mut out = Vec::new();
    for i in 0..16u32 {
        let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
            break;
        }
        let end = dd.DeviceID.iter().position(|&c| c == 0).unwrap_or(dd.DeviceID.len());
        out.push(String::from_utf16_lossy(&dd.DeviceID[..end]));
    }
    out
}

#[cfg(not(windows))]
fn display_device_ids() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    rd.filter_map(Result::ok)
        .filter_map(|e| std::fs::read_to_string(e.path().join("device/vendor")).ok())
        .map(|v| format!("VEN_{}", v.trim().trim_start_matches("0x")))
        .collect()
}

const MAX_GPUS: usize = 2;

pub fn gpu_uuid_line(information: &str) -> Option<String> {
    information.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        let v = v.trim();
        (k.trim().eq_ignore_ascii_case("GPU UUID") && v.len() > 8 && v.to_ascii_uppercase().starts_with("GPU-")).then(|| v.to_ascii_lowercase())
    })
}

#[cfg(windows)]
fn nvidia_uuids() -> Vec<String> {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type Init = unsafe extern "C" fn() -> i32;
    type Count = unsafe extern "C" fn(*mut u32) -> i32;
    type Handle = unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32;
    type Uuid = unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, u32) -> i32;
    let mut out = Vec::new();
    let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
    unsafe {
        let lib = LoadLibraryW(name.as_ptr());
        if lib.is_null() {
            return out;
        }
        let f = |n: &[u8]| GetProcAddress(lib, n.as_ptr());
        if let (Some(init), Some(count), Some(handle), Some(uuid), Some(shutdown)) = (
            f(b"nvmlInit_v2\0"),
            f(b"nvmlDeviceGetCount_v2\0"),
            f(b"nvmlDeviceGetHandleByIndex_v2\0"),
            f(b"nvmlDeviceGetUUID\0"),
            f(b"nvmlShutdown\0"),
        ) {
            let init: Init = std::mem::transmute(init);
            let count: Count = std::mem::transmute(count);
            let handle: Handle = std::mem::transmute(handle);
            let uuid: Uuid = std::mem::transmute(uuid);
            let shutdown: Init = std::mem::transmute(shutdown);
            if init() == 0 {
                let mut n = 0u32;
                if count(&mut n) == 0 {
                    for i in 0..n.min(MAX_GPUS as u32) {
                        let mut h = std::ptr::null_mut();
                        let mut buf = [0u8; 96];
                        if handle(i, &mut h) == 0 && uuid(h, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                            let text = String::from_utf8_lossy(&buf[..end]).into_owned();
                            if let Some(g) = gpu_uuid_line(&format!("GPU UUID: {}", text)) {
                                out.push(g);
                            }
                        }
                    }
                }
                shutdown();
            }
        }
        FreeLibrary(lib);
    }
    out
}

#[cfg(windows)]
fn firmware_table() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if size == 0 || size > 1 << 20 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), size) };
    if got == 0 || got > size {
        return None;
    }
    buf.truncate(got as usize);
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_salted_per_kind_and_skips_blank_values() {
        let a = hash("machineguid", " ABC-123 \n").unwrap();
        assert_eq!(a.len(), 64);
        assert_eq!(Some(a.clone()), hash("machineguid", "abc-123"));
        assert_ne!(Some(a), hash("smbios", "abc-123"));
        assert_eq!(None, hash("smbios", "00000000-0000-0000-0000-000000000000"));
        assert_eq!(None, hash("smbios", "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"));
        assert_eq!(None, hash("install", "  "));
    }

    #[test]
    fn smbios_uuid_reads_the_system_structure_after_others() {
        let mut t = vec![0u8; 8];
        t.extend_from_slice(&[0, 4, 0, 0]);
        t.extend_from_slice(b"BIOS\0\0");
        let mut sys = vec![1u8, 0x1b, 1, 0, 1, 2, 3, 4];
        sys.extend_from_slice(&[0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        sys.extend_from_slice(&[0, 0, 0]);
        t.extend_from_slice(&sys);
        t.extend_from_slice(b"Maker\0\0");
        t.extend_from_slice(&[127, 4, 0, 0, 0, 0]);
        assert_eq!(Some("00112233-4455-6677-8899-aabbccddeeff".to_string()), smbios(&t).uuid);
        assert_eq!(None, smbios(&t[..10]).uuid);
        assert_eq!(None, smbios(&[0u8; 8]).uuid);
    }

    #[test]
    fn smbios_reads_the_system_and_board_serials_from_their_strings() {
        let mut t = vec![0u8; 8];
        let mut sys = vec![1u8, 0x1b, 1, 0, 1, 2, 3, 4];
        sys.extend_from_slice(&[0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        sys.extend_from_slice(&[0, 0, 0]);
        t.extend_from_slice(&sys);
        t.extend_from_slice(b"Maker\0Model\0v1\0SYS-77Q\0\0");
        t.extend_from_slice(&[2, 8, 2, 0, 1, 2, 3, 2]);
        t.extend_from_slice(b"Maker\0BRD-9X1\0\0");
        t.extend_from_slice(&[127, 4, 0, 0, 0, 0]);
        let b = smbios(&t);
        assert_eq!(Some("00112233-4455-6677-8899-aabbccddeeff".to_string()), b.uuid);
        assert_eq!(Some("SYS-77Q".to_string()), b.system_serial);
        assert_eq!(Some("BRD-9X1".to_string()), b.board_serial);
        assert_eq!(Smbios::default(), smbios(&[0u8; 8]));
    }

    #[test]
    fn junk_and_blank_serials_are_not_ids() {
        for junk in ["To be filled by O.E.M.", "Default string", "0000000000", "FFFF-FFFF", "abc", "    ", "11111111", "N/A"] {
            assert!(!plausible(junk), "{}", junk);
            assert_eq!(None, hash("board-serial", junk));
        }
        assert!(plausible("BRD-9X1"));
        assert!(plausible("S4EVNX0N123456"));
    }

    #[test]
    fn physical_macs_skip_random_multicast_and_virtual_adapters() {
        assert_eq!(Some("00:1a:2b:3c:4d:5e".to_string()), physical_mac(&[0x00, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]));
        assert_eq!(None, physical_mac(&[0x02, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]));
        assert_eq!(None, physical_mac(&[0x01, 0x1a, 0x2b, 0x3c, 0x4d, 0x5e]));
        assert_eq!(None, physical_mac(&[0; 6]));
        assert_eq!(None, physical_mac(&[0x00, 0x1a, 0x2b]));
        assert!(virtual_adapter("Hyper-V Virtual Ethernet Adapter"));
        assert!(virtual_adapter("TAP-Windows Adapter V9"));
        assert!(virtual_adapter("WireGuard Tunnel"));
        assert!(!virtual_adapter("Realtek PCIe GbE Family Controller"));
        assert!(!virtual_adapter("Intel(R) Wi-Fi 6 AX201 160MHz"));
    }

    #[test]
    fn storage_serial_reads_the_offset_the_descriptor_gives() {
        let mut d = vec![0u8; 40];
        d[24..28].copy_from_slice(&32u32.to_le_bytes());
        d.truncate(32);
        d.extend_from_slice(b"  S4EVNX0N123456 \0");
        assert_eq!(Some("S4EVNX0N123456".to_string()), storage_serial(&d));
        d[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(None, storage_serial(&d));
        assert_eq!(None, storage_serial(&[0u8; 10]));
    }

    #[test]
    fn install_id_is_created_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("grp-machine-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = install_id(&dir).unwrap();
        assert_eq!(32, a.len());
        assert_eq!(Some(a.clone()), install_id(&dir));
        std::fs::write(dir.join(INSTALL_FILE), "junk").unwrap();
        let b = install_id(&dir).unwrap();
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_gpu_vendor_comes_from_the_pci_vendor_of_each_display_device() {
        let wine = ["PCI\\VEN_0000&DEV_0000&SUBSYS_00000000&REV_00", "PCI\\VEN_1002&DEV_7550&SUBSYS_00000000&REV_00"];
        assert_eq!(gpu_vendors(&wine), "amd");
        let optimus = ["PCI\\VEN_8086&DEV_9A49", "PCI\\VEN_10de&DEV_2520", "PCI\\VEN_8086&DEV_9A49"];
        assert_eq!(gpu_vendors(&optimus), "intel+nvidia");
        assert_eq!(gpu_vendors(&["PCI\\VEN_1AB8&DEV_0010", "ROOT\\BasicDisplay"]), "other");
        assert_eq!(gpu_vendors::<&str>(&[]), "unknown");
        assert_eq!(gpu_vendors(&["VEN_10"]), "unknown");
    }

    #[test]
    fn the_gpu_uuid_comes_from_its_line_and_nothing_else() {
        let info = "Model: \t\t NVIDIA GeForce RTX 4070\nIRQ:   \t\t 160\nGPU UUID: \t GPU-1c2e7a3f-9b0d-4e8a-a6f1-0123456789ab\nVideo BIOS: \t 95.04.31.00.4a\n";
        assert_eq!(gpu_uuid_line(info), Some("gpu-1c2e7a3f-9b0d-4e8a-a6f1-0123456789ab".to_string()));
        assert_eq!(gpu_uuid_line("Model: NVIDIA\nGPU UUID: \t ??\n"), None);
        assert_eq!(gpu_uuid_line("Model: NVIDIA GeForce\n"), None);
        assert!(hash("gpu", "gpu-1c2e7a3f-9b0d-4e8a-a6f1-0123456789ab").is_some());
    }

    #[test]
    fn ids_are_hashes_joined_by_commas() {
        let s = ids();
        assert!(!s.is_empty());
        for id in s.split(',') {
            assert_eq!(64, id.len());
            assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }
}
