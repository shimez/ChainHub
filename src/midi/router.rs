//! One scratch event, 256 waiting events and one core cursor. Neither side
//! expands a match into a queue of individual requests.
use super::*;
use chainhub::config::{
    ChainId, Match, ValidatedConfig,
    midi::{Filter, Voice},
};
use std::io;

#[derive(Default)]
struct Event {
    observed: Option<crate::inputs::history::Arrival>,
    epoch: u64,
    serial: usize,
    args: [i32; 3],
    len: usize,
    bits: Vec<u64>,
    cursor: usize,
    count: usize,
}
type Key = (Uuid, Voice, u8);
struct Scan {
    original: Short,
    key: Key,
    index: usize,
}
pub struct Router {
    pub(super) admission: crate::inputs::Admission,
    rules: HashMap<Key, Vec<(Filter, usize)>>,
    roots: Vec<ChainId>,
    scan: Option<Scan>,
    scratch: Event,
    slots: Vec<Event>,
    head: usize,
    waiting: usize,
    current: Event,
    pub(super) lost: u64,
    pub(super) roots_lost: u64,
    pub(super) peak: usize,
    report: Option<(Instant, u64)>,
}

pub enum Step {
    Idle,
    Continue,
    Request(ChainId, [i32; 3], usize),
}
impl Router {
    pub fn prepare(config: &ValidatedConfig) -> io::Result<Option<Self>> {
        if !config.config().midi.enabled {
            return Ok(None);
        }
        let mut ids = HashMap::new();
        let mut rules: HashMap<Key, Vec<_>> = HashMap::new();
        let mut roots = Vec::new();
        for t in &config.config().triggers {
            if !t.enabled {
                continue;
            }
            let Match::Midi(filter) = t.condition else {
                continue;
            };
            let idx = if let Some(&idx) = ids.get(&t.chain_id) {
                idx
            } else {
                ids.try_reserve(1)?;
                roots.try_reserve(1)?;
                let idx = roots.len();
                roots.push(t.chain_id);
                ids.insert(t.chain_id, idx);
                idx
            };
            rules.try_reserve(1)?;
            let bucket = rules.entry(filter.key()).or_default();
            bucket.try_reserve(1)?;
            bucket.push((filter, idx));
        }
        if roots.is_empty() {
            return Ok(None);
        }
        let words = roots.len().div_ceil(64);
        words
            .checked_mul(size_of::<u64>())
            .and_then(|n| n.checked_add(size_of::<Event>()))
            .and_then(|n| n.checked_mul(CAP + 2))
            .ok_or_else(|| io::Error::other("MIDI queue size overflow"))?;
        let mut slots = Vec::new();
        slots.try_reserve_exact(CAP)?;
        let event = || -> io::Result<Event> {
            let mut bits = Vec::new();
            bits.try_reserve_exact(words)?;
            bits.resize(words, 0);
            Ok(Event {
                bits,
                ..Default::default()
            })
        };
        for _ in 0..CAP {
            slots.push(event()?)
        }
        Ok(Some(Self {
            admission: Default::default(),
            rules,
            roots,
            scan: None,
            scratch: event()?,
            slots,
            head: 0,
            waiting: 0,
            current: event()?,
            lost: 0,
            roots_lost: 0,
            peak: 0,
            report: None,
        }))
    }
    pub(super) fn busy(&self) -> bool {
        self.scan.is_some()
    }
    #[cfg(test)]
    pub(super) fn begin(&mut self, id: Uuid, serial: usize, msg: Short) {
        self.begin_at(id, serial, msg, 0)
    }
    pub(super) fn begin_at(&mut self, id: Uuid, serial: usize, msg: Short, epoch: u64) {
        self.scratch.observed = None;
        let [a, b] = msg.data.map(i32::from);
        let voice = match msg.status >> 4 {
            8 => Voice::NoteOff,
            9 if b == 0 => Voice::NoteOff,
            9 => Voice::NoteOn,
            10 => Voice::PolyPressure,
            11 => Voice::ControlChange,
            12 => Voice::ProgramChange,
            13 => Voice::ChannelPressure,
            14 => Voice::PitchBend,
            _ => return,
        };
        let channel = (msg.status & 15) + 1;
        let e = &mut self.scratch;
        e.args = [
            channel.into(),
            if voice == Voice::PitchBend {
                a + (b << 7) - 8192
            } else {
                a
            },
            b,
        ];
        e.len = voice.fields().len();
        e.serial = serial;
        e.epoch = epoch;
        e.count = 0;
        e.cursor = 0;
        self.scan = Some(Scan {
            original: msg,
            key: (id, voice, channel),
            index: 0,
        });
    }
    // Bound lock hold time even for an unusually large fan-out.
    pub(super) fn advance(&mut self) -> Option<(Uuid, usize, Short, bool)> {
        let scan = self.scan.as_mut()?;
        let e = &mut self.scratch;
        for _ in 0..64 {
            if let Some(&(filter, idx)) = self.rules.get(&scan.key).and_then(|v| v.get(scan.index))
            {
                scan.index += 1;
                if filter.accepts(e.args) {
                    let mask = 1u64 << (idx % 64);
                    let word = &mut e.bits[idx / 64];
                    if *word & mask == 0 {
                        e.count += 1;
                        *word |= mask;
                    }
                }
            } else if scan.key.2 != 0 {
                scan.key.2 = 0;
                scan.index = 0;
            } else {
                let decision = (scan.key.0, e.serial, scan.original, e.count != 0);
                self.scan = None;
                return Some(decision);
            }
        }
        None
    }
    pub(super) fn dispatch(&mut self, wake: &Notify) {
        let e = &mut self.scratch;
        if e.count == 0 {
            return;
        }
        // Forwarding has already consumed the match decision, including
        // Filtered hits. Only discard the roots, never the raw MIDI word.
        if !self.admission.accepts(e.epoch) {
            e.bits.fill(0);
            e.count = 0;
            return;
        }
        if self.waiting == CAP {
            self.lost += 1;
            self.roots_lost += e.count as u64;
            e.bits.fill(0);
        } else {
            let tail = (self.head + self.waiting) % CAP;
            std::mem::swap(e, &mut self.slots[tail]);
            self.waiting += 1;
            self.peak = self.peak.max(self.waiting);
            wake.notify_one();
        }
    }
    pub(super) fn observe(&mut self, at: Option<crate::inputs::history::Arrival>) {
        self.scratch.observed = at;
    }
    pub(super) fn current_input(&self) -> Option<crate::inputs::history::Arrival> {
        self.current.observed
    }
    pub(super) fn step(&mut self, live: impl FnOnce(usize) -> bool) -> Step {
        let e = &mut self.current;
        if e.count == 0 {
            if self.waiting == 0 {
                return Step::Idle;
            }
            std::mem::swap(e, &mut self.slots[self.head]);
            self.head = (self.head + 1) % CAP;
            self.waiting -= 1;
        }
        if !self.admission.accepts(e.epoch) || !live(e.serial) {
            e.bits.fill(0);
            e.count = 0;
            return Step::Continue;
        }
        let word = &mut e.bits[e.cursor];
        if *word == 0 {
            e.cursor += 1;
            return Step::Continue;
        }
        let idx = e.cursor * 64 + word.trailing_zeros() as usize;
        *word &= *word - 1;
        e.count -= 1;
        Step::Request(self.roots[idx], e.args, e.len)
    }
    pub(super) fn report(&mut self, tx: &tokio::sync::mpsc::Sender<String>, now: Instant) {
        if self.lost > 0
            && self
                .report
                .is_none_or(|(t, n)| n != self.lost && now.duration_since(t) >= SECOND * 60)
            && tx
                .try_send(format!(
                    "trigger queue lost events={} roots={}",
                    self.lost, self.roots_lost
                ))
                .is_ok()
        {
            self.report = Some((now, self.lost))
        }
    }
}
