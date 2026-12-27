use super::{
    Gate, Table, Ticket,
    state::{Event, State},
};
use std::{
    cell::RefCell,
    io,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
        mpsc,
    },
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW, RemoteDesktop::*, StationsAndDesktops::*,
            Threading::GetCurrentThreadId,
        },
        UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
    },
    core::w,
};
const UPDATE: u32 = WM_APP + 1;
const SUBSCRIBE: u32 = WM_APP + 2;
#[derive(Default)]
struct Demand {
    active: bool,
    pending: Option<(u64, mpsc::Sender<bool>)>,
}

struct Shared {
    demand: Mutex<Demand>,
    gate: Arc<Gate>,
    desired: Mutex<Option<Arc<Table>>>,
    thread: AtomicU32,
    quit: AtomicBool,
}
pub(super) struct Worker {
    shared: Arc<Shared>,
    handle: Option<thread::JoinHandle<bool>>,
    pub stopping: bool,
}
impl Worker {
    pub fn start(gate: Arc<Gate>, hook_needed: bool) -> io::Result<(Self, mpsc::Receiver<bool>)> {
        let shared = Arc::new(Shared {
            demand: Mutex::default(),
            gate,
            desired: Mutex::default(),
            thread: AtomicU32::new(0),
            quit: AtomicBool::new(false),
        });
        let copy = shared.clone();
        let (tx, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("ChainHub Keyboard".into())
            .spawn(move || {
                let released = run(&copy, tx, hook_needed);
                copy.thread.store(0, SeqCst);
                copy.gate.close();
                if !released || !copy.quit.load(SeqCst) {
                    copy.gate.failed.store(true, SeqCst);
                    copy.gate.session(false);
                }
                released
            })?;
        Ok((
            Self {
                shared,
                handle: Some(handle),
                stopping: false,
            },
            rx,
        ))
    }
    pub fn monitoring(&self) -> bool {
        self.shared.demand.lock().unwrap().active
    }
    fn signal(&self) {
        let id = self.shared.thread.load(SeqCst);
        if id == 0 || unsafe { PostThreadMessageW(id, SUBSCRIBE, 0, 0) } == 0 {
            self.shared.gate.failed.store(true, SeqCst);
        }
    }
    pub fn subscribe(&self, boundary: u64) -> mpsc::Receiver<bool> {
        let (tx, rx) = mpsc::channel();
        *self.shared.demand.lock().unwrap() = Demand {
            active: true,
            pending: Some((boundary, tx)),
        };
        self.signal();
        rx
    }
    pub fn unsubscribe(&self) {
        *self.shared.demand.lock().unwrap() = Demand::default();
        self.signal();
    }
    pub fn finished(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| h.is_finished())
    }
    pub fn released(&mut self) -> bool {
        self.stopping = true;
        self.handle
            .take()
            .is_some_and(|h| matches!(h.join(), Ok(true)))
    }
    pub fn update(&self, table: Option<Arc<Table>>) {
        {
            let mut desired = self.shared.desired.lock().unwrap();
            *desired = table;
            self.shared.gate.close();
        }
        let id = self.shared.thread.load(SeqCst);
        if id != 0 && unsafe { PostThreadMessageW(id, UPDATE, 0, 0) } == 0 {
            self.shared.gate.failed.store(true, SeqCst);
        }
    }
    pub fn stop(&mut self) {
        self.stopping = true;
        self.shared.quit.store(true, SeqCst);
        self.update(None);
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if !self.stopping {
            self.stop();
        }
    }
}

#[cfg(test)]
#[test]
fn release_needs_thread_exit_and_success() {
    let keyboard = super::Keyboard::new();
    let mut control = keyboard.control.lock().unwrap();
    let (exit, wait) = mpsc::channel();
    control.worker = Some(Worker {
        shared: Arc::new(Shared {
            demand: Mutex::default(),
            gate: keyboard.gate.clone(),
            desired: Mutex::default(),
            thread: AtomicU32::new(0),
            quit: AtomicBool::new(true),
        }),
        handle: Some(thread::spawn(move || wait.recv().unwrap())),
        stopping: true,
    });
    super::Keyboard::reap(&mut control);
    assert!(control.worker.is_some());
    exit.send(false).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !control.worker.as_ref().unwrap().finished() {
        assert!(std::time::Instant::now() < deadline);
        thread::yield_now();
    }
    super::Keyboard::reap(&mut control);
    assert!(control.worker.as_ref().unwrap().handle.is_none());
    drop(control);
    assert_eq!(keyboard.snapshot()["state"], "release_unconfirmed");
}

struct Local {
    keys: Option<super::monitor::Keys>,
    gate: Arc<Gate>,
    input: Option<(Arc<Table>, State)>,
    own: usize,
    session: Session,
}
#[derive(Default)]
struct Session {
    suspended: bool,
    disconnected: bool,
    locked: bool,
}
impl Session {
    fn ready(&self) -> bool {
        !self.suspended && !self.disconnected && !self.locked
    }
    fn change(&mut self, msg: u32, event: u32) -> bool {
        match (msg, event) {
            (WM_POWERBROADCAST, PBT_APMSUSPEND) => self.suspended = true,
            (
                WM_POWERBROADCAST,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMECRITICAL | PBT_APMRESUMESUSPEND,
            ) => self.suspended = false,
            (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => self.locked = true,
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => self.locked = false,
            (
                WM_WTSSESSION_CHANGE,
                WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT | WTS_SESSION_LOGOFF,
            ) => self.disconnected = true,
            (
                WM_WTSSESSION_CHANGE,
                WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT | WTS_SESSION_LOGON,
            ) => self.disconnected = false,
            _ => return false,
        }
        true
    }
}
#[cfg(test)]
#[test]
fn resume_needs_all_session_barriers() {
    for reverse in [false, true] {
        let mut state = Session::default();
        state.change(WM_POWERBROADCAST, PBT_APMSUSPEND);
        state.change(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
        state.change(WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT);
        let mut recovery = [
            (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC),
            (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK),
            (WM_WTSSESSION_CHANGE, WTS_REMOTE_CONNECT),
        ];
        if reverse {
            recovery.reverse();
        }
        for (msg, event) in recovery {
            assert!(!state.ready());
            assert!(state.change(msg, event));
        }
        assert!(state.ready());
    }
}
thread_local! {static LOCAL:RefCell<Option<Local>>=const{RefCell::new(None)};}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l != 0 {
        // The system delivers WH_KEYBOARD_LL synchronously on the installing
        // message thread. Release TLS before invoking other hooks.
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        LOCAL.with_borrow_mut(|slot| {
            let Some(local) = slot else { return };
            let stamp = local.gate.inputs.admission.stamp();
            if k.flags & LLKHF_INJECTED != 0 && k.dwExtraInfo == local.own {
                if k.flags & LLKHF_UP != 0
                    && k.vkCode <= 255
                    && let Some(keys) = &mut local.keys
                {
                    keys.own_up(k.vkCode as u8)
                }
                return;
            }
            let arrival = local
                .keys
                .as_ref()
                .and_then(|_| local.gate.inputs.admission.history().arrival());
            if k.vkCode <= 255 {
                local
                    .gate
                    .watch
                    .observe(k.vkCode as u8, k.flags & LLKHF_UP == 0)
            }
            let epoch = local.gate.epoch.load(SeqCst);
            if k.vkCode > 255 {
                return;
            }
            let scan = (k.scanCode & 255) as usize;
            let event = Event {
                vk: k.vkCode as u8,
                scan: if scan != 0 && k.flags & LLKHF_EXTENDED != 0 {
                    scan | 256
                } else {
                    scan
                },
                down: k.flags & LLKHF_UP == 0,
                injected: k.flags & LLKHF_INJECTED != 0,
                extra: k.dwExtraInfo,
            };
            if let Some(keys) = &mut local.keys {
                let history = local.gate.inputs.admission.history();
                if let Some(key) = keys.step(event)
                    && let Some(at) = arrival
                {
                    history.key(at, key)
                }
            }
            let Some((table, state)) = &mut local.input else {
                return;
            };
            state.boundary(stamp);
            if let Some((index, id)) = state.step(table, event, local.own)
                && stamp & 1 == 0
                && epoch & 1 != 0
            {
                local.gate.submit(Ticket {
                    observed: arrival,
                    stamp,
                    generation: table.generation,
                    epoch,
                    index,
                    id,
                });
            }
        });
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_WTSSESSION_CHANGE || msg == WM_POWERBROADCAST {
        let event = w as u32;
        let resume = LOCAL.with_borrow_mut(|slot| {
            let Some(local) = slot else { return false };
            if !local.session.change(msg, event) {
                return false;
            }
            local.gate.close();
            local.gate.inputs.invalidate();
            local.input = None;
            let ready = local.session.ready();
            if local.gate.session(ready) {
                return false;
            }
            ready
        });
        if resume {
            unsafe {
                PostThreadMessageW(GetCurrentThreadId(), UPDATE, 0, 0);
            }
        }
        return 1;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

// A zero asynchronous key state alone is not evidence of an unlocked desktop.
pub(super) fn available() -> bool {
    unsafe {
        let mut ptr = null_mut();
        let mut len = 0;
        if WTSQuerySessionInformationW(
            null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut ptr,
            &mut len,
        ) == 0
            || ptr.is_null()
        {
            return false;
        }
        let unlocked = if len as usize >= size_of::<WTSINFOEXW>() {
            let info = &*ptr.cast::<WTSINFOEXW>();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionState == WTSActive
                && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
        } else {
            false
        };
        WTSFreeMemory(ptr.cast());
        if !unlocked {
            return false;
        }
        let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desk.is_null() {
            return false;
        }
        let is_default = |h| {
            let mut name = [0u16; 8];
            GetUserObjectInformationW(h, UOI_NAME, name.as_mut_ptr().cast(), 16, null_mut()) != 0
                && name.iter().copied().eq("Default\0".encode_utf16())
        };
        let active = is_default(desk) && is_default(GetThreadDesktop(GetCurrentThreadId()));
        CloseDesktop(desk) != 0 && active
    }
}

fn synchronize(shared: &Shared) {
    let (table, epoch) = {
        let requested = shared.desired.lock().unwrap();
        // A duplicate UPDATE must never snapshot our own held modifiers.
        if shared
            .gate
            .output
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|o| !o.paused())
        {
            return;
        }
        shared.gate.close();
        (requested.clone(), shared.gate.epoch.load(SeqCst))
    };
    if !shared.gate.ready() {
        return;
    }
    let Some(table) = table else {
        LOCAL.with_borrow_mut(|s| {
            if let Some(l) = s {
                l.input = None;
            }
        });
        if available() {
            shared.gate.resume_output()
        }
        return;
    };
    if !available() {
        shared.gate.failed.store(true, SeqCst);
        return;
    }
    let mut state = State::sync(&table, |vk| unsafe { GetAsyncKeyState(vk as i32) < 0 });
    LOCAL.with_borrow_mut(|slot| {
        if let Some(local) = slot
            && local.session.ready()
            && !shared.quit.load(SeqCst)
        {
            if let Some((previous, old)) = &local.input
                && previous.generation != table.generation
            {
                state.retain_pressed(old, &table);
            }
            local.input = Some((table, state));
            if shared
                .gate
                .epoch
                .compare_exchange(epoch, epoch | 1, SeqCst, SeqCst)
                .is_ok()
            {
                shared.gate.failed.store(false, SeqCst);
                shared.gate.resume_output();
            } else {
                // Stop may advance the epoch during the snapshot.
                unsafe {
                    PostThreadMessageW(GetCurrentThreadId(), UPDATE, 0, 0);
                }
            }
        }
    });
}

fn run(shared: &Shared, ready: mpsc::Sender<bool>, hook_needed: bool) -> bool {
    // The hidden top-level window receives power broadcasts even without WebUI.
    unsafe {
        let module = GetModuleHandleW(null());
        let class = w!("ChainHub.Keyboard");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: module,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return true;
        }
        let hwnd = CreateWindowExW(
            0,
            class,
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            return UnregisterClassW(class, module) != 0;
        }
        LOCAL.set(Some(Local {
            keys: None,
            gate: shared.gate.clone(),
            input: None,
            own: super::output::tag(),
            session: Session::default(),
        }));
        let registered = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
        let mut h = if registered && hook_needed && !shared.quit.load(SeqCst) {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0)
        } else {
            null_mut()
        };
        shared.thread.store(GetCurrentThreadId(), SeqCst);
        let ok = registered && (!hook_needed || !h.is_null());
        if ready.send(ok).is_ok() && ok {
            let mut msg = MSG::default();
            while !shared.quit.load(SeqCst) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.hwnd.is_null() && msg.message == SUBSCRIBE {
                    let (active, pending) = {
                        let mut demand = shared.demand.lock().unwrap();
                        (demand.active, demand.pending.take())
                    };
                    if let Some((boundary, ack)) = pending {
                        let valid = || {
                            shared.gate.inputs.valid(boundary)
                                && shared.gate.ready()
                                && !shared.quit.load(SeqCst)
                                && LOCAL
                                    .with_borrow(|s| s.as_ref().is_some_and(|l| l.session.ready()))
                        };
                        if !valid() || !available() {
                            continue;
                        }
                        if h.is_null() {
                            h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0)
                        }
                        if h.is_null() {
                            continue;
                        }
                        let keys = super::monitor::Keys::new(|vk| GetAsyncKeyState(vk as i32) < 0);
                        if valid() {
                            LOCAL.with_borrow_mut(|s| s.as_mut().unwrap().keys = Some(keys));
                            let _ = ack.send(true);
                        }
                    } else if !active {
                        LOCAL.with_borrow_mut(|s| s.as_mut().unwrap().keys = None);
                        if !h.is_null() && shared.desired.lock().unwrap().is_none() {
                            if UnhookWindowsHookEx(h) != 0 {
                                h = null_mut()
                            } else {
                                shared.gate.failed.store(true, SeqCst)
                            }
                        }
                    }
                } else if msg.hwnd.is_null() && msg.message == UPDATE {
                    if !shared.gate.fenced.load(SeqCst) {
                        let need = shared.desired.lock().unwrap().is_some()
                            || shared.demand.lock().unwrap().active;
                        if need && h.is_null() {
                            h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
                            if h.is_null() {
                                break;
                            }
                        } else if !need && !h.is_null() {
                            if UnhookWindowsHookEx(h) == 0 {
                                break;
                            }
                            h = null_mut();
                        }
                    }
                    synchronize(shared);
                } else {
                    DispatchMessageW(&msg);
                }
            }
        }
        shared.gate.close();
        let mut released = h.is_null() || UnhookWindowsHookEx(h) != 0;
        released &= !registered || WTSUnRegisterSessionNotification(hwnd) != 0;
        LOCAL.set(None);
        released &= DestroyWindow(hwnd) != 0;
        released &= UnregisterClassW(class, module) != 0;
        released
    }
}
