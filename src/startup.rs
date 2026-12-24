//! Start Pin Shot with Windows via HKCU\...\Run.

use windows::{
    core::*,
    Win32::System::Registry::*,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("PinShot");

pub fn is_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut size = 0u32;
        let exists = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, Some(&mut size)).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_enabled(enable: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, Some(0), KEY_WRITE, &mut hkey).is_err() {
            return;
        }
        if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, VALUE_NAME, Some(0), REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, VALUE_NAME);
        }
        let _ = RegCloseKey(hkey);
    }
}
