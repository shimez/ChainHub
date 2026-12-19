//! The Run command and the ownership receipt must be committed together.
use super::{Error, Pair, Store};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::{CommitTransaction, CreateTransaction},
        System::Registry::*,
    },
    core::w,
};

#[derive(Default)]
pub(super) struct Registry;

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const OWNER: *const u16 = w!("Software\\ChainHub");
const NAME: *const u16 = w!("ChainHub");
const RECEIPT: *const u16 = w!("SignInRegistration");

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
struct Transaction(HANDLE);
impl Drop for Transaction {
    // Closing the last uncommitted handle rolls back both keys.
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Key {
    fn open(path: *const u16, tx: Option<&Transaction>) -> Result<Option<Self>, Error> {
        let mut key = null_mut();
        let status = unsafe {
            if let Some(tx) = tx {
                RegCreateKeyTransactedW(
                    HKEY_CURRENT_USER,
                    path,
                    0,
                    null_mut(),
                    0,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    null(),
                    &mut key,
                    null_mut(),
                    tx.0,
                    null(),
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_QUERY_VALUE, &mut key)
            }
        };
        match status {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND if tx.is_none() => Ok(None),
            _ => Err(Error::Access),
        }
    }
    fn get(&self, name: *const u16) -> Result<Option<String>, Error> {
        let mut data = [0u16; 300];
        let mut size = size_of_val(&data) as u32;
        let mut kind = 0;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                name,
                null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut size,
            )
        };
        // An unknown type or malformed string must never look absent or owned.
        match status {
            ERROR_FILE_NOT_FOUND => Ok(None),
            ERROR_SUCCESS
                if kind == REG_SZ
                    && size >= 2
                    && size.is_multiple_of(2)
                    && data[size as usize / 2 - 1] == 0 =>
            {
                Ok(Some(
                    String::from_utf16(&data[..size as usize / 2 - 1]).unwrap_or_default(),
                ))
            }
            ERROR_SUCCESS | ERROR_MORE_DATA => Ok(Some(String::new())),
            _ => Err(Error::Access),
        }
    }
    fn set(&self, name: *const u16, value: Option<&str>) -> Result<(), Error> {
        let status = unsafe {
            if let Some(value) = value {
                let data: Vec<_> = value.encode_utf16().chain([0]).collect();
                RegSetValueExW(
                    self.0,
                    name,
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    size_of_val(data.as_slice()) as u32,
                )
            } else {
                RegDeleteValueW(self.0, name)
            }
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(Error::Access)
        }
    }
}

impl Store for Registry {
    fn read(&self) -> Result<Pair, Error> {
        let read = |path, name| {
            Ok(Key::open(path, None)?
                .map(|key| key.get(name))
                .transpose()?
                .flatten())
        };
        Ok(Pair {
            run: read(RUN, NAME)?,
            owner: read(OWNER, RECEIPT)?,
        })
    }
    fn replace(&mut self, expected: &Pair, new: &Pair) -> Result<(), Error> {
        let handle = unsafe { CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 2000, null()) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(Error::Access);
        }
        let tx = Transaction(handle);
        let run = Key::open(RUN, Some(&tx))?.ok_or(Error::Access)?;
        let owner = Key::open(OWNER, Some(&tx))?.ok_or(Error::Access)?;
        if run.get(NAME)? != expected.run || owner.get(RECEIPT)? != expected.owner {
            return Err(Error::Conflict);
        }
        run.set(NAME, new.run.as_deref())?;
        owner.set(RECEIPT, new.owner.as_deref())?;
        drop((run, owner));
        if unsafe { CommitTransaction(tx.0) } == 0 {
            return Err(Error::Access);
        }
        Ok(())
    }
}
