//! All WinMM driver calls run on enumeration or single-handle owner threads.
use super::*;
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    Foundation::DEVPROPKEY,
    Media::{
        Audio::*, MM_MIM_DATA, MM_MIM_ERROR, MM_MIM_LONGDATA, MM_MIM_LONGERROR, MM_MIM_MOREDATA,
        Multimedia::*,
    },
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

// Microsoft MIDI MidiDefs.h: AssociatedUMP, TransportLayer and
// VirtualMidiEndpointAssociator. Missing metadata is not evidence of a link.
pub(super) fn loopback(binding: &Binding) -> Option<Endpoint> {
    let path = match binding {
        Binding::Interface { path } => path,
        Binding::Pnp { port_key, .. } => port_key,
        _ => return None,
    };
    resolve_loopback(path, property)
}

pub(super) fn property(path: &str, pid: u32, kind: u32) -> Result<Vec<u16>, CONFIGRET> {
    let path: Vec<_> = path.encode_utf16().chain([0]).collect();
    let key = DEVPROPKEY {
        fmtid: windows_sys::core::GUID::from_u128(0x3f114a6a_11fa_4bd0_9d2c_6b7780cd80ad),
        pid,
    };
    let mut data = vec![0u16; 2048];
    let mut size = (data.len() * 2) as u32;
    let mut ty = 0;
    let rc = unsafe {
        CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &key,
            &mut ty,
            data.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    if rc != CR_SUCCESS {
        return Err(rc);
    }
    if ty != kind || !size.is_multiple_of(2) {
        return Err(CR_INVALID_DATA);
    }
    data.truncate(size as usize / 2);
    Ok(data)
}

fn resolve_loopback(
    path: &str,
    read: impl Fn(&str, u32, u32) -> Result<Vec<u16>, CONFIGRET>,
) -> Option<Endpoint> {
    // WinMM can expose the UMP interface itself. Only a missing association
    // permits that interpretation; a failed or malformed query does not.
    let associated = match read(path, 52, DEVPROP_TYPE_STRING) {
        Ok(value) => Some(text(&value)?),
        Err(CR_NO_SUCH_VALUE) => None,
        Err(_) => return None,
    };
    let ump = associated.as_deref().unwrap_or(path);
    let transport = read(ump, 1, DEVPROP_TYPE_GUID).ok()?;
    let bytes: Vec<_> = transport.into_iter().flat_map(u16::to_le_bytes).collect();
    if bytes != Uuid::from_u128(0x942bf02d_93c0_4ea8_b03e_d51156ca75e1).to_bytes_le() {
        return None;
    }
    let pair = text(&read(ump, 905, DEVPROP_TYPE_STRING).ok()?)?;
    let side_a = match ump.to_ascii_uppercase().split('#').nth(2)? {
        s if s.starts_with("MIDIU_LOOP_A_") => true,
        s if s.starts_with("MIDIU_LOOP_B_") => false,
        _ => return None,
    };
    Some(Endpoint { pair, side_a })
}

#[test]
fn loopback_requires_confirmed_transport_pair_and_side() {
    let a = r"\\?\swd#midisrv#midiu_loop_a_test#{interface}";
    let b = r"\\?\swd#midisrv#midiu_loop_b_test#{interface}";
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let transport = vec![
        0xf02d, 0x942b, 0x93c0, 0x4ea8, 0x3eb0, 0x11d5, 0xca56, 0xe175,
    ];
    let probe = |path: &str, link: Result<Vec<u16>, CONFIGRET>, guid: Vec<u16>, pair: &str| {
        resolve_loopback(path, |p, id, ty| match (id, ty) {
            (52, DEVPROP_TYPE_STRING) => link.clone(),
            (1, DEVPROP_TYPE_GUID) => Ok(guid.clone()),
            (905, DEVPROP_TYPE_STRING) if p == a => Ok(wide(pair)),
            (905, DEVPROP_TYPE_STRING) => Ok(wide("other")),
            _ => panic!("unexpected property"),
        })
    };
    let expected = Some(Endpoint {
        pair: "test".into(),
        side_a: true,
    });
    assert_eq!(probe(b, Ok(wide(a)), transport.clone(), "test"), expected);
    let missing = Err(CR_NO_SUCH_VALUE);
    assert_eq!(
        probe(a, missing.clone(), transport.clone(), "test"),
        expected
    );
    assert_eq!(
        probe(b, missing.clone(), transport.clone(), "test"),
        Some(Endpoint {
            pair: "other".into(),
            side_a: false
        })
    );
    for link in [
        Err(CR_FAILURE),
        Err(CR_INVALID_DATA),
        Ok(wide("")),
        Ok(vec![65]),
    ] {
        assert_eq!(probe(a, link, transport.clone(), "test"), None);
    }
    assert_eq!(probe(a, missing.clone(), vec![0; 8], "test"), None);
    assert_eq!(probe(a, missing.clone(), transport.clone(), " "), None);
    assert_eq!(probe("unknown", missing, transport, "test"), None);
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
        endpoint: loopback(&binding),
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
    let _ = std::panic::catch_unwind(|| notification(msg, key, data as u32, ms as u32));
}
pub(super) fn notification(msg: u32, key: usize, data: u32, ms: u32) {
    match msg {
        MM_MIM_DATA | MM_MIM_MOREDATA => receive(key, data, ms),
        MM_MIM_ERROR | MM_MIM_LONGERROR => excluded(key, true),
        MM_MIM_LONGDATA => excluded(key, false),
        _ => {}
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
