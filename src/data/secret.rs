//! 鍵の保管。Windowsの資格情報マネージャーに預け、DBや設定には書かない。

use std::ptr::null_mut;

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

/// 資格情報マネージャーに出る名前。
#[derive(Clone, Copy)]
pub struct Secret(&'static str);

pub const RIOT_KEY: Secret = Secret("Drawbridge Riot API");

impl Secret {
    fn name(self) -> Vec<u16> {
        self.0.encode_utf16().chain([0]).collect()
    }

    pub fn save(self, value: &str) -> Result<()> {
        let (mut name, mut blob) = (self.name(), value.as_bytes().to_vec());
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: null_mut(),
            // SAFETY: 残りの項目は、0やNULLが「指定なし」を表す。
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: 指している名前と中身は、呼び出しが終わるまで生きている。
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            // SAFETY: 引数のない呼び出し。
            bail!("Windowsに鍵を保存できません（{}）", unsafe {
                GetLastError()
            });
        }
        Ok(())
    }

    pub fn load(self) -> Option<String> {
        let name = self.name();
        let mut found: *mut CREDENTIALW = null_mut();
        // SAFETY: 成功したときだけ、`found` がWindowsの確保した領域を指す。中身を写してから返す。
        let bytes = unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                return None;
            }
            let CREDENTIALW {
                CredentialBlob: blob,
                CredentialBlobSize: size,
                ..
            } = *found;
            let bytes = match blob.is_null() {
                true => Vec::new(),
                false => std::slice::from_raw_parts(blob, size as usize).to_vec(),
            };
            CredFree(found.cast_const().cast());
            bytes
        };
        String::from_utf8(bytes).ok().filter(|key| !key.is_empty())
    }

    /// なければ、何もしない。
    pub fn delete(self) -> Result<()> {
        let name = self.name();
        // SAFETY: NUL終端の名前を渡すだけ。
        let error = unsafe {
            match CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) {
                0 => GetLastError(),
                _ => return Ok(()),
            }
        };
        match error {
            ERROR_NOT_FOUND => Ok(()),
            error => bail!("Windowsから鍵を消せません（{error}）"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_kept_and_removed() {
        let secret = Secret("Drawbridge test");
        secret.save("first").unwrap();
        secret.save("二つ目").unwrap();
        assert_eq!(secret.load().as_deref(), Some("二つ目"));
        secret.delete().unwrap();
        assert_eq!(secret.load(), None);
        secret.delete().unwrap();
    }
}
