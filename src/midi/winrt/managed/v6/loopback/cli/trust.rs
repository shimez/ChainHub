use super::*;
use std::{ffi::CStr, os::windows::fs::MetadataExt};
use windows_sys::Win32::{Security::Cryptography::*, Storage::FileSystem::*};

// Full Artifact Signing profile EKU from the Console in Microsoft's
// inbox-preview-17 x64 bundle. The shared 311.97.1.0 marker is insufficient.
// https://learn.microsoft.com/azure/artifact-signing/concept-certificate-management
const PROFILE: &CStr = c"1.3.6.1.4.1.311.97.887848796.91112599.422967511.803334864";
// Microsoft Identity Verification Root Certificate Authority 2020: SHA-256
// of the root public key bits, NOT a leaf key, certificate or executable.
// Prevent an unrelated locally trusted CA from asserting the same private OID.
const ROOT_KEY: &str = "4a8e906ee98e5867e0f351609a6c9a14f8e4ea6e211aed20ae6553edd120f81e";

// Only inspect the primary signer returned by this WinVerifyTrust operation;
// not a timestamp, another signature or a certificate found in a local store.
pub(super) unsafe fn publisher(state: HANDLE) -> bool {
    unsafe {
        if state.is_null() {
            return false;
        }
        let data = WTHelperProvDataFromStateData(state);
        if data.is_null() {
            return false;
        }
        let Some(signer) = WTHelperGetProvSignerFromChain(data, 0, 0, 0).as_ref() else {
            return false;
        };
        if signer.dwError != 0 || signer.csCertChain == 0 || signer.pChainContext.is_null() {
            return false;
        }
        let Some(leaf) = signer.pasCertChain.as_ref() else {
            return false;
        };
        if leaf.pCert.is_null() {
            return false;
        }
        if signer.csCertChain < 2 {
            return false;
        }
        let root = &*signer.pasCertChain.add(signer.csCertChain as usize - 1);
        let Some(info) = root.pCert.as_ref().and_then(|c| c.pCertInfo.as_ref()) else {
            return false;
        };
        let key = info.SubjectPublicKeyInfo.PublicKey;
        if key.pbData.is_null() || key.cUnusedBits != 0 {
            return false;
        }
        let bytes = std::slice::from_raw_parts(key.pbData, key.cbData as usize);
        let Ok(root_hash) = startup::revision(bytes) else {
            return false;
        };
        let mut buf = [0usize; 512];
        let mut len = size_of_val(&buf) as u32;
        let usage = buf.as_mut_ptr().cast::<CTL_USAGE>();
        if CertGetEnhancedKeyUsage(
            leaf.pCert,
            CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG,
            usage,
            &mut len,
        ) == 0
        {
            return false;
        }
        let usage = &*usage;
        if usage.rgpszUsageIdentifier.is_null() {
            return false;
        }
        let ids =
            std::slice::from_raw_parts(usage.rgpszUsageIdentifier, usage.cUsageIdentifier as usize);
        profile(
            &root_hash,
            ids.iter()
                .filter(|p| !p.is_null())
                .map(|p| CStr::from_ptr((*p).cast())),
        )
    }
}
fn profile<'a>(root: &str, mut ids: impl Iterator<Item = &'a CStr>) -> bool {
    root == ROOT_KEY && ids.any(|id| id == PROFILE)
}
#[test]
fn u01_u03_u04_u05_profile_is_not_a_leaf_or_a_generic_marker() {
    let common = c"1.3.6.1.4.1.311.97.1.0";
    let unknown = c"1.3.6.1.4.1.311.97.887848796.91112599.422967511.803334865";
    // The predicate has no image digest, version, leaf or subject argument.
    assert!(profile(ROOT_KEY, [common, PROFILE].into_iter()));
    assert!(profile(ROOT_KEY, [PROFILE, common].into_iter()));
    assert!(!profile(ROOT_KEY, [common].into_iter()));
    assert!(!profile(ROOT_KEY, [common, unknown].into_iter()));
    assert!(!profile("unknown root", [PROFILE].into_iter()));
}

// Inspect only the signed image's neutral VERSIONINFO, not a localized MUI.
pub(super) fn console(path: &[u16]) -> bool {
    unsafe {
        let size = GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, path.as_ptr(), ptr::null_mut());
        if size == 0 || size > 1024 * 1024 {
            return false;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        let block = data.as_mut_ptr().cast();
        if GetFileVersionInfoExW(FILE_VER_GET_NEUTRAL, path.as_ptr(), 0, size, block) == 0 {
            return false;
        }
        let mut translation = ptr::null_mut();
        let mut len = 0;
        if VerQueryValueW(
            block,
            w!("\\VarFileInfo\\Translation"),
            &mut translation,
            &mut len,
        ) == 0
            || len < 4
        {
            return false;
        }
        let [lang, cp] = translation.cast::<[u16; 2]>().read_unaligned();
        for (field, expected) in [
            ("OriginalFilename", "midi.exe"),
            ("ProductName", "Windows MIDI Services"),
            ("FileDescription", "Windows MIDI Services Console"),
        ] {
            let key: Vec<_> = format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{field}\0")
                .encode_utf16()
                .collect();
            let mut value = ptr::null_mut();
            if VerQueryValueW(block, key.as_ptr(), &mut value, &mut len) == 0
                || value.is_null()
                || len != expected.len() as u32 + 1
            {
                return false;
            }
            if !std::slice::from_raw_parts(value.cast::<u16>(), len as usize)
                .iter()
                .copied()
                .eq(expected.encode_utf16().chain([0]))
            {
                return false;
            }
        }
    }
    true
}

unsafe fn privileged(sid: PSID) -> bool {
    // NT SERVICE\TrustedInstaller, SYSTEM or built-in Administrators.
    const INSTALLER: [u32; 8] = [
        0x601, 0x05000000, 80, 956008885, 3418522649, 1831038044, 1853292631, 2271478464,
    ];
    unsafe {
        IsWellKnownSid(sid, WinLocalSystemSid) != 0
            || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || EqualSid(sid, INSTALLER.as_ptr().cast_mut().cast()) != 0
    }
}
fn protected(file: &File) -> bool {
    let mut buf = vec![0u32; 16384];
    let mut len = 0;
    let mut defaulted = 0;
    let mut present = 0;
    let mut owner = ptr::null_mut();
    let mut acl = ptr::null_mut();
    let sd = buf.as_mut_ptr().cast();
    // Descriptor and ACE pointers are owned by the aligned buffer until return.
    unsafe {
        if GetKernelObjectSecurity(
            file.as_raw_handle(),
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            sd,
            size_of_val(buf.as_slice()) as u32,
            &mut len,
        ) == 0
            || GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted) == 0
            || owner.is_null()
            || !privileged(owner)
            || GetSecurityDescriptorDacl(sd, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
            || IsValidAcl(acl) == 0
        {
            return false;
        }
        for i in 0..(*acl).AceCount {
            let mut raw = ptr::null_mut();
            if GetAce(acl, i.into(), &mut raw) == 0 {
                return false;
            }
            let header = &*raw.cast::<ACE_HEADER>();
            if header.AceFlags & INHERIT_ONLY_ACE as u8 != 0 || header.AceType == 1 {
                continue;
            }
            if header.AceType != 0 {
                return false;
            }
            let ace = &*raw.cast::<ACCESS_ALLOWED_ACE>();
            let read_only =
                FILE_GENERIC_READ | FILE_GENERIC_EXECUTE | GENERIC_READ | GENERIC_EXECUTE;
            if ace.Mask & !read_only != 0
                && !privileged(ptr::addr_of!(ace.SidStart).cast_mut().cast())
            {
                return false;
            }
        }
    }
    true
}
pub(super) fn pin(path: &Path, dir: bool) -> Fallible<File> {
    let f = File::options()
        .read(true)
        .share_mode(if dir {
            FILE_SHARE_READ | FILE_SHARE_WRITE
        } else {
            FILE_SHARE_READ
        })
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                MISSING
            } else {
                UNTRUSTED
            }
        })?;
    let m = f.metadata().map_err(|_| UNTRUSTED)?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || m.is_dir() != dir
        || !protected(&f)
    {
        return Err(UNTRUSTED);
    }
    Ok(f)
}
