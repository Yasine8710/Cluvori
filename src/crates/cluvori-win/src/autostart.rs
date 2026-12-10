//! Start with Windows: a per-user value in HKCU\...\Run (no admin, removed by the uninstaller).

use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, E_FAIL, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Cluvori";

/// Turns start with Windows on (for this exe, quoted) or off. Off when already off is fine.
pub fn set(on: bool) -> windows::core::Result<()> {
    if on {
        let exe = std::env::current_exe()
            .map_err(|_| windows::core::Error::new(E_FAIL, "no exe path"))?;
        write(RUN, NAME, &format!("\"{}\"", exe.display()))
    } else {
        remove(RUN, NAME)
    }
}

fn write(key: &str, name: &str, value: &str) -> windows::core::Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: valid null-terminated strings; data outlives the call and its byte length is exact.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
        .ok()
    }
}

fn remove(key: &str, name: &str) -> windows::core::Result<()> {
    // SAFETY: valid null-terminated strings.
    let r =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if r == ERROR_FILE_NOT_FOUND || r == WIN32_ERROR(0) {
        Ok(())
    } else {
        r.ok()
    }
}

#[cfg(test)]
fn read(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut len = 0u32;
    // SAFETY: first call asks for the size only; second call gets a buffer of that size.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let mut buf = vec![0u16; (len as usize).div_ceil(2)];
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_remove_round_trip_in_a_test_key() {
        let key = format!(r"Software\Cluvori-Test-{}", std::process::id());
        let exe = r#""C:\Users\Zoë\AppData\Local\Cluvori\cluvori.exe""#;
        write(&key, NAME, exe).unwrap();
        assert_eq!(read(&key, NAME).as_deref(), Some(exe));
        remove(&key, NAME).unwrap();
        assert_eq!(read(&key, NAME), None);
        remove(&key, NAME).unwrap(); // already gone is fine
                                     // SAFETY: deletes only the empty test key made above.
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteKeyW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key.as_str()),
            );
        }
    }
}
