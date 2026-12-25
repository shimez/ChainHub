//! Current-user DPAPI. Neither credentials nor native error text implement diagnostics.
use super::Failure;
use base64::prelude::*;
use sha2::{Digest, Sha256};
use std::{net::SocketAddrV4, ptr, slice};
use tokio::sync::Semaphore;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub struct Protected(pub String);

impl std::fmt::Debug for Protected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[protected]")
    }
}
impl Protected {
    pub(crate) fn with_http_secret<T>(
        &self,
        entropy: Vec<u8>,
        header: bool,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, Failure> {
        let bytes = BASE64_STANDARD
            .decode(&self.0)
            .map_err(|_| Failure::InvalidBlob)?;
        let plain = bound(entropy, Bytes(bytes), false)?;
        check_secret(&plain, header)?;
        Ok(consume(&plain.0))
    }
    pub fn malformed(&self) -> bool {
        self.0.is_empty() || BASE64_STANDARD.decode(&self.0).is_err()
    }
}

struct Bytes(Vec<u8>);

// Owned from POST decoding until the serialized configuration worker
// consumes the change. Early returns (including conflicts) also wipe it.
pub struct Password(Bytes);
impl<'de> serde::Deserialize<'de> for Password {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self(Bytes(String::deserialize(d)?.into_bytes())))
    }
}
impl Password {
    pub(crate) fn seal_for(self, entropy: Vec<u8>, header: bool) -> Result<Protected, Failure> {
        check_secret(&self.0, header)?;
        let blob = bound(entropy, self.0, true)?;
        Ok(Protected(BASE64_STANDARD.encode(&blob.0)))
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.0.is_empty()
    }
    pub(crate) fn seal(self, endpoint: SocketAddrV4) -> Result<Protected, Failure> {
        let blob = crypt(endpoint, self.0, true)?;
        Ok(Protected(BASE64_STANDARD.encode(&blob.0)))
    }
}

pub(super) struct Authentication(Bytes);

impl Authentication {
    pub(super) fn encoded(&self) -> &str {
        str::from_utf8(&self.0.0).expect("Base64 is ASCII")
    }
}

fn clear(bytes: &mut [u8]) {
    for byte in bytes {
        // Do not let dead-store elimination remove the final overwrite.
        unsafe { ptr::write_volatile(byte, 0) };
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        clear(&mut self.0);
    }
}

// A timed-out blocking call retains its own slot until Windows returns.
static SLOTS: Semaphore = Semaphore::const_new(2);

pub async fn protect(endpoint: SocketAddrV4, password: String) -> Result<Protected, Failure> {
    let password = Bytes(password.into_bytes());
    let slot = SLOTS.acquire().await.map_err(|_| Failure::Protect)?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        Password(password).seal(endpoint)
    })
    .await
    .map_err(|_| Failure::Protect)?
}

pub(super) async fn response(
    endpoint: SocketAddrV4,
    password: Protected,
    salt: String,
    challenge: String,
) -> Result<Authentication, Failure> {
    let slot = SLOTS.acquire().await.map_err(|_| Failure::Unprotect)?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let blob = BASE64_STANDARD
            .decode(password.0)
            .map_err(|_| Failure::InvalidBlob)?;
        let plain = crypt(endpoint, Bytes(blob), false)?;
        let mut hash = Sha256::new()
            .chain_update(&plain.0)
            .chain_update(salt)
            .finalize();
        drop(plain);
        let secret = Bytes(BASE64_STANDARD.encode(hash.as_slice()).into_bytes());
        clear(&mut hash);
        let mut auth = Sha256::new()
            .chain_update(&secret.0)
            .chain_update(challenge)
            .finalize();
        let result = BASE64_STANDARD.encode(auth.as_slice());
        clear(&mut auth);
        Ok(Authentication(Bytes(result.into_bytes())))
    })
    .await
    .map_err(|_| Failure::Unprotect)?
}

fn check_secret(value: &Bytes, header: bool) -> Result<(), Failure> {
    if value.0.is_empty()
        || value.0.len() > 4096
        || value
            .0
            .iter()
            .any(|b| b.is_ascii_control() || header && !b.is_ascii_graphic())
    {
        return Err(Failure::Protect);
    }
    Ok(())
}
impl Protected {
    pub(crate) fn verify_for(&self, entropy: Vec<u8>, header: bool) -> Result<(), Failure> {
        let bytes = BASE64_STANDARD
            .decode(&self.0)
            .map_err(|_| Failure::InvalidBlob)?;
        check_secret(&bound(entropy, Bytes(bytes), false)?, header)
    }
}
fn crypt(endpoint: SocketAddrV4, input: Bytes, protect: bool) -> Result<Bytes, Failure> {
    bound(
        format!("ChainHub:obs:{endpoint}").into_bytes(),
        input,
        protect,
    )
}
fn bound(mut entropy: Vec<u8>, mut input: Bytes, protect: bool) -> Result<Bytes, Failure> {
    let error = if protect {
        Failure::Protect
    } else {
        Failure::Unprotect
    };
    if input.0.is_empty() {
        return Err(error);
    }
    let blob = |data: &mut [u8]| -> Result<_, Failure> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into().map_err(|_| error)?,
            pbData: data.as_mut_ptr(),
        })
    };
    let source = blob(&mut input.0)?;
    let extra = blob(&mut entropy)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Both input buffers live through the synchronous call. DPAPI allocates
    // the successful output with LocalAlloc, including on the decrypt path.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &source,
                ptr::null(),
                &extra,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &source,
                ptr::null_mut(),
                &extra,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(error);
        }
        let data = slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Bytes(data.to_vec());
        clear(data);
        LocalFree(output.pbData.cast());
        if result.0.is_empty() || (!protect && str::from_utf8(&result.0).is_err()) {
            return Err(error);
        }
        Ok(result)
    }
}
