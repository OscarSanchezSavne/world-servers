use std::fs;
use sha2::{Sha256, Digest};

fn derive_key() -> [u8; 32] {
    let id = fs::read_to_string("/etc/machine-id")
        .or_else(|_| fs::read_to_string("/var/lib/dbus/machine-id"))
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(b"WorldServers-agent-key-v1:");
    hasher.update(id.trim().as_bytes());
    hasher.finalize().into()
}

// Older profiles use machine-derived XOR obfuscation. Keep this format on Unix
// and for reading old profiles, but use Windows DPAPI for new Windows profiles.
// DPAPI ties the protected data to the current Windows user and machine.
pub fn protect(s: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        return windows_dpapi::protect(s.as_bytes()).map(|bytes| format!("dpapi-v1:{}", encode(&bytes)));
    }
    #[cfg(not(windows))]
    {
    let key= self::derive_key();
    let bytes: Vec<u8> = s.bytes().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
        Ok(encode(&bytes))
    }
}

#[cfg(test)]
pub fn obfuscate(s: &str) -> String {
    protect(s).expect("protect test profile")
}

pub fn deobfuscate(s: &str) -> String {
    if let Some(encoded) = s.strip_prefix("dpapi-v1:") {
        #[cfg(windows)]
        return windows_dpapi::unprotect(&decode(encoded))
            .and_then(|bytes| String::from_utf8(bytes).map_err(|e| e.to_string()))
            .unwrap_or_default();
        #[cfg(not(windows))]
        {
            let _ = encoded;
            return String::new();
        }
    }
    let key= self::derive_key();
    let bytes = decode(s);
    let r: Vec<u8> = bytes.iter().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
    String::from_utf8(r).unwrap_or_default()
}

#[cfg(windows)]
mod windows_dpapi {
    use std::{ffi::c_void, io, ptr, slice};

    #[repr(C)]
    struct DataBlob {
        len: u32,
        data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(input: *const DataBlob, description: *const u16,
            entropy: *const DataBlob, reserved: *mut c_void, prompt: *mut c_void,
            flags: u32, output: *mut DataBlob) -> i32;
        fn CryptUnprotectData(input: *const DataBlob, description: *mut *mut u16,
            entropy: *const DataBlob, reserved: *mut c_void, prompt: *mut c_void,
            flags: u32, output: *mut DataBlob) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    fn transform(input: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
        let len = u32::try_from(input.len()).map_err(|_| "Profile is too large".to_string())?;
        let input = DataBlob { len, data: input.as_ptr() as *mut u8 };
        let mut output = DataBlob { len: 0, data: ptr::null_mut() };
        // The buffers remain valid for the duration of the call. DPAPI allocates
        // its output with LocalAlloc, so it must be released with LocalFree.
        let ok = unsafe {
            if encrypt {
                CryptProtectData(&input, ptr::null(), ptr::null(), ptr::null_mut(), ptr::null_mut(), 1, &mut output)
            } else {
                CryptUnprotectData(&input, ptr::null_mut(), ptr::null(), ptr::null_mut(), ptr::null_mut(), 1, &mut output)
            }
        };
        if ok == 0 {
            return Err(format!("Windows could not {} the profile: {}", if encrypt { "protect" } else { "open" }, io::Error::last_os_error()));
        }
        let bytes = if output.len == 0 { Vec::new() } else {
            // A successful DPAPI call returns an allocated buffer of this length.
            unsafe { slice::from_raw_parts(output.data, output.len as usize).to_vec() }
        };
        if !output.data.is_null() {
            unsafe { LocalFree(output.data.cast()); }
        }
        Ok(bytes)
    }

    pub fn protect(input: &[u8]) -> Result<Vec<u8>, String> { transform(input, true) }
    pub fn unprotect(input: &[u8]) -> Result<Vec<u8>, String> { transform(input, false) }
}

pub(crate) fn encode(data: &[u8]) -> String {
    const C: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut r = String::new();
    for ch in data.chunks(3) {
        let b0 = ch[0] as u32;
        let b1 = ch.get(1).copied().unwrap_or(0) as u32;
        let b2 = ch.get(2).copied().unwrap_or(0) as u32;
        let t = (b0 << 16) | (b1 << 8) | b2;
        r.push(C[((t >> 18) & 0x3F) as usize] as char);
        r.push(C[((t >> 12) & 0x3F) as usize] as char);
        r.push(if ch.len() > 1 { C[((t >> 6) & 0x3F) as usize] as char } else { '=' });
        r.push(if ch.len() > 2 { C[(t & 0x3F) as usize] as char } else { '=' });
    }
    r
}

fn decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            b'=' => None,
            _ => Some(0),
        }
    }
    let mut r = Vec::new();
    let bytes: Vec<u8> = s.bytes().collect();
    for ch in bytes.chunks(4) {
        if ch.len() < 4 { break; }
        let d0 = val(ch[0]).unwrap_or(0);
        let d1 = val(ch[1]).unwrap_or(0);
        let d2 = val(ch[2]);
        let d3 = val(ch[3]);
        let pad2 = d2.is_none();
        let pad3 = d3.is_none();
        let d2 = d2.unwrap_or(0);
        let d3 = d3.unwrap_or(0);
        let t = (d0 << 18) | (d1 << 12) | (d2 << 6) | d3;
        r.push((t >> 16) as u8);
        if !pad2 { r.push((t >> 8) as u8); }
        if !pad3 { r.push(t as u8); }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_profile_remains_readable() {
        let input = "servers = []\n# 🎃";
        let key = derive_key();
        let legacy = encode(&input.bytes().enumerate().map(|(i, byte)| byte ^ key[i % key.len()]).collect::<Vec<_>>());
        assert_eq!(deobfuscate(&legacy), input);
    }

    #[test]
    fn unknown_windows_protected_profile_is_not_misread() {
        #[cfg(not(windows))]
        assert!(deobfuscate("dpapi-v1:5G5Mqw==").is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn windows_profiles_use_dpapi_and_old_windows_profile_is_readable() {
        let protected = protect("servers = []\n# 🎃").unwrap();
        assert!(protected.starts_with("dpapi-v1:"));
        assert_eq!(deobfuscate(&protected), "servers = []\n# 🎃");
        // Known legacy value for a Windows installation without /etc/machine-id.
        let old_windows_key: [u8; 32] = Sha256::digest(b"WorldServers-agent-key-v1:").into();
        if derive_key() == old_windows_key {
            assert_eq!(deobfuscate("5G5Mqw=="), "Hola");
        }
    }
}
