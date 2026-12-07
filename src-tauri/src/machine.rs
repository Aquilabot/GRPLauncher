use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::OnceLock;

const SALT: &str = "grp-machine-1";
const INSTALL_FILE: &str = "install-id";

pub fn hash(kind: &str, value: &str) -> Option<String> {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() || v.chars().all(|c| c == '0' || c == 'f' || c == '-') {
        return None;
    }
    let mut h = Sha256::new();
    h.update(format!("{}|{}|{}", SALT, kind, v).as_bytes());
    Some(h.finalize().iter().map(|b| format!("{:02x}", b)).collect())
}

pub fn smbios_uuid(table: &[u8]) -> Option<String> {
    let mut at = 8usize;
    while at + 4 <= table.len() {
        let kind = table[at];
        let len = table[at + 1] as usize;
        if len < 4 || at + len > table.len() {
            return None;
        }
        if kind == 1 && len >= 0x18 {
            let u = &table[at + 8..at + 0x18];
            return Some(format!(
                "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                u[3], u[2], u[1], u[0], u[5], u[4], u[7], u[6], u[8], u[9], u[10], u[11], u[12], u[13], u[14], u[15]
            ));
        }
        if kind == 127 {
            return None;
        }
        let mut end = at + len;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        at = end + 2;
    }
    None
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
        if let Some(u) = firmware_table().as_deref().and_then(smbios_uuid) {
            v.push(("smbios", u));
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(s) = std::fs::read_to_string("/etc/machine-id") {
            v.push(("machine-id", s));
        }
        if let Ok(s) = std::fs::read_to_string("/sys/class/dmi/id/product_uuid") {
            v.push(("smbios", s));
        }
    }
    if let Some(s) = install_id(&crate::core::data_dir()) {
        v.push(("install", s));
    }
    v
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
        assert_eq!(Some("00112233-4455-6677-8899-aabbccddeeff".to_string()), smbios_uuid(&t));
        assert_eq!(None, smbios_uuid(&t[..10]));
        assert_eq!(None, smbios_uuid(&[0u8; 8]));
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
    fn ids_are_hashes_joined_by_commas() {
        let s = ids();
        assert!(!s.is_empty());
        for id in s.split(',') {
            assert_eq!(64, id.len());
            assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }
}
