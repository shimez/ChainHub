//! MP-C1. Keep selection and live admission closed until watcher integration.
use super::*;
pub(in super::super) const GROUP_RUNTIME: bool = false;

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct UsbGroup {
    pub instance: String,
    pub parent: String,
    pub container: Uuid,
    pub ump: String,
    pub transport: Uuid,
    pub group: u8,
}

// Keep partial evidence even when describe() must fall back to Manual.
#[derive(Default, Clone, PartialEq, Eq)]
pub(in super::super) struct Observation {
    pub parent: Option<String>,
    pub ump: Option<String>,
    pub transport: Option<Uuid>,
    pub group: Option<u8>,
}

pub(super) fn group_index(words: &[u16]) -> Option<u8> {
    match words {
        [n @ 0..=15, 0] => Some(*n as u8),
        _ => None,
    }
}

#[test]
fn group_index_range_and_both_words() {
    assert_eq!(group_index(&[0, 0]), Some(0));
    assert_eq!(group_index(&[15, 0]), Some(15));
    for bad in [&[][..], &[1], &[1, 0, 0], &[16, 0], &[0, 1]] {
        assert_eq!(group_index(bad), None)
    }
}

#[test]
fn group_metadata_uses_interface_not_ump() {
    for value in [Some(0), Some(15), None] {
        let mut o = Observation {
            parent: Some("USB\\p".into()),
            ..Default::default()
        };
        read_metadata(
            "midi",
            |path, pid, ty| match (path, pid, ty) {
                ("midi", 52, DEVPROP_TYPE_STRING) => Ok("ump\0".encode_utf16().collect()),
                ("ump", 1, DEVPROP_TYPE_GUID) => Ok(vec![1; 8]),
                ("midi", 18, DEVPROP_TYPE_UINT32) => {
                    value.map(|v| vec![v, 0]).ok_or(CR_NO_SUCH_VALUE)
                }
                _ => panic!("unexpected property"),
            },
            Some(&mut o),
        )
        .unwrap();
        assert_eq!(o.group, value.map(|v| v as u8));
        assert_eq!(o.ump.as_deref(), Some("ump"));
        assert!(o.transport.is_some());
    }
}

fn same(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a,b),(Some(x),Some(y)) if x.eq_ignore_ascii_case(y))
}

impl Row {
    fn related(&self, other: &Self) -> bool {
        self.key.direction == other.key.direction
            && (self.key.id.eq_ignore_ascii_case(&other.key.id)
                || same(self.usb.ump.as_deref(), other.usb.ump.as_deref())
                || same(self.usb.parent.as_deref(), other.usb.parent.as_deref())
                || self.container.is_some() && self.container == other.container)
    }
    fn group_proof(&self) -> Option<UsbGroup> {
        let Proof::Usb {
            instance,
            parent,
            container,
            ump: Some(ump),
        } = &self.key.proof
        else {
            return None;
        };
        if self.usb.parent.as_ref() != Some(parent)
            || self.container != Some(*container)
            || self.usb.ump.as_ref() != Some(ump)
            || self.key.id.is_empty()
        {
            return None;
        }
        let g = UsbGroup {
            instance: instance.clone(),
            parent: parent.clone(),
            container: *container,
            ump: ump.clone(),
            transport: self.usb.transport?,
            group: self.usb.group?,
        };
        g.valid().then_some(g)
    }
    // A singleton keeps its old format. A saved group can still match a singleton.
    pub fn usb_candidate(&self, rows: &[Row]) -> Option<Key> {
        if !matches!(self.key.proof, Proof::Usb { .. } | Proof::Manual) {
            return Some(self.key.clone());
        }
        let mut shared = false;
        for row in rows
            .iter()
            .filter(|r| !std::ptr::eq(*r, self) && self.related(r))
        {
            if self.key.id.eq_ignore_ascii_case(&row.key.id) {
                return None;
            }
            if same(self.usb.ump.as_deref(), row.usb.ump.as_deref()) {
                shared = true;
            } else if (self.usb.ump.is_some() || row.usb.ump.is_some())
                && (self.usb.ump.is_none() || row.usb.ump.is_none())
                && (matches!(self.key.proof, Proof::Usb { .. })
                    || matches!(row.key.proof, Proof::Usb { .. }))
            {
                return None;
            }
        }
        let mut key = self.key.clone();
        if shared {
            let g = self.group_proof()?;
            if g.assess(&key, rows) != Match::Available {
                return None;
            }
            key.proof = Proof::UsbGroup(g);
        }
        Some(key)
    }
}

impl UsbGroup {
    pub fn valid(&self) -> bool {
        [&self.instance, &self.parent, &self.ump]
            .iter()
            .all(|s| !s.trim().is_empty() && !s.contains('\0'))
            && self.parent.to_ascii_uppercase().starts_with("USB\\")
            && self.parent.len() > 4
            && !self.container.is_nil()
            && !self.transport.is_nil()
            && self.transport != LOOP
            && self.group <= 15
    }
    fn physical(&self, b: &Self) -> bool {
        self.parent == b.parent && self.container == b.container && self.transport == b.transport
    }
    pub(super) fn conflicts(&self, other: &Proof) -> bool {
        match other {
            Proof::UsbGroup(b) => {
                self.ump.eq_ignore_ascii_case(&b.ump)
                    && (self.ump != b.ump || !self.physical(b) || self.group == b.group)
            }
            Proof::Usb { ump: Some(u), .. } => self.ump.eq_ignore_ascii_case(u),
            Proof::Usb {
                ump: None,
                parent,
                container,
                ..
            } => self.parent.eq_ignore_ascii_case(parent) || self.container == *container,
            _ => false,
        }
    }
    pub(super) fn assess(&self, key: &Key, rows: &[Row]) -> Match {
        let mut seen = 0u16;
        let mut matched = false;
        for r in rows.iter().filter(|r| r.key.direction == key.direction) {
            let endpoint = r.key.id.eq_ignore_ascii_case(&key.id);
            let linked = same(r.usb.ump.as_deref(), Some(&self.ump));
            let related = same(r.usb.parent.as_deref(), Some(&self.parent))
                || r.container == Some(self.container);
            if !linked && !endpoint && !related {
                continue;
            }
            let Some(b) = r.group_proof() else {
                return Match::Review;
            };
            if !linked {
                if endpoint || b.parent != self.parent || b.container != self.container {
                    return Match::Review;
                }
                continue;
            }
            if b.ump != self.ump || !self.physical(&b) {
                return Match::Review;
            }
            let bit = 1u16 << b.group;
            if seen & bit != 0
                || rows.iter().any(|p| {
                    !std::ptr::eq(p, r)
                        && p.key.direction == key.direction
                        && p.key.id.eq_ignore_ascii_case(&r.key.id)
                })
            {
                return Match::Ambiguous;
            }
            seen |= bit;
            if endpoint || b.group == self.group {
                if key.id != r.key.id || self != &b {
                    return Match::Review;
                }
                matched = true;
            }
        }
        if matched {
            Match::Available
        } else {
            Match::Missing
        }
    }
}
