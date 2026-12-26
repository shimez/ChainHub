use chainhub::config::{Match, TriggerId, ValidatedConfig};

// Left/right pairs: Ctrl, Alt, Shift, Windows.
pub(super) const MODIFIERS: [u8; 8] = [0xa2, 0xa3, 0xa4, 0xa5, 0xa0, 0xa1, 0x5b, 0x5c];

type Slot = Option<(usize, TriggerId)>;
pub(super) struct Table {
    pub generation: u64,
    pub count: usize,
    keys: [bool; 256],
    slots: Box<[[Slot; 8]]>,
}

impl Table {
    pub fn build(config: &ValidatedConfig, generation: u64) -> Option<Self> {
        let raw = config.config();
        if !raw
            .triggers
            .iter()
            .any(|row| row.enabled && matches!(row.condition, Match::Keyboard(_)))
        {
            return None;
        }
        let mut table = Self {
            generation,
            count: 0,
            keys: [false; 256],
            slots: vec![[None; 8]; 256].into_boxed_slice(),
        };
        for (index, t) in raw.triggers.iter().enumerate() {
            if let Match::Keyboard(key) = t.condition
                && t.enabled
            {
                let vk = key.vk() as usize;
                table.keys[vk] = true;
                table.slots[vk][key.modifiers() as usize] = Some((index, t.id()));
                table.count += 1;
            }
        }
        (table.count != 0).then_some(table)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Event {
    pub vk: u8,
    // Extended bit plus the low scan byte. Zero denotes unavailable.
    pub scan: usize,
    pub down: bool,
    pub injected: bool,
    pub extra: usize,
}

pub(super) struct State {
    stamp: u64,
    held: [bool; 256],
    scan: [u8; 512],
    sides: u8,
    waiting: u8,
}
impl State {
    pub fn boundary(&mut self, stamp: u64) {
        if self.stamp != stamp && stamp & 1 == 0 {
            self.waiting |= self.sides;
            self.sides = 0;
        }
        self.stamp = stamp;
    }
    // During an applied-generation swap, an observed down must not turn into
    // a new edge merely because the asynchronous snapshot has not caught up.
    pub fn retain_pressed(&mut self, old: &Self, table: &Table) {
        for (key, used) in table.keys.iter().enumerate() {
            self.held[key] |= *used && old.held[key];
        }
        for (slot, &vk) in self.scan.iter_mut().zip(&old.scan) {
            if table.keys[vk as usize] {
                *slot = vk;
            }
        }
        self.waiting |= old.waiting | old.sides;
    }
    pub fn sync(table: &Table, mut down: impl FnMut(u8) -> bool) -> Self {
        let mut held = [false; 256];
        for (key, &used) in table.keys.iter().enumerate() {
            if used {
                held[key] = down(key as u8);
            }
        }
        let mut waiting = 0;
        for (i, k) in MODIFIERS.into_iter().enumerate() {
            if down(k) {
                waiting |= 1 << i;
            }
        }
        Self {
            stamp: 0,
            held,
            scan: [0; 512],
            sides: 0,
            waiting,
        }
    }
    pub fn step(&mut self, table: &Table, event: Event, own: usize) -> Option<(usize, TriggerId)> {
        if event.injected && event.extra == own {
            return None;
        }
        let Event { vk, scan, down, .. } = event;
        let mapped = if scan == 0 { 0 } else { self.scan[scan] };
        if mapped != 0 {
            if !down {
                self.held[mapped as usize] = false;
                self.scan[scan] = 0;
            }
            return None;
        }
        if let Some(side) = MODIFIERS.iter().position(|k| *k == vk) {
            let mask = 1 << side;
            if down {
                if self.waiting & mask == 0 {
                    self.sides |= mask;
                }
            } else {
                self.sides &= !mask;
                self.waiting &= !mask;
            }
            return None;
        }
        let key = vk as usize;
        if !table.keys[key] {
            return None;
        }
        let previous = std::mem::replace(&mut self.held[key], down);
        if scan != 0 && down {
            self.scan[scan] = vk;
        }
        if !down || previous || self.waiting != 0 || self.sides & 0xc0 != 0 {
            return None;
        }
        let mask = usize::from(self.sides & 3 != 0)
            | (usize::from(self.sides & 12 != 0) << 1)
            | (usize::from(self.sides & 48 != 0) << 2);
        table.slots[key][mask]
    }
}
