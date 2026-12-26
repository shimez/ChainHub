use super::*;
use chainhub::config::keyboard::{Hotkey, allowed, name};
use state::MODIFIERS;

pub(crate) struct Monitor(Arc<Keyboard>);
#[test]
fn learn_edges_exclude_initial_repeat_reserved_and_split_sides() {
    let mut keys = Keys::new(|v| v == 117);
    let mut edge = |vk, down| {
        keys.step(state::Event {
            vk,
            down,
            scan: vk as usize,
            injected: false,
            extra: 0,
        })
    };
    assert!(edge(117, true).is_none());
    assert!(!edge(117, false).unwrap().eligible);
    assert!(!edge(162, true).unwrap().eligible);
    edge(163, true);
    edge(162, false);
    let k = edge(117, true).unwrap();
    assert!(k.eligible && k.modifiers == 1);
    assert!(edge(117, true).is_none());
    edge(163, false);
    assert!(!edge(117, false).unwrap().eligible);
    edge(164, true);
    assert!(!edge(9, true).unwrap().eligible);
    assert!(edge(123, true).is_none());
    let mut keys = Keys::new(|v| v == 162);
    keys.own_up(162);
    let event = state::Event {
        vk: 117,
        scan: 0,
        down: true,
        injected: false,
        extra: 0,
    };
    assert!(keys.step(event).unwrap().eligible);
}
impl Drop for Monitor {
    fn drop(&mut self) {
        let k = &self.0;
        let mut c = k.control.lock().unwrap();
        let stop = c.active.is_none() && k.gate.output.lock().unwrap().is_none();
        if let Some(w) = &mut c.worker {
            if stop {
                w.stop();
                // No further status fetch is guaranteed after loss of the owner tab.
                if let Some(runtime) = &c.runtime {
                    let weak = Arc::downgrade(k);
                    runtime.spawn(async move {
                        for ms in [10, 50, 250, 500] {
                            tokio::time::sleep(Duration::from_millis(ms)).await;
                            let Some(k) = weak.upgrade() else { return };
                            let mut c = k.control.lock().unwrap();
                            if !c.worker.as_ref().is_some_and(|w| w.stopping) {
                                return;
                            }
                            Keyboard::reap(&mut c);
                            if c.worker.is_none() {
                                return;
                            }
                        }
                    });
                }
            } else {
                w.unsubscribe()
            }
        }
    }
}
impl Keyboard {
    pub fn prepare_monitor(
        self: &Arc<Self>,
        generation: u64,
        keys: bool,
        boundary: u64,
    ) -> Option<Option<Monitor>> {
        if !worker::available() || !self.gate.inputs.valid(boundary) {
            return None;
        }
        if !keys {
            return Some(None);
        }
        let guard;
        let ack = {
            let mut c = self.control.lock().unwrap();
            Self::reap(&mut c);
            if c.exiting
                || c.generation != generation
                || c.lease.is_some()
                || !self.gate.ready()
                || c.worker.as_ref().is_some_and(|w| w.stopping)
            {
                return None;
            }
            if c.worker.is_none() {
                if c.active.is_some() || self.gate.output.lock().unwrap().is_some() {
                    return None;
                }
                let (worker, ready) = worker::Worker::start(self.gate.clone(), false).ok()?;
                c.worker = Some(worker);
                drop(c);
                guard = Monitor(self.clone());
                if ready.recv_timeout(Duration::from_millis(500)) != Ok(true) {
                    return None;
                }
                c = self.control.lock().unwrap();
            } else {
                guard = Monitor(self.clone())
            }
            c.worker.as_ref()?.subscribe(boundary)
        };
        if ack.recv_timeout(Duration::from_millis(400)) != Ok(true)
            || !self.gate.inputs.valid(boundary)
        {
            return None;
        }
        Some(Some(guard))
    }
}
pub(crate) fn observed_name(vk: u8) -> Option<String> {
    name(vk).or_else(|| {
        MODIFIERS
            .iter()
            .position(|&v| v == vk)
            .map(|i| ["Ctrl", "Alt", "Shift", "Win"][i / 2].into())
    })
}
pub(super) struct Keys {
    held: [bool; 256],
    scan: [u8; 512],
    prior: [bool; 256],
}
impl Keys {
    // A snapshot may include output held before hook installation. Forget
    // that initial barrier on our own up, without publishing an input.
    pub fn own_up(&mut self, vk: u8) {
        let i = vk as usize;
        if self.prior[i] {
            self.held[i] = false;
            self.prior[i] = false;
        }
    }
    pub fn new(mut pressed: impl FnMut(u8) -> bool) -> Self {
        let held = std::array::from_fn(|i| {
            let vk = i as u8;
            (allowed(vk) || MODIFIERS.contains(&vk)) && pressed(vk)
        });
        Self {
            held,
            scan: [0; 512],
            prior: held,
        }
    }
    pub fn step(&mut self, e: state::Event) -> Option<crate::inputs::history::Key> {
        let mapped = self.scan[e.scan];
        let vk = if mapped == 0 { e.vk } else { mapped };
        if !allowed(vk) && !MODIFIERS.contains(&vk) {
            return None;
        }
        let i = vk as usize;
        if e.scan != 0 {
            self.scan[e.scan] = if e.down { vk } else { 0 }
        }
        if std::mem::replace(&mut self.held[i], e.down) == e.down {
            return None;
        }
        if !e.down {
            self.prior[i] = false
        }
        let mut modifiers = 0;
        let mut waiting = false;
        for (j, m) in MODIFIERS.iter().enumerate() {
            if self.prior[*m as usize] {
                waiting = true
            } else if self.held[*m as usize] {
                modifiers |= 1 << (j / 2)
            }
        }
        Some(crate::inputs::history::Key {
            vk,
            modifiers,
            down: e.down,
            eligible: e.down && !waiting && Hotkey::from_allowed(vk, modifiers).is_some(),
        })
    }
}
