use super::*;
use crate::midi::winrt::{Reason, Stage};
use chainhub::config::midi::Device;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

pub(crate) struct Gates {
    h: std::sync::Weak<Shared>,
    pub sent: Mutex<Vec<(u32, u32)>>,
    pub holding: AtomicBool,
    pub code: AtomicU32,
}
pub(crate) fn simulated_io() -> (Arc<Midi>, Device, Device, Arc<Gates>) {
    let m = Midi::new();
    let g = Arc::new(Gates {
        h: Arc::downgrade(&m.h),
        sent: Mutex::default(),
        holding: false.into(),
        code: 0.into(),
    });
    m.h.edit(|s, _| s.fake = Some(g.clone()));
    let device = |input: bool| Device {
        id: Uuid::new_v4(),
        name: format!("test {input}"),
        binding: chainhub::config::midi::Binding::Manual {},
        route: input.then_some(Route::Off {}),
    };
    (m, device(true), device(false), g)
}
pub(super) fn project(h: &Shared, mut model: Model) -> Model {
    if h.state.lock().unwrap().fake.is_some() {
        for (input, d) in model.raw.midi.devices() {
            model.bindings.insert(
                d.id,
                Binding::Auto(Key {
                    direction: direction(input),
                    id: d.id.to_string(),
                    proof: Proof::Other {
                        instance: "PCI\\test".into(),
                        function: d.name.clone(),
                    },
                }),
            );
        }
    }
    model
}
impl Gates {
    pub(crate) fn completed_words(&self) -> usize {
        let h = self.h.upgrade().unwrap();
        let s = h.state.lock().unwrap();
        if s.leases.values().any(|l| l.running.is_some()) {
            return 0;
        }
        self.sent.lock().unwrap().len()
    }
    pub fn input(&self, word: u32) {
        self.h.upgrade().unwrap().edit(|s, _| {
            let l = s
                .leases
                .values()
                .find(|l| l.reg.key.direction == Input)
                .unwrap();
            let b = word.to_le_bytes();
            s.receive(
                l.stamp,
                l.reg.id,
                Short::from_bytes(&b[..short_len(b[0]).unwrap() as usize]).unwrap(),
            )
        })
    }
    pub(super) fn run(&self, h: Arc<Shared>) {
        loop {
            let mut s = h.state.lock().unwrap();
            if s.exit.is_some() {
                s.leases.clear();
                s.supervised = false;
                h.wake.notify_all();
                return;
            }
            let now = h.start.elapsed();
            for r in s.regs.clone() {
                let lane = &mut s.inventory.lanes[usize::from(r.key.direction == Output)];
                lane.rows = vec![Row {
                    usb: Default::default(),
                    key: r.key.clone(),
                    container: None,
                }];
                lane.dirty = false;
                lane.complete = true;
                if let Some(n) = s.reserve(r.id, now) {
                    assert!(s.ready(n, now))
                }
            }
            let out = s
                .leases
                .values()
                .find(|l| l.reg.key.direction == Output && !l.invalid)
                .map(|l| l.stamp);
            let Some(req) = out.and_then(|o| s.prepare_head(o.serial, now)) else {
                drop(h.wake.wait(s).unwrap());
                continue;
            };
            drop(s);
            let _ = super::super::super::owner::send_one(&h, req, Ok, |msg| {
                self.sent.lock().unwrap().push((0, msg.packed()));
                while self.holding.load(SeqCst) {
                    std::thread::yield_now()
                }
                if self.code.load(SeqCst) == 0 {
                    Ok(())
                } else {
                    Err(Stage::Send.fault(Reason::Other))
                }
            });
        }
    }
}
