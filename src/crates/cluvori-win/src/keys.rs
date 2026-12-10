//! The Gemini key in Windows Credential Manager (spec 7.1). Never in settings or logs.

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};

/// Shown in Credential Manager > Windows Credentials > Generic.
pub const TARGET: &str = "Cluvori/GeminiKey";

pub fn save_key(key: &str) -> windows::core::Result<()> {
    save(TARGET, key)
}

/// None when no key is stored or it cannot be read.
pub fn read_key() -> Option<String> {
    read(TARGET)
}

/// Ok also when there was no key.
pub fn remove_key() -> windows::core::Result<()> {
    remove(TARGET)
}

fn save(target: &str, secret: &str) -> windows::core::Result<()> {
    let mut name: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let mut blob = secret.trim().as_bytes().to_vec();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: `cred` points into `name` and `blob`, which outlive the call.
    unsafe { CredWriteW(&cred, 0) }
}

fn read(target: &str) -> Option<String> {
    let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: on success Windows allocates `cred`; it is freed below on every path.
    unsafe {
        CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &mut cred).ok()?;
        let c = &*cred;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let key = String::from_utf8(bytes.to_vec()).ok();
        CredFree(cred as *const _);
        key.filter(|k| !k.is_empty())
    }
}

fn remove(target: &str) -> windows::core::Result<()> {
    // SAFETY: plain call with an owned, null-terminated name.
    match unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses a separate test entry, never the real key.
    #[test]
    fn save_read_replace_remove() -> windows::core::Result<()> {
        let t = format!("Cluvori/Test-{}", std::process::id());
        assert_eq!(read(&t), None);
        save(&t, " first-key ")?;
        assert_eq!(read(&t).as_deref(), Some("first-key"));
        save(&t, "second-key")?;
        assert_eq!(read(&t).as_deref(), Some("second-key"));
        remove(&t)?;
        assert_eq!(read(&t), None);
        remove(&t)
    }
}
