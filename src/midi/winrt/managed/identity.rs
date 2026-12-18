use super::*;
use windows_sys::Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*};

// Neither the persistent proof nor the transient observation implements Debug.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Proof {
    Usb {
        instance: String,
        container: Uuid,
        parent: String,
        ump: Option<String>,
    },
    Ble {
        aep: String,
        address: u64,
        container: Uuid,
    }, // only verified Public
    Loop {
        pair: Uuid,
        a: bool,
    },
    Other {
        instance: String,
        function: String,
    },
    Manual,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub direction: Direction,
    pub id: String,
    pub proof: Proof,
}
impl Key {
    pub fn overlaps(&self, other: &Self) -> bool {
        self.direction == other.direction
            && (self.id.eq_ignore_ascii_case(&other.id)
                || match (&self.proof, &other.proof) {
                    (Proof::Usb { ump: Some(a), .. }, Proof::Usb { ump: Some(b), .. }) => {
                        a.eq_ignore_ascii_case(b)
                    }
                    (Proof::Loop { .. }, Proof::Loop { .. })
                    | (Proof::Other { .. }, Proof::Other { .. }) => self.proof == other.proof,
                    (Proof::Ble { container: a, .. }, Proof::Ble { container: b, .. }) => a == b,
                    _ => false,
                })
    }
    pub fn ble(&self) -> bool {
        matches!(self.proof, Proof::Ble { .. })
    }
}

#[derive(Clone)]
pub(super) struct Row {
    pub key: Key,
    pub container: Option<Uuid>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AddressType {
    Public,
    Random,
    Unknown,
}
#[derive(Clone)]
pub(super) struct Aep {
    pub id: String,
    pub container: Uuid,
    pub address: u64,
    pub kind: AddressType,
    pub paired: bool,
    pub connected: bool,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Match {
    Available,
    Missing,
    Offline,
    Review,
    Ambiguous,
}

pub(super) fn assess(key: &Key, rows: &[Row], devices: &[Aep]) -> Match {
    use Match::*;
    let mut candidates = rows.iter().filter(|r| {
        r.key.direction == key.direction
            && (key.overlaps(&r.key)
                || matches!(key.proof,Proof::Ble{container,..} if Some(container)==r.container))
    });
    let Some(row) = candidates.next() else {
        return Missing;
    };
    if candidates.next().is_some() {
        return Ambiguous;
    }
    if key.id.is_empty() || key.id != row.key.id {
        return Review;
    }
    if let Proof::Ble {
        aep,
        container,
        address,
    } = &key.proof
    {
        if row.container != Some(*container)
            || container.is_nil()
            || !matches!(row.key.proof, Proof::Manual)
            || *address == 0
            || *address >= 1 << 48
            || aep.is_empty()
        {
            return Review;
        }
        let mut possible = devices
            .iter()
            .filter(|d| d.id == *aep || d.container == *container || d.address == *address);
        let Some(d) = possible.next() else {
            return Missing;
        };
        if possible.next().is_some() {
            return Ambiguous;
        }
        if !d.paired
            || d.kind != AddressType::Public
            || d.id != *aep
            || d.container != *container
            || d.address != *address
        {
            return Review;
        }
        if !d.connected {
            return Offline;
        }
    } else if key.proof != row.key.proof {
        return Review;
    }
    Available
}

pub(super) const LOOP: Uuid = Uuid::from_u128(0x942bf02d_93c0_4ea8_b03e_d51156ca75e1);
fn string(words: &[u16]) -> Option<String> {
    let (&0, body) = words.split_last()? else {
        return None;
    };
    if body.contains(&0) {
        return None;
    }
    String::from_utf16(body)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

// Missing metadata and invalid reads are distinct. Only absent 52 permits
// treating the interface itself as the UMP (H-FIX-01).
pub(super) fn metadata(
    path: &str,
    read: impl Fn(&str, u32, u32) -> std::result::Result<Vec<u16>, CONFIGRET>,
) -> std::result::Result<(Option<String>, Option<Proof>), CONFIGRET> {
    let link = match read(path, 52, DEVPROP_TYPE_STRING) {
        Ok(v) => Some(string(&v).ok_or(CR_INVALID_DATA)?),
        Err(CR_NO_SUCH_VALUE) => None,
        Err(e) => return Err(e),
    };
    let ump = link.as_deref().unwrap_or(path);
    let data = match read(ump, 1, DEVPROP_TYPE_GUID) {
        Err(CR_NO_SUCH_VALUE) => return Ok((link, None)),
        v => v?,
    };
    let bytes: Vec<_> = data.into_iter().flat_map(u16::to_le_bytes).collect();
    let guid = Uuid::from_slice_le(&bytes).map_err(|_| CR_INVALID_DATA)?;
    if guid != LOOP {
        return Ok((link, None));
    }
    let pair = string(&read(ump, 905, DEVPROP_TYPE_STRING)?)
        .and_then(|s| Uuid::parse_str(&s).ok())
        .filter(|u| !u.is_nil())
        .ok_or(CR_INVALID_DATA)?;
    let a = match ump.to_ascii_uppercase().split('#').nth(2) {
        Some(s) if s.starts_with("MIDIU_LOOP_A_") => true,
        Some(s) if s.starts_with("MIDIU_LOOP_B_") => false,
        _ => return Err(CR_INVALID_DATA),
    };
    Ok((link, Some(Proof::Loop { pair, a })))
}

fn parent(instance: &str) -> Option<String> {
    let mut id: Vec<_> = instance.encode_utf16().chain([0]).collect();
    let (mut node, mut parent) = (0, 0);
    let mut buf = [u16::MAX; 512];
    // SAFETY: writable terminated ID and output buffer sized in UTF-16 units.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, id.as_mut_ptr(), 0) != CR_SUCCESS
            || CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS
            || CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) != CR_SUCCESS
        {
            return None;
        }
    }
    string(&buf[..=buf.iter().position(|&x| x == 0)?])
}

pub(super) fn describe(
    direction: Direction,
    id: String,
    instance: Option<String>,
    container: Option<Uuid>,
) -> Row {
    let classify = || {
        let (ump, pair) = metadata(&id, crate::midi::property::property).ok()?;
        if pair.is_some() {
            return pair;
        }
        let instance = instance?;
        let parent = parent(&instance)?;
        if parent.to_ascii_uppercase().starts_with("USB\\") {
            return Some(Proof::Usb {
                instance,
                container: container?,
                parent,
                ump,
            });
        }
        // Positive evidence of a persistent local function only. Never infer
        // Other from a failed Container/AEP join, SWD or Bluetooth ancestry.
        if instance.to_ascii_uppercase().starts_with("PCI\\")
            && parent.to_ascii_uppercase().starts_with("PCI\\")
        {
            return Some(Proof::Other {
                instance,
                function: ump?,
            });
        }
        None
    };
    let proof = classify().unwrap_or(Proof::Manual);
    Row {
        key: Key {
            direction,
            id,
            proof,
        },
        container,
    }
}
