//! No key provisioning or storage here. The trusted native host must supply a
//! previously enrolled, current-user DPAPI blob for this exact outbox scope.
use super::{Refusal, Snapshot};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{de::DeserializeOwned, Serialize};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"BDOUT02\0";

pub enum OutboxProtection<'a> {
    Unavailable,
    /// Only from a trusted current-user enrollment. Never accept a request or journal field.
    WindowsUser(&'a [u8]),
    /// Explicit trusted connected-profile provisioning; never accepted by legacy outbox.
    WindowsProfile,
    #[cfg(test)]
    Synthetic(&'a [u8; 32]),
}

fn key(bytes: &[u8]) -> Result<LessSafeKey, Refusal> {
    UnboundKey::new(&CHACHA20_POLY1305, bytes)
        .map(LessSafeKey::new)
        .map_err(|_| Refusal::Storage)
}

pub(in crate::sync) struct Protection {
    key: LessSafeKey,
    magic: &'static [u8],
    aad: Vec<u8>,
}

impl Protection {
    pub(super) fn unlock(source: OutboxProtection<'_>, scope: &str) -> Result<Self, Refusal> {
        Self::unlock_with_magic(source, MAGIC, scope)
    }

    pub(in crate::sync) fn unlock_with_magic(
        source: OutboxProtection<'_>,
        magic: &'static [u8],
        scope: &str,
    ) -> Result<Self, Refusal> {
        let aad = [magic, scope.as_bytes()].concat();
        let key = match source {
            #[cfg(windows)]
            OutboxProtection::WindowsUser(blob) => windows_key(blob, &aad)?,
            #[cfg(test)]
            OutboxProtection::Synthetic(bytes) => key(bytes)?,
            #[cfg(not(windows))]
            OutboxProtection::WindowsUser(_) => return Err(Refusal::Storage),
            OutboxProtection::WindowsProfile | OutboxProtection::Unavailable => return Err(Refusal::Storage),
        };
        Ok(Self { key, magic, aad })
    }

    pub(super) fn seal(&self, data: &Snapshot) -> Result<Vec<u8>, Refusal> {
        self.seal_typed(data)
    }

    pub(super) fn open(&self, file: &[u8]) -> Result<Snapshot, Refusal> {
        self.open_typed(file)
    }

    pub(in crate::sync) fn seal_typed<T: Serialize>(&self, data: &T) -> Result<Vec<u8>, Refusal> {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Refusal::Storage)?;
        let mut plaintext = Zeroizing::new(serde_json::to_vec(data).map_err(|_| Refusal::Storage)?);
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(self.aad.as_slice()),
                &mut plaintext[..],
            )
            .map_err(|_| Refusal::Storage)?;
        let mut output =
            Vec::with_capacity(self.magic.len() + NONCE_LEN + plaintext.len() + tag.as_ref().len());
        output.extend_from_slice(self.magic);
        output.extend_from_slice(&nonce);
        output.extend_from_slice(&plaintext);
        output.extend_from_slice(tag.as_ref());
        Ok(output)
    }

    pub(in crate::sync) fn open_typed<T: DeserializeOwned>(
        &self,
        file: &[u8],
    ) -> Result<T, Refusal> {
        let body = file.strip_prefix(self.magic).ok_or(Refusal::Storage)?;
        let (nonce, sealed) = body.split_at_checked(NONCE_LEN).ok_or(Refusal::Storage)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Refusal::Storage)?;
        let mut buffer = Zeroizing::new(sealed.to_vec());
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(self.aad.as_slice()), &mut buffer[..])
            .map_err(|_| Refusal::Storage)?;
        serde_json::from_slice(plain).map_err(|_| Refusal::Storage)
    }
}

#[cfg(windows)]
fn windows_key(blob: &[u8], entropy: &[u8]) -> Result<LessSafeKey, Refusal> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    use zeroize::Zeroize;

    if blob.is_empty() || blob.len() > 16 * 1024 {
        return Err(Refusal::Storage);
    }
    // Both bounded byte slices live through the synchronous call. DPAPI takes
    // const input blobs. Never request UI, a description or a fallback key.
    let input = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input and entropy are read-only for this call and out is writable.
    let ok = unsafe {
        CryptUnprotectData(
            &input(blob),
            null_mut(),
            &input(entropy),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(Refusal::Storage);
    }
    // SAFETY: on success DPAPI owns the allocation until LocalFree. Copy into
    // ring's key object, wipe and release the temporary even on wrong length.
    unsafe {
        let secret = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = key(secret);
        secret.zeroize();
        LocalFree(out.pbData.cast());
        result
    }
}

#[cfg(test)]
#[test]
fn authenticated_scope_rejects_a_transplanted_snapshot() {
    let source = || OutboxProtection::Synthetic(&[82; 32]);
    let first = Protection::unlock(source(), "scope-1").unwrap();
    let second = Protection::unlock(source(), "scope-2").unwrap();
    let data = Snapshot {
        schema: super::FORMAT.into(),
        scope: "scope-1".into(),
        pending: Default::default(),
    };
    let sealed = first.seal(&data).unwrap();
    assert_ne!(sealed, first.seal(&data).unwrap());
    assert!(first.open(&sealed).is_ok());
    assert!(matches!(second.open(&sealed), Err(Refusal::Storage)));
}

/// Create a DPAPI-wrapped random 32-byte key for the exact connected scope.
/// No plaintext key leaves this function. This deliberately does not provision
/// a system-wide key or fall back on unsupported platforms.
#[cfg(windows)]
pub(in crate::sync) fn enroll_windows(magic:&[u8],scope:&str)->Result<Zeroizing<Vec<u8>>,Refusal>{
    use std::ptr::{null,null_mut};
    use windows_sys::Win32::{Foundation::LocalFree,Security::Cryptography::{CryptProtectData,CRYPTPROTECT_UI_FORBIDDEN,CRYPT_INTEGER_BLOB}};
    use zeroize::Zeroize;
    let mut secret=Zeroizing::new([0u8;32]);
    SystemRandom::new().fill(secret.as_mut()).map_err(|_|Refusal::Storage)?;
    let entropy=[magic,scope.as_bytes()].concat();
    let input=|b:&[u8]|CRYPT_INTEGER_BLOB{cbData:b.len() as u32,pbData:b.as_ptr().cast_mut()};
    let mut out=CRYPT_INTEGER_BLOB::default();
    let ok=unsafe{CryptProtectData(&input(secret.as_ref()),null(),&input(&entropy),null_mut(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut out)};
    if ok==0||out.pbData.is_null(){return Err(Refusal::Storage);}
    unsafe{
        let bytes=std::slice::from_raw_parts_mut(out.pbData,out.cbData as usize);
        let result=if bytes.is_empty()||bytes.len()>16*1024{Err(Refusal::Storage)}else{Ok(Zeroizing::new(bytes.to_vec()))};
        bytes.zeroize();LocalFree(out.pbData.cast());result
    }
}
#[cfg(any(not(windows),test))]
pub(in crate::sync) fn enroll_windows(_magic:&[u8],_scope:&str)->Result<Zeroizing<Vec<u8>>,Refusal>{Err(Refusal::Storage)}

#[cfg(all(windows,test))]
#[test]
fn actual_current_user_dpapi_new_key_reopens_only_exact_scope(){
    let blob=enroll_windows(b"BDCOUT1\0","fictional-scope-a").unwrap();
    assert!(!blob.is_empty());
    let one=Protection::unlock_with_magic(OutboxProtection::WindowsUser(&blob),b"BDCOUT1\0","fictional-scope-a").unwrap();
    let two=Protection::unlock_with_magic(OutboxProtection::WindowsUser(&blob),b"BDCOUT1\0","fictional-scope-a").unwrap();
    let data=String::from("Fictional private queue fixture");
    let sealed=one.seal_typed(&data).unwrap();
    assert_eq!(two.open_typed::<String>(&sealed).unwrap(),data);
    assert!(Protection::unlock_with_magic(OutboxProtection::WindowsUser(&blob),b"BDCOUT1\0","fictional-scope-b").is_err());
    let mut damaged=blob.to_vec();damaged[0]^=1;
    assert!(Protection::unlock_with_magic(OutboxProtection::WindowsUser(&damaged),b"BDCOUT1\0","fictional-scope-a").is_err());
}
