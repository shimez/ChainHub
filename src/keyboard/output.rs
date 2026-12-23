//! The worker alone commits a plan, after accounting for every accepted event.
use chainhub::config::key_output::{Code, KeyAction, MODIFIERS, consumer, key, reserved};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
#[cfg(test)]
pub(crate) mod control_tests;
mod driver;
mod queue;
pub(crate) use driver::Watch;
pub(crate) use queue::{Output, Receipt};
pub(crate) fn tag() -> usize {
    static TAG: std::sync::LazyLock<usize> =
        std::sync::LazyLock::new(|| uuid::Uuid::new_v4().as_u128() as usize | 1);
    *TAG
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Invalid,
    Capacity,
    Collision,
    Reserved,
    Conflict,
    Stale,
    QueueFull,
    Closed,
    Rejected,
    Unconfirmed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Done,
    Busy,
    Released,
}
type Result<T> = std::result::Result<T, Error>;

// The Engine assigns a distinct serial to every root, including restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub generation: u64,
    pub serial: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    root: Owner,
    epoch: u64,
    request: u64,
    hold: u64,
}
#[derive(Clone, Copy, Debug)]
struct Hold {
    id: Stamp,
    mods: u8,
    deadline: Option<Instant>,
    completed: bool,
}
#[derive(Default, Clone, Debug)]
struct Ledger(BTreeMap<u8, Hold>);
impl Ledger {
    fn keys(&self) -> Vec<Code> {
        let mask = self.0.values().fold(0, |m, h| m | h.mods);
        MODIFIERS
            .into_iter()
            .enumerate()
            .filter_map(|(i, k)| (mask & (1 << i) != 0).then_some(k))
            .chain(self.0.keys().map(|u| key(*u).unwrap()))
            .collect()
    }
    fn plan(
        &mut self,
        id: Stamp,
        op: KeyAction,
        previous: Option<u64>,
        now: Instant,
    ) -> Result<Outcome> {
        if !op.valid() {
            return Err(Error::Invalid);
        }
        match op {
            KeyAction::Down(u, m) | KeyAction::Tap(u, m, _) => {
                let tap = matches!(op, KeyAction::Tap(..));
                if let Some(h) = self.0.get(&u) {
                    if tap || h.deadline.is_some() {
                        return Ok(Outcome::Busy);
                    }
                } else if self.0.len() == 6 {
                    return Err(Error::Capacity);
                }
                if self.0.keys().any(|&v| v != u && key(u) == key(v)) {
                    return Err(Error::Collision);
                }
                let effective = self
                    .0
                    .iter()
                    .filter(|(v, _)| **v != u)
                    .fold(m, |a, (_, h)| a | h.mods);
                if reserved(u, effective) || self.0.keys().any(|&v| reserved(v, effective)) {
                    return Err(Error::Reserved);
                }
                let deadline = if let KeyAction::Tap(_, _, ms) = op {
                    Some(now + Duration::from_millis(ms.into()))
                } else {
                    None
                };
                self.0.insert(
                    u,
                    Hold {
                        id,
                        mods: m,
                        deadline,
                        completed: false,
                    },
                );
            }
            KeyAction::Up(u) => {
                if let Some(h) = self.0.get(&u) {
                    if h.deadline.is_some() {
                        return Ok(Outcome::Busy);
                    }
                    if previous.is_none_or(|p| p == h.id.hold) {
                        self.0.remove(&u);
                    }
                }
            }
            KeyAction::Consumer(_) => {}
            KeyAction::ReleaseAll => self.0.clear(),
        }
        Ok(Outcome::Done)
    }
    fn expire(&mut self, u: u8, id: Stamp, now: Instant) -> bool {
        if self
            .0
            .get(&u)
            .is_some_and(|h| h.id == id && h.deadline.is_some_and(|d| d <= now))
        {
            self.0.remove(&u);
            true
        } else {
            false
        }
    }
    fn finish(&mut self, root: Owner, success: bool, expired: bool) {
        self.0.retain(|_, h| {
            if h.id.root != root {
                return true;
            }
            h.completed = true;
            success && !expired && h.deadline.is_none()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;
    fn id(serial: u64, request: u64) -> Stamp {
        Stamp {
            root: Owner {
                generation: 3,
                serial,
            },
            epoch: 7,
            request,
            hold: request,
        }
    }
    #[test]
    fn usage_and_time() {
        assert_eq!((0..=255).filter(|&u| key(u).is_some()).count(), 102);
        for u in [53, 57, 69, 70, 71, 72, 83, 100, 102, 103] {
            assert!(!Up(u).valid())
        }
        for (u, v) in [
            (233, 175),
            (234, 174),
            (226, 173),
            (205, 179),
            (181, 176),
            (182, 177),
            (183, 178),
        ] {
            assert_eq!(consumer(u), Some(Code::Virtual(v, true)));
        }
        assert_eq!((0..=255).filter(|&u| consumer(u).is_some()).count(), 7);
        assert!(Tap(104, 0, 0).valid() && Tap(115, 0, 86400000).valid());
        assert!(Tap(4, 0, 60_000).valid());
        assert!(!Tap(4, 0, 86400001).valid() && !Down(76, 0x41).valid() && !Down(15, 128).valid());
        assert!(Consumer(233).valid() && ReleaseAll.valid());
        for (i, &modifier) in MODIFIERS.iter().enumerate() {
            let mut l = Ledger::default();
            l.plan(id(1, 1), Down(4, 1 << i), None, Instant::now())
                .unwrap();
            assert_eq!(l.keys(), [modifier, Code::Scan(30, false)])
        }
    }
    #[test]
    fn transfer_shared_and_stale() {
        let t = Instant::now();
        let mut l = Ledger::default();
        l.plan(id(1, 1), Down(4, 1), None, t).unwrap();
        l.plan(id(2, 2), Down(5, 1), None, t).unwrap();
        assert_eq!(l.keys().len(), 3);
        l.plan(id(2, 3), Down(4, 16), None, t).unwrap();
        l.plan(id(1, 4), Up(4), Some(1), t).unwrap();
        l.finish(id(1, 1).root, false, false);
        assert_eq!(l.keys().len(), 4);
        l.finish(id(2, 2).root, true, false);
        l.plan(id(3, 5), Up(4), None, t).unwrap();
        assert_eq!(l.keys(), [MODIFIERS[0], key(5).unwrap()]);
        l.plan(id(3, 6), Up(5), None, t).unwrap();
        assert!(l.keys().is_empty());
    }
    #[test]
    fn limits_and_timer_identity() {
        let t = Instant::now();
        let mut l = Ledger::default();
        for u in 4..10 {
            l.plan(id(1, u.into()), Down(u, 0), None, t).unwrap();
        }
        assert_eq!(
            l.plan(id(1, 10), Down(10, 0), None, t),
            Err(Error::Capacity)
        );
        assert_eq!(l.plan(id(1, 11), Tap(4, 0, 0), None, t), Ok(Outcome::Busy));
        l.finish(id(1, 1).root, false, false);
        l.plan(id(1, 12), Tap(49, 0, 86400000), None, t).unwrap();
        assert_eq!(
            l.plan(id(1, 13), Down(50, 0), None, t),
            Err(Error::Collision)
        );
        let due = t + Duration::from_secs(86400);
        assert!(!l.expire(49, id(1, 12), due - Duration::from_millis(1)));
        assert!(l.expire(49, id(1, 12), due));
        l.plan(id(2, 14), Tap(49, 0, 0), None, due).unwrap();
        assert!(!l.expire(49, id(1, 12), due));
        assert!(l.expire(49, id(2, 14), due));
    }
}
