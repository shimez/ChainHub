//! All WinMM driver calls run on enumeration or single-handle owner threads.
use super::*;
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    Media::{Audio::*, MM_MIM_DATA, MM_MIM_MOREDATA, Multimedia::*},
};

fn text(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|&x| x == 0)?;
    String::from_utf16(&buf[..end])
        .ok()
        .filter(|s| !s.trim().is_empty())
}

fn query(input: bool, n: usize, size: u32, data: u32) -> Option<String> {
    let message = if input { midiInMessage } else { midiOutMessage };
    let mut bytes = 0u32;
    // DRV_QUERY* uses the current device index, not an opened handle.
    unsafe {
        if message(n as _, size, (&mut bytes as *mut u32) as usize, 0) != 0
            || !(4..=65536).contains(&bytes)
            || !bytes.is_multiple_of(2)
        {
            return None;
        }
        let mut buf = vec![u16::MAX; bytes as usize / 2];
        if message(n as _, data, buf.as_mut_ptr() as usize, bytes as usize) != 0 {
            return None;
        }
        text(&buf)
    }
}

// Only a driver-provided endpoint key resolvable by Configuration Manager
// is usable. Never join the Bluetooth parent and WinMM by friendly name.
fn pnp(port_key: String) -> Option<Binding> {
    let wide: Vec<_> = port_key.encode_utf16().chain([0]).collect();
    let mut instance = [0u16; 256];
    let mut size = size_of_val(&instance) as u32;
    let mut kind = 0;
    let mut node = 0;
    let mut guid = [0u8; 16];
    unsafe {
        if CM_Get_Device_Interface_PropertyW(
            wide.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            instance.as_mut_ptr().cast(),
            &mut size,
            0,
        ) != 0
            || kind != DEVPROP_TYPE_STRING
            || CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) != 0
        {
            return None;
        }
        size = 16;
        if CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_ContainerId,
            &mut kind,
            guid.as_mut_ptr(),
            &mut size,
            0,
        ) != 0
            || kind != DEVPROP_TYPE_GUID
            || size != 16
        {
            return None;
        }
    }
    let container_id = Uuid::from_bytes_le(guid);
    if container_id.is_nil() {
        return None;
    }
    Some(Binding::Pnp {
        instance_id: text(&instance)?,
        container_id,
        port_key,
    })
}

fn port(input: bool, index: u32) -> Option<Port> {
    let n = index as usize;
    let name = unsafe {
        if input {
            let mut c = MIDIINCAPSW::default();
            if midiInGetDevCapsW(n, &mut c, size_of_val(&c) as u32) != 0 {
                return None;
            }
            c.szPname
        } else {
            let mut c = MIDIOUTCAPSW::default();
            if midiOutGetDevCapsW(n, &mut c, size_of_val(&c) as u32) != 0 {
                return None;
            }
            c.szPname
        }
    };
    let binding = query(
        input,
        n,
        DRV_QUERYDEVICEINTERFACESIZE,
        DRV_QUERYDEVICEINTERFACE,
    )
    .map(|path| Binding::Interface { path })
    .or_else(|| {
        query(
            input,
            n,
            DRV_QUERYFUNCTIONINSTANCEIDSIZE,
            DRV_QUERYFUNCTIONINSTANCEID,
        )
        .and_then(pnp)
    })
    .unwrap_or(Binding::Manual {});
    Some(Port {
        input,
        index,
        name: text(&name).unwrap_or_else(|| "MIDI".into()),
        binding,
    })
}

pub(super) struct Win;
impl Driver for Win {
    fn list(&self) -> Vec<Port> {
        let mut ports = vec![];
        for input in [true, false] {
            let count = unsafe {
                if input {
                    midiInGetNumDevs()
                } else {
                    midiOutGetNumDevs()
                }
            };
            ports.extend((0..count).filter_map(|i| port(input, i)));
        }
        ports
    }
    fn open(&self, p: &Port, key: usize) -> Result<Box<dyn Handle>, u32> {
        let mut h = std::ptr::null_mut();
        let code = unsafe {
            if p.input {
                midiInOpen(
                    &mut h,
                    p.index,
                    callback as *const () as usize,
                    key,
                    CALLBACK_FUNCTION,
                )
            } else {
                midiOutOpen(&mut h, p.index, 0, 0, 0)
            }
        };
        if code != 0 {
            return Err(code);
        }
        Ok(Box::new(Owned(h, p.input)))
    }
}

struct Owned(*mut std::ffi::c_void, bool);
impl Handle for Owned {
    fn verify(&self, p: &Port) -> bool {
        let mut index = u32::MAX;
        let code = unsafe {
            if self.1 {
                midiInGetID(self.0, &mut index)
            } else {
                midiOutGetID(self.0, &mut index)
            }
        };
        code == 0 && index == p.index && port(self.1, index).as_ref() == Some(p)
    }
    fn start(&self) -> u32 {
        unsafe { midiInStart(self.0) }
    }
    fn send(&self, word: u32) -> u32 {
        unsafe { midiOutShortMsg(self.0, word) }
    }
    fn stop(&self) -> u32 {
        unsafe { midiInStop(self.0) }
    }
    fn close(&self) -> u32 {
        unsafe {
            if self.1 {
                midiInClose(self.0)
            } else {
                midiOutClose(self.0)
            }
        }
    }
}

unsafe extern "system" fn callback(_: HMIDIIN, msg: u32, key: usize, data: usize, ms: usize) {
    if matches!(msg, MM_MIM_DATA | MM_MIM_MOREDATA) {
        let _ = std::panic::catch_unwind(|| receive(key, data as u32, ms as u32));
    }
}

#[test]
#[ignore = "enumeration only; requires a Windows MIDI environment"]
fn enumerate() {
    for p in Win.list() {
        let function = query(
            p.input,
            p.index as usize,
            DRV_QUERYFUNCTIONINSTANCEIDSIZE,
            DRV_QUERYFUNCTIONINSTANCEID,
        );
        println!(
            "{} {} {}: manual={} function_key={} pnp={}",
            p.input,
            p.index,
            p.name,
            p.manual(),
            function.is_some(),
            function.and_then(pnp).is_some()
        );
    }
}
