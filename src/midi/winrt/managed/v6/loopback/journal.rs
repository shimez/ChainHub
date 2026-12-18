use super::*;
use std::{
    io::{Read, Write},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::Cryptography::*,
        System::{EventLog::*, Threading::*},
    },
    core::w,
};

pub(super) struct Exclusive(HANDLE);
impl Exclusive {
    pub fn acquire() -> Fallible<Self> {
        // Only the creator proceeds. No wait or cross-thread mutex ownership.
        unsafe {
            let h = CreateMutexW(ptr::null(), 0, w!("Global\\ChainHub.StandardLoopback"));
            if h.is_null() {
                return Err(CONFLICT);
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return Err(CONFLICT);
            }
            Ok(Self(h))
        }
    }
}
impl Drop for Exclusive {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Phase {
    Unmanaged,
    Creating,
    Verifying,
    Pending,
    Active,
    Retiring,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub phase: Phase,
    pub generation: Uuid,
    pub operation: Uuid,
    pub pair: Option<Uuid>,
    pub response: Option<Uuid>,
    pub revision: String,
    pub next: Option<String>,
    pub targets: Vec<(Uuid, String)>,
    pub before: Vec<Uuid>,
    pub observed: u64,
    pub boot: u64,
    pub uncertain: bool,
}
impl Default for Record {
    fn default() -> Self {
        Self {
            phase: Phase::Unmanaged,
            generation: Uuid::nil(),
            operation: Uuid::nil(),
            pair: None,
            response: None,
            revision: String::new(),
            next: None,
            targets: vec![],
            before: vec![],
            observed: 0,
            boot: 0,
            uncertain: false,
        }
    }
}
pub(super) fn clock() -> Fallible<(u64, u64)> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| CONFLICT)?
        .as_millis() as u64;
    Ok((now, boot_event().unwrap_or_default()))
}
// A clock jump is not a reboot. A missing/cleared log is not proof either.
fn boot_event() -> Option<u64> {
    let mut buf = [0u16; 4096];
    let (mut event, mut returned, mut used) = (0, 0, 0);
    unsafe {
        let query = EvtQuery(
            0,
            w!("System"),
            w!("*[System[Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=12]]"),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        );
        if query == 0 {
            return None;
        }
        let ok = EvtNext(query, 1, &mut event, 500, 0, &mut returned);
        EvtClose(query);
        if ok == 0 || returned != 1 {
            return None;
        }
        let ok = EvtRender(
            0,
            event,
            EvtRenderEventXml,
            size_of_val(&buf) as u32,
            buf.as_mut_ptr().cast(),
            &mut used,
            &mut returned,
        );
        EvtClose(event);
        if ok == 0 {
            return None;
        }
    }
    let xml = String::from_utf16(&buf[..used as usize / 2]).ok()?;
    xml.split_once("<EventRecordID>")?
        .1
        .split_once('<')?
        .0
        .parse()
        .ok()
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    record: Record,
    seal: Vec<u8>,
}
// Bind the evidence to the local profile and configuration directory.
// Never feed the configuration or its credentials into this seal.
fn seal(dir: &Path, record: &Record, mut data: Vec<u8>, protect: bool) -> Fallible<Vec<u8>> {
    let scope = dir.canonicalize().map_err(|_| RECORD)?;
    let mut extra = serde_json::to_vec(&(scope, record)).map_err(|_| RECORD)?;
    let blob = |v: &mut Vec<u8>| CRYPT_INTEGER_BLOB {
        cbData: v.len() as u32,
        pbData: v.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &blob(&mut data),
                ptr::null(),
                &blob(&mut extra),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &blob(&mut data),
                ptr::null_mut(),
                &blob(&mut extra),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(RECORD);
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}
const TAG: &[u8] = b"ChainHub/Loopback/v1";
pub(super) const NAME: &str = "loopback-management.json";
pub(super) struct Journal<'a> {
    pub dir: &'a Path,
    pub r: Record,
    original: Option<Vec<u8>>,
}
fn read(dir: &Path) -> Fallible<Option<Vec<u8>>> {
    let f = match store::open(&dir.join(NAME), false) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(RECORD),
    };
    store::security(&f).map_err(|_| RECORD)?;
    let mut b = vec![];
    f.take(65537).read_to_end(&mut b).map_err(|_| RECORD)?;
    if b.len() > 65536 {
        return Err(RECORD);
    }
    Ok(Some(b))
}
impl<'a> Journal<'a> {
    pub fn load(dir: &'a Path) -> Fallible<Self> {
        let original = read(dir)?;
        let r = if let Some(data) = &original {
            let e: Envelope = serde_json::from_slice(data).map_err(|_| RECORD)?;
            if e.version != 1 || seal(dir, &e.record, e.seal, false)? != TAG {
                return Err(RECORD);
            }
            e.record
        } else {
            Record::default()
        };
        Ok(Self { dir, r, original })
    }
    pub fn check(&self) -> Fallible<()> {
        if read(self.dir)? != self.original {
            return Err(CONFLICT);
        }
        Ok(())
    }
    fn write(&self, path: &Path, data: &[u8]) -> Fallible<()> {
        let io = || -> io::Result<()> {
            let descriptor = store::security(&store::open(&self.dir.join("config.json"), false)?)?;
            let mut f = store::open(path, true)?;
            if store::security(&f)? != descriptor {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            f.write_all(data)?;
            f.sync_all()?;
            drop(f);
            if fs::read(path)? != data {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(())
        };
        io().map_err(|_| RECORD)
    }
    pub fn preserve(&self) -> Fallible<()> {
        self.check()?;
        let data = self.original.as_ref().ok_or(RECORD)?;
        self.write(
            &self
                .dir
                .join(format!("loopback-{}.evidence", Uuid::new_v4())),
            data,
        )
    }
    pub fn preserve_response(&self) -> Fallible<()> {
        let data = serde_json::to_vec(&Envelope {
            version: 1,
            record: self.r.clone(),
            seal: seal(self.dir, &self.r, TAG.to_vec(), true)?,
        })
        .map_err(|_| RECORD)?;
        self.write(
            &self
                .dir
                .join(format!("loopback-{}.response", self.r.operation)),
            &data,
        )
    }
    pub fn recover_response(&mut self) -> Fallible<()> {
        let path = self
            .dir
            .join(format!("loopback-{}.response", self.r.operation));
        let f = store::open(&path, false).map_err(|_| RECORD)?;
        store::security(&f).map_err(|_| RECORD)?;
        let e: Envelope = serde_json::from_reader(f.take(65536)).map_err(|_| RECORD)?;
        if e.version != 1 || seal(self.dir, &e.record, e.seal, false)? != TAG {
            return Err(RECORD);
        }
        let id = e.record.response.ok_or(RECORD)?;
        let mut expected = self.r.clone();
        expected.phase = Phase::Verifying;
        expected.generation = e.record.generation;
        expected.uncertain = false;
        expected.response = Some(id);
        if id.is_nil()
            || Some(id) == self.r.pair
            || self.r.before.contains(&id)
            || serde_json::to_vec(&expected).ok() != serde_json::to_vec(&e.record).ok()
        {
            return Err(RECORD);
        }
        self.r = expected;
        Ok(())
    }
    pub fn publish(&mut self, phase: Phase) -> Fallible<()> {
        self.check()?;
        self.r.phase = phase;
        self.r.generation = Uuid::new_v4();
        let envelope = Envelope {
            version: 1,
            record: self.r.clone(),
            seal: seal(self.dir, &self.r, TAG.to_vec(), true)?,
        };
        let bytes = serde_json::to_vec_pretty(&envelope).map_err(|_| RECORD)?;
        let tmp = self.dir.join(format!("loopback-{}.tmp", self.r.generation));
        self.write(&tmp, &bytes)?;
        self.check()?;
        let dest = self.dir.join(NAME);
        if self.original.is_none() {
            fs::hard_link(&tmp, &dest).map_err(|_| RECORD)?;
            let _ = fs::remove_file(tmp);
        } else {
            // Leave the fully flushed candidate for diagnosis on replace failure.
            fs::rename(tmp, dest).map_err(|_| RECORD)?;
        }
        self.original = Some(bytes);
        self.check()
    }
}
