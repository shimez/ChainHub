use super::*;
use std::{os::windows::io::AsRawHandle, thread::JoinHandle};
use windows_sys::Win32::System::Threading::WaitForSingleObject;

// Returned diagnostics contain only internal serials, stages and lane kinds.
#[derive(Default)]
pub(super) struct Unconfirmed {
    pub ports: Vec<(Serial, Stage)>,
    pub watchers: Vec<Source>,
}
impl State {
    fn deadline(&self) -> Option<Duration> {
        self.leases
            .values()
            .filter(|l| l.quarantine.is_none())
            .filter_map(|l| {
                if l.phase == Phase::Ready {
                    l.deadline()
                } else {
                    Some(l.since + LIMIT)
                }
            })
            .chain(self.retry.values().filter_map(|r| r.until))
            .chain(self.exit)
            .min()
    }
    fn unresolved(&self) -> Vec<(Serial, Stage)> {
        self.leases
            .iter()
            .map(|(&s, l)| {
                (
                    s,
                    l.quarantine.unwrap_or(match l.phase {
                        Phase::Opening => Stage::Open,
                        Phase::Close => Stage::Close,
                        Phase::Ready if l.running.is_some() => Stage::Send,
                        _ => Stage::Revoke,
                    }),
                )
            })
            .collect()
    }
}

// is_finished alone can precede thread-local destructors. Require the native
// thread object to be signalled as well, without waiting under the state lock.
fn reap<K: Copy + Eq + std::hash::Hash, T>(
    threads: &mut HashMap<K, JoinHandle<T>>,
) -> Vec<(K, thread::Result<T>)> {
    let done = threads
        .iter()
        .filter_map(|(&k, t)| {
            // SAFETY: the borrowed JoinHandle owns this live Windows handle.
            (t.is_finished() && unsafe { WaitForSingleObject(t.as_raw_handle(), 0) } == 0)
                .then_some(k)
        })
        .collect::<Vec<_>>();
    done.into_iter()
        .map(|k| (k, threads.remove(&k).unwrap().join()))
        .collect()
}

pub(super) fn supervise(h: Arc<Shared>, route: owner::Route) -> Unconfirmed {
    drive(h, watch::run, move |h, s| owner::run(h, s, route))
}

pub(super) fn drive(
    h: Arc<Shared>,
    watch_fn: impl Fn(Arc<Shared>, Source, u64) -> Result<()> + Send + Clone + 'static,
    port_fn: impl Fn(Arc<Shared>, Serial) -> Exit + Send + Copy + 'static,
) -> Unconfirmed {
    let mut ports = HashMap::new();
    let mut watchers: HashMap<Source, JoinHandle<Result<()>>> = HashMap::new();
    loop {
        let finished = reap(&mut ports);
        let stopped = reap(&mut watchers);
        let mut state = h.state.lock().unwrap();
        let now = h.start.elapsed();
        state.tick(now);
        for (s, outcome) in finished {
            state.retired(s, outcome.unwrap_or(Exit::Unconfirmed(Stage::Close)), now);
        }
        for (src, status) in stopped {
            state.watch_finished(
                src,
                status.unwrap_or(Err(Stage::Enumerate.fault(Reason::Callback))),
            );
        }
        let idle = ports.is_empty() && watchers.is_empty();
        if state.exit.is_some_and(|end| now >= end || idle)
            || state.live
                && !state.switching
                && idle
                && state.regs.is_empty()
                && !SOURCES.iter().any(|src| src.needed(&state))
        {
            state.supervised = false;
            h.wake.notify_all();
            return Unconfirmed {
                ports: state.unresolved(),
                watchers: SOURCES
                    .into_iter()
                    .filter(|src| {
                        watchers.contains_key(src)
                            || state.inventory.get(*src).recovery == Recovery::Unconfirmed
                    })
                    .collect(),
            };
        }
        let mut watch = vec![];
        for src in SOURCES {
            if src.needed(&state)
                && !watchers.contains_key(&src)
                && state.inventory.get(src).recovery == Recovery::Available
            {
                state.inventory.lanes[src.index()].running = true;
                watch.push((src, state.restart(src)));
            }
        }
        for retry in state.retry.values_mut() {
            if retry.until.is_some_and(|t| now >= t) {
                retry.until = None
            }
        }
        // A probe of a safely stopped watcher is not a connection retry.
        let ids = state
            .regs
            .iter()
            .filter(|r| {
                state.inventory.lane(r.key.direction).suspended.is_none()
                    && (!r.key.ble() || state.inventory.get(Source::Bluetooth).suspended.is_none())
            })
            .map(|r| r.id)
            .collect::<Vec<_>>();
        let jobs = ids
            .into_iter()
            .filter_map(|id| state.reserve(id, now))
            .collect::<Vec<_>>();
        h.wake.notify_all();
        if jobs.is_empty() && watch.is_empty() {
            // During teardown observe real thread exit, not just its last event.
            let draining = state.exit.is_some()
                || ports.keys().any(|s| state.leases[s].invalid)
                || watchers
                    .keys()
                    .any(|src| !src.needed(&state) || state.inventory.get(*src).stopped);
            let deadline = state
                .deadline()
                .into_iter()
                .chain(draining.then_some(now + Duration::from_millis(5)))
                .min();
            if let Some(t) = deadline {
                drop(
                    h.wake
                        .wait_timeout(state, t.saturating_sub(h.start.elapsed()))
                        .unwrap(),
                )
            } else {
                drop(h.wake.wait(state).unwrap())
            }
            continue;
        }
        drop(state);
        for (src, epoch) in watch {
            let shared = h.clone();
            let watch_fn = watch_fn.clone();
            match thread::Builder::new().spawn(move || {
                let result =
                    catch_unwind(AssertUnwindSafe(|| watch_fn(shared.clone(), src, epoch)))
                        .unwrap_or_else(|_| Err(Stage::Enumerate.fault(Reason::Callback)));
                shared.edit(|s, _| s.signal(src, epoch, Event::Stopped));
                result
            }) {
                Ok(t) => {
                    watchers.insert(src, t);
                }
                Err(_) => h.edit(|st, _| {
                    st.watch_finished(src, Err(Stage::Initialize.fault(Reason::Other)))
                }),
            }
        }
        for serial in jobs {
            let shared = h.clone();
            match thread::Builder::new().spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| port_fn(shared.clone(), serial)))
                    .unwrap_or(Exit::Unconfirmed(Stage::Close));
                shared.edit(|s, _| s.invalidate(serial));
                result
            }) {
                Ok(t) => {
                    ports.insert(serial, t);
                }
                Err(_) => h.edit(|st, t| {
                    st.retired(
                        serial,
                        Exit::Failed(Stage::Initialize.fault(Reason::Other)),
                        t,
                    )
                }),
            }
        }
    }
}
