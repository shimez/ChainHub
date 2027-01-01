//! Keyboard wire fields are operation-specific; decoding uses the shared raw-token parser.
use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Permission {
    pub enabled: bool,
}
impl Permission {
    pub fn off(&self) -> bool {
        !self.enabled
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Legacy,
    Input,
    Output,
    Confirmed,
    Http {
        keyboard_confirmed: bool,
        pair: bool,
        layout: bool,
    },
}
impl Capability {
    pub fn layout(self) -> bool {
        matches!(self, Self::Http { layout: true, .. })
    }
    pub fn pair(self) -> bool {
        matches!(self, Self::Http { pair: true, .. })
    }
    pub fn output(self) -> bool {
        matches!(self, Self::Output | Self::Confirmed | Self::Http { .. })
    }
    pub fn http(self) -> bool {
        matches!(self, Self::Http { .. })
    }
    pub fn format(self) -> &'static str {
        if self.http() { "http_v1" } else { "midi_v6" }
    }
}

impl Serialize for KeyAction {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry(
            "message",
            match self {
                Self::Down(..) => "key_down",
                Self::Up(_) => "key_up",
                Self::Tap(..) => "key_down_up",
                Self::Consumer(_) => "consumer",
                Self::ReleaseAll => "release_all",
            },
        )?;
        match self {
            Self::Down(u, mods) | Self::Tap(u, mods, _) => {
                m.serialize_entry("usage", u)?;
                m.serialize_entry("modifiers", mods)?;
                if let Self::Tap(_, _, ms) = self {
                    m.serialize_entry("hold_ms", ms)?
                }
            }
            Self::Up(u) | Self::Consumer(u) => m.serialize_entry("usage", u)?,
            Self::ReleaseAll => {}
        }
        m.end()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Down(u8, u8),
    Up(u8),
    Tap(u8, u8, u32),
    Consumer(u8),
    ReleaseAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Scan(u8, bool),
    Virtual(u8, bool),
}

pub const MODIFIERS: [Code; 8] = [
    Code::Scan(29, false),
    Code::Scan(42, false),
    Code::Scan(56, false),
    Code::Scan(91, true),
    Code::Scan(29, true),
    Code::Scan(54, false),
    Code::Scan(56, true),
    Code::Scan(92, true),
];

pub fn key(usage: u8) -> Option<Code> {
    // Set 1 positions. Bit 8 denotes E0. Zero entries are deliberately unavailable.
    const SC: [u16; 100] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18,
        0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c, 2, 3, 4, 5, 6, 7, 8, 9,
        10, 11, 28, 1, 14, 15, 57, 12, 13, 26, 27, 43, 43, 39, 40, 0, 51, 52, 53, 0, 59, 60, 61,
        62, 63, 64, 65, 66, 67, 68, 87, 0, 0, 0, 0, 0x152, 0x147, 0x149, 0x153, 0x14f, 0x151,
        0x14d, 0x14b, 0x150, 0x148, 0, 0x135, 55, 74, 78, 0x11c, 79, 80, 81, 75, 76, 77, 71, 72,
        73, 82, 83, 0, 0x15d, 0, 0,
    ];
    if (104..=115).contains(&usage) {
        return Some(Code::Virtual(usage + 20, false));
    }
    let &sc = SC.get(usage.checked_sub(4)? as usize)?;
    (sc != 0).then_some(Code::Scan(sc as u8, sc > 255))
}
pub fn consumer(usage: u8) -> Option<Code> {
    Some(Code::Virtual(
        match usage {
            233 => 175,
            234 => 174,
            226 => 173,
            205 => 179,
            181 => 176,
            182 => 177,
            183 => 178,
            _ => return None,
        },
        true,
    ))
}
pub fn reserved(usage: u8, mods: u8) -> bool {
    (usage == 76 && mods & 0x11 != 0 && mods & 0x44 != 0)
        || (matches!(usage, 15 | 24) && mods & 0x88 != 0)
}
impl KeyAction {
    pub fn valid(self) -> bool {
        match self {
            Self::Tap(_, _, 86_400_001..) => false,
            Self::Down(u, m) | Self::Tap(u, m, _) => key(u).is_some() && !reserved(u, m),
            Self::Up(u) => key(u).is_some(),
            Self::Consumer(u) => consumer(u).is_some(),
            Self::ReleaseAll => true,
        }
    }
}
