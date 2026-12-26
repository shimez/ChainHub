use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub enabled: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Modifier {
    Ctrl,
    Alt,
    Shift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    vk: u8,
    modifiers: u8,
}

const NAMED: &[(u8, &str)] = &[
    (8, "Backspace"),
    (9, "Tab"),
    (13, "Enter"),
    (27, "Escape"),
    (32, "Space"),
    (33, "PageUp"),
    (34, "PageDown"),
    (35, "End"),
    (36, "Home"),
    (37, "Left"),
    (38, "Up"),
    (39, "Right"),
    (40, "Down"),
    (45, "Insert"),
    (46, "Delete"),
    (106, "NumMultiply"),
    (107, "NumAdd"),
    (109, "NumSubtract"),
    (110, "NumDecimal"),
    (111, "NumDivide"),
];

pub fn allowed(vk: u8) -> bool {
    matches!(vk,b'A'..=b'Z'|b'0'..=b'9'|96..=105|112..=122|124..=135)
        || NAMED.iter().any(|(code, _)| *code == vk)
}
pub fn name(vk: u8) -> Option<String> {
    Some(match vk {
        b'A'..=b'Z' => char::from(vk).to_string(),
        b'0'..=b'9' => format!("Digit{}", vk - b'0'),
        96..=105 => format!("Num{}", vk - 96),
        112..=122 | 124..=135 => format!("F{}", vk - 111),
        _ => NAMED.iter().find(|(code, _)| *code == vk)?.1.into(),
    })
}

impl Hotkey {
    pub fn vk(self) -> u8 {
        self.vk
    }
    pub fn modifiers(self) -> u8 {
        self.modifiers
    }
    pub(super) fn parse(key: String, fields: Vec<Modifier>) -> Option<Self> {
        let suffix = |prefix: &str, limit: u8| {
            let digits = key.strip_prefix(prefix)?;
            if digits.starts_with('0') && digits.len() != 1
                || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            digits.parse::<u8>().ok().filter(|&n| n <= limit)
        };
        let vk = match key.as_bytes() {
            [k @ b'A'..=b'Z'] => *k,
            _ if let Some(n) = suffix("Digit", 9) => 48 + n,
            _ if let Some(n) = suffix("Num", 9) => 96 + n,
            _ if let Some(n) = suffix("F", 24)
                && n != 0
                && n != 12 =>
            {
                111 + n
            }
            _ => NAMED.iter().find(|(_, s)| *s == key)?.0,
        };
        let mut modifiers = 0;
        for field in fields {
            let bit = 1 << field as u8;
            if modifiers & bit != 0 {
                return None;
            }
            modifiers |= bit;
        }
        Self::from_allowed(vk, modifiers)
    }
    pub fn from_allowed(vk: u8, modifiers: u8) -> Option<Self> {
        if !allowed(vk) || modifiers > 7 {
            return None;
        }
        let ctrl = modifiers & 1 != 0;
        let alt = modifiers & 2 != 0;
        if (vk == 46 && ctrl && alt) || (vk == 9 && alt) || (vk == 27 && (alt || ctrl)) {
            return None;
        }
        Some(Self { vk, modifiers })
    }
}

impl Serialize for Hotkey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Hotkey", 2)?;
        out.serialize_field("key", &name(self.vk).expect("validated key"))?;
        let fields: Vec<_> = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift]
            .into_iter()
            .filter(|m| self.modifiers & (1 << *m as u8) != 0)
            .collect();
        out.serialize_field("modifiers", &fields)?;
        out.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist_and_reservations() {
        let mut total = 0;
        for vk in 0..=255 {
            let Some(key) = name(vk) else {
                continue;
            };
            total += 1;
            for mask in 0..8 {
                let fields = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift]
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, m)| (mask & (1 << i) != 0).then_some(m))
                    .collect();
                let reserved = matches!((key.as_str(),mask),("Escape",1..=3|5..=7)|("Tab",2|3|6|7)|("Delete",3|7));
                assert_eq!(
                    Hotkey::parse(key.clone(), fields),
                    (!reserved).then_some(Hotkey {
                        vk,
                        modifiers: mask
                    })
                );
            }
        }
        assert_eq!(total, 89);
        for bad in [
            "F0", "F01", "F12", "F25", "Spacebar", "Num10", "Digit01", "a", "Win", "IME", "Ctrl",
            "OEM_1",
        ] {
            assert!(Hotkey::parse(bad.into(), vec![]).is_none());
        }
    }
}
