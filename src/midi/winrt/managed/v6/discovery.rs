//! Request-scoped demand, serviced by E's single supervisor. Only the caller
//! waits; the management clock and notification callbacks remain independent.
use super::super::watch::{Recovery, SOURCES, Source::*};
use super::*;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Issue {
    Failed,
    Timeout,
    Bluetooth,
    Identity,
    Unconfirmed,
}
impl Issue {
    pub(super) fn description(self) -> (u16, &'static str, &'static str) {
        match self {
            Self::Failed => (503, "enumeration", "MIDIポートの列挙に失敗しました。"),
            Self::Timeout => (504, "timeout", "ポート検索が時間切れになりました。"),
            Self::Bluetooth => (503, "bluetooth", "Bluetoothを利用できません。"),
            Self::Identity => (503, "identity", "BLEの識別情報が不足しています。"),
            Self::Unconfirmed => (503, "unconfirmed", "列挙担当の解放を確認できません。"),
        }
    }
}
pub(super) struct Scope {
    shared: Arc<Shared>,
    pub deadline: Instant,
    closed: bool,
}
impl Scope {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            deadline: Instant::now() + Duration::from_secs(3),
            closed: false,
        }
    }
    fn release(&mut self) -> [bool; 3] {
        self.closed = true;
        let mut s = self.shared.state.lock().unwrap();
        let retiring = SOURCES.map(|src| {
            let registered = src.registered(&s);
            let lane = &mut s.inventory.lanes[src.index()];
            if !std::mem::take(&mut lane.requested) || registered && lane.suspended.is_none() {
                return false;
            }
            if !lane.running {
                if let Some(f) = lane.suspended.take() {
                    lane.recovery = Recovery::Retryable;
                    lane.fault = Some(f);
                }
                return false;
            }
            lane.draining = true;
            // Fence even a native scan already in flight.
            lane.request();
            true
        });
        if retiring.contains(&true) {
            self.shared.wake.notify_all();
        }
        retiring
    }
    pub fn finish(&mut self) -> [bool; 3] {
        let retiring = self.release();
        let mut failed = [false; 3];
        let end = self.deadline - Duration::from_millis(30);
        let mut s = self.shared.state.lock().unwrap();
        for src in SOURCES {
            if !retiring[src.index()] {
                continue;
            }
            while s.inventory.get(src).running && Instant::now() < end {
                s = self
                    .shared
                    .wake
                    .wait_timeout(s, end.saturating_duration_since(Instant::now()))
                    .unwrap()
                    .0;
            }
            let l = s.inventory.get(src);
            failed[src.index()] = l.running || l.recovery == Recovery::Unconfirmed;
        }
        failed
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        if !self.closed {
            self.release();
        }
    }
}

impl Editor {
    // A plain search restores a failed monitor. Only a successful explicit
    // selection transfers its temporary probe to continuous use.
    pub(super) fn transfer(s: &mut State, picks: &Selections) {
        for p in picks.values() {
            s.inventory.lanes[Midi(p.key.direction).index()].suspended = None;
            if p.key.ble() {
                s.inventory.lanes[Bluetooth.index()].suspended = None;
            }
        }
    }
    pub(super) fn acquire(&self, wanted: [bool; 3], end: Instant) -> [Option<Issue>; 3] {
        let h = &self.manager;
        let mut s = h.state.lock().unwrap();
        // An apply can release temporary lanes asynchronously. Wait only on
        // this request's budget, before deciding whether a new supervisor is
        // needed. Never repurpose a lane while the prior owner is retiring.
        while s.exit.is_none()
            && Instant::now() < end
            && SOURCES.iter().any(|src| {
                let lane = s.inventory.get(*src);
                wanted[src.index()] && lane.running && (lane.draining || lane.stopped)
            })
        {
            s = h
                .wake
                .wait_timeout(s, end.saturating_duration_since(Instant::now()))
                .unwrap()
                .0;
        }
        let mut issues = [None; 3];
        if !h.ensure(&mut s) {
            return [Some(Issue::Failed); 3];
        }
        for src in SOURCES {
            let i = src.index();
            if !wanted[i] {
                continue;
            }
            let registered = src.registered(&s);
            let l = &mut s.inventory.lanes[i];
            if l.draining || l.recovery == Recovery::Unconfirmed || l.running && l.stopped {
                issues[i] = Some(Issue::Unconfirmed);
                continue;
            }
            if l.recovery == Recovery::Retryable {
                // Searching is not permission to restart a failed connection.
                if registered {
                    l.suspended = l.fault;
                }
                l.recovery = Recovery::Available;
                l.request();
            }
            l.requested = true;
            if l.running {
                l.request();
            }
        }
        h.wake.notify_all();
        loop {
            let mut waiting = false;
            for src in SOURCES {
                let i = src.index();
                if !wanted[i] || issues[i].is_some() {
                    continue;
                }
                let l = s.inventory.get(src);
                if l.usable() {
                    continue;
                }
                if l.recovery == Recovery::Unconfirmed {
                    issues[i] = Some(Issue::Unconfirmed)
                } else if s.exit.is_some()
                    || l.recovery == Recovery::Retryable
                    || !l.dirty && l.fault.is_some()
                {
                    issues[i] = Some(if src != Bluetooth {
                        Issue::Failed
                    } else if l
                        .fault
                        .is_some_and(|f| f.reason == super::super::Reason::Data)
                    {
                        Issue::Identity
                    } else {
                        Issue::Bluetooth
                    });
                } else if Instant::now() >= end {
                    issues[i] = Some(Issue::Timeout)
                } else {
                    waiting = true
                }
            }
            if !waiting {
                return issues;
            }
            s = h
                .wake
                .wait_timeout(s, end.saturating_duration_since(Instant::now()))
                .unwrap()
                .0;
        }
    }
    pub(super) fn recheck(&self, picks: &Selections) -> Check<()> {
        if picks.is_empty() {
            return Ok(());
        }
        let wanted = SOURCES.map(|src| {
            picks.values().any(|p| match src {
                Midi(d) => p.key.direction == d,
                Bluetooth => p.key.ble() || p.key.proof == Proof::Manual,
            })
        });
        if self
            .acquire(wanted, Instant::now() + Duration::from_secs(3))
            .iter()
            .any(Option::is_some)
        {
            return Err(Error::Selection);
        }
        Ok(())
    }
}
