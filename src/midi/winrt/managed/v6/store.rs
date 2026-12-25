//! The original is immutable. Open all files in the same directory, never
//! follow a reparse point, and compare security before writing any payload.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
};
use windows_sys::Win32::{Security::*, Storage::FileSystem::*};

pub(super) fn security(file: &File) -> io::Result<Vec<u32>> {
    let m = file.metadata()?;
    if m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_ENCRYPTED) != 0
        || !m.is_file()
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut descriptor = vec![0u32; 16384];
    let mut size = 0;
    let mut present = 0;
    let mut defaulted = 0;
    let mut acl = std::ptr::null_mut();
    // Self-relative descriptor, aligned storage; the ACL pointer is borrowed
    // only for the duration of these checks. A missing/null DACL is unsafe.
    unsafe {
        let sd = descriptor.as_mut_ptr().cast();
        if GetKernelObjectSecurity(
            file.as_raw_handle(),
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            sd,
            65536,
            &mut size,
        ) == 0
            || GetSecurityDescriptorDacl(sd, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
            || IsValidAcl(acl) == 0
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    descriptor.truncate((size as usize).div_ceil(4));
    Ok(descriptor)
}
pub(super) fn open(path: &Path, create: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(create)
        .create_new(create)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}
fn same(file: &File, descriptor: &[u32]) -> io::Result<()> {
    if security(file)? != descriptor {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
fn read(file: &mut File) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}
pub(super) struct Disk {
    pub bytes: Vec<u8>,
    pub revision: String,
    pub model: Model,
}

#[derive(Clone, Copy)]
pub(super) enum Backup {
    Http,
    MidiGroup,
}
impl Backup {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::MidiGroup => "midi-group",
        }
    }
}
/// Offline rollback only. The caller must stop the application, identify both
/// revisions and retain a copy of the newer configuration before invoking it.
#[allow(dead_code)]
pub(super) fn restore_121(
    dir: &Path,
    current: &str,
    source: Backup,
    original: &str,
) -> Check<String> {
    if original.len() != 64 || !original.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Invalid);
    }
    let old = Disk::load(dir)?;
    if old.revision != current || !(old.model.raw.requires_http_v1() || old.model.has_usb_group()) {
        return Err(Error::Conflict);
    }
    let descriptor = security(&open(&dir.join("config.json"), false)?)?;
    let mut backup = open(
        &dir.join(format!("config.pre-{}.{original}.bak", source.label())),
        false,
    )?;
    same(&backup, &descriptor)?;
    let bytes = read(&mut backup)?;
    let target = Model::disk(&bytes)?;
    if startup::revision(&bytes)? != original
        || target.raw.requires_http_v1()
        || target.has_usb_group()
    {
        return Err(Error::Invalid);
    }
    save(dir, &old, &bytes, Inject::None, || {
        same(&backup, &descriptor)?;
        Ok(())
    })
}
impl Disk {
    pub fn load(dir: &Path) -> Check<Self> {
        let bytes = read(&mut open(&dir.join("config.json"), false)?)?;
        let revision = startup::revision(&bytes)?;
        // Do not reflect a parser's free-form disk error into an HTTP response.
        let model = Model::disk(&bytes).map_err(|err| match err {
            Error::Config(e) if e.obsolete() => Error::Config(ConfigError {
                detail: e.detail,
                path: e.path,
                reason: "廃止された設定です".into(),
                related_triggers: vec![],
            }),
            _ => Error::Invalid,
        })?;
        Ok(Self {
            bytes,
            revision,
            model,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Inject {
    #[default]
    None,
    #[cfg(test)]
    Short,
    #[cfg(test)]
    Corrupt,
    #[cfg(test)]
    Protection,
    #[cfg(test)]
    Conflict,
    #[cfg(test)]
    Replace,
    #[cfg(test)]
    Switch,
    #[cfg(test)]
    Expired,
}
pub(super) fn save(
    dir: &Path,
    old: &Disk,
    next: &[u8],
    _inject: Inject,
    verify: impl FnOnce() -> Check<()>,
) -> Check<String> {
    let path = dir.join("config.json");
    let check = || -> Check<File> {
        let mut f = open(&path, false)?;
        if read(&mut f)? != old.bytes {
            return Err(Error::Conflict);
        }
        Ok(f)
    };
    let descriptor = security(&check()?)?;
    let mut backups = vec![];
    let next_model = Model::disk(next)?;
    let first_group = !old.model.has_usb_group() && next_model.has_usb_group();
    let candidate = next_model.raw;
    let first_output = !old.model.raw.requires_keyboard_v2() && candidate.requires_keyboard_v2();
    let first_http = !old.model.raw.requires_http_v1() && candidate.requires_http_v1();
    for (needed, label) in [
        (old.model.legacy, "4.1"),
        (first_output, "keyboard"),
        (first_http, Backup::Http.label()),
        (first_group, Backup::MidiGroup.label()),
    ] {
        if !needed {
            continue;
        }
        let bak = dir.join(format!("config.pre-{label}.{}.bak", old.revision));
        let mut f = match open(&bak, true) {
            Ok(mut f) => {
                same(&f, &descriptor)?;
                #[cfg(test)]
                if _inject == Inject::Protection {
                    return Err(Error::Save);
                }
                #[cfg(not(test))]
                let payload = &old.bytes;
                #[cfg(test)]
                let mut payload = old.bytes.clone();
                #[cfg(test)]
                match _inject {
                    Inject::Short => {
                        payload.pop();
                    }
                    Inject::Corrupt => payload[0] ^= 1,
                    _ => (),
                }
                f.write_all(payload.as_slice())?;
                f.sync_all()?;
                f
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => open(&bak, false)?,
            Err(e) => return Err(e.into()),
        };
        if read(&mut f)? != old.bytes {
            return Err(Error::Save);
        }
        same(&f, &descriptor)?;
        backups.push(f)
    }
    let revision = startup::revision(next)?;
    let tmp = dir.join(format!("{}.tmp", Uuid::new_v4()));
    let mut file = open(&tmp, true)?;
    let publish = || -> Check<String> {
        same(&file, &descriptor)?;
        file.write_all(next)?;
        file.sync_all()?;
        drop(file);
        for bak in &backups {
            same(bak, &descriptor)?
        }
        #[cfg(test)]
        if _inject == Inject::Conflict {
            fs::OpenOptions::new()
                .append(true)
                .open(&path)?
                .write_all(b" ")?;
        }
        let guard = check()?;
        same(&guard, &descriptor)?;
        verify()?;
        drop(guard);
        // Windows rename uses MoveFileExW(REPLACE_EXISTING), as in startup.
        // The final external-writer window between close and replace remains.
        #[cfg(test)]
        if _inject == Inject::Replace {
            return Err(Error::Save);
        }
        fs::rename(&tmp, &path)?;
        Ok(revision)
    };
    let result = publish();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
