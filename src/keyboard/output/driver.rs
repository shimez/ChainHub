use super::*;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Focus(pub usize, pub u32, pub u32, pub usize);
#[derive(Clone, Copy, Debug)]
pub(super) struct Button {
    pub code: Code,
    pub vk: u8,
    pub alternate: u8,
}
pub(super) trait Device: Send + 'static {
    fn available(&self) -> bool;
    fn focus(&self) -> Option<Focus>;
    fn resolve(&self, c: Code, f: Focus) -> Option<Button>;
    fn pressed(&self, v: u8) -> bool;
    fn send(&mut self, c: Code, up: bool) -> bool;
    fn delay(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms))
    }
}
pub(super) struct Windows;
impl Device for Windows {
    fn available(&self) -> bool {
        super::super::worker::available()
    }
    fn focus(&self) -> Option<Focus> {
        unsafe {
            let h = GetForegroundWindow();
            #[cfg(test)]
            if Some(h as usize)
                != std::env::var("CHAINHUB_TEST_RECEIVER")
                    .ok()
                    .and_then(|s| s.parse().ok())
            {
                return None;
            }
            let mut pid = 0;
            let t = GetWindowThreadProcessId(h, &mut pid);
            let layout = GetKeyboardLayout(t);
            (!h.is_null() && t != 0 && !layout.is_null()).then_some(Focus(
                h as usize,
                t,
                pid,
                layout as usize,
            ))
        }
    }
    fn resolve(&self, c: Code, f: Focus) -> Option<Button> {
        let vk = match c {
            Code::Virtual(v, _) => v,
            Code::Scan(s, e) => unsafe {
                MapVirtualKeyExW(
                    u32::from(s) | if e { 0xe000 } else { 0 },
                    MAPVK_VSC_TO_VK_EX,
                    f.3 as _,
                ) as u8
            },
        };
        let alternate = match c {
            Code::Scan(s @ 71..=83, false) => {
                [103, 104, 105, 0, 100, 101, 102, 0, 97, 98, 99, 96, 110][(s - 71) as usize]
            }
            _ => 0,
        };
        (vk != 0).then_some(Button {
            code: c,
            vk,
            alternate,
        })
    }
    fn pressed(&self, v: u8) -> bool {
        unsafe { GetAsyncKeyState(v.into()) < 0 }
    }
    fn send(&mut self, c: Code, up: bool) -> bool {
        let event = input(c, up);
        unsafe { SendInput(1, &event, size_of::<INPUT>() as i32) == 1 }
    }
}
pub(super) fn input(c: Code, up: bool) -> INPUT {
    let (w_vk, w_scan, extended) = match c {
        Code::Virtual(v, e) => (v as u16, 0, e),
        Code::Scan(s, e) => (0, s as u16, e),
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: w_vk,
                wScan: w_scan,
                time: 0,
                dwExtraInfo: tag(),
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }
                    | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 }
                    | if w_scan != 0 { KEYEVENTF_SCANCODE } else { 0 },
            },
        },
    }
}

// Only track external overlap for VKs actually owned. Never block the hook.
pub(crate) struct Watch([AtomicU8; 256]);
impl Default for Watch {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU8::new(0)))
    }
}
impl Watch {
    pub(crate) fn observe(&self, vk: u8, down: bool) {
        let _ = self.0[vk as usize].fetch_update(SeqCst, SeqCst, |v| {
            (v != 0).then_some(if down { 2 } else { 1 })
        });
    }
    fn mark(&self, k: Button, n: u8) {
        self.0[k.vk as usize].store(n, SeqCst);
        if k.alternate != 0 {
            self.0[k.alternate as usize].store(n, SeqCst)
        }
    }
    fn conflict(&self, k: Button) -> bool {
        [k.vk, k.alternate]
            .into_iter()
            .any(|v| self.0[v as usize].load(SeqCst) == 2)
    }
}
struct Sent {
    button: Button,
    accepted_up: bool,
}
pub(super) struct Driver<D> {
    pub up_attempts: u64,
    pub device: D,
    sent: Vec<Sent>,
    focus: Option<Focus>,
    watch: std::sync::Arc<Watch>,
}
impl<D: Device> Driver<D> {
    pub fn remaining(&self) -> usize {
        self.sent.len()
    }
    pub fn focus_changed(&self) -> bool {
        self.focus.is_some() && self.device.focus() != self.focus
    }
    pub fn owns(&self, code: Code) -> bool {
        self.sent.iter().any(|s| s.button.code == code)
    }
    pub fn new(device: D, watch: std::sync::Arc<Watch>) -> Self {
        Self {
            up_attempts: 0,
            device,
            sent: Vec::with_capacity(15),
            focus: None,
            watch,
        }
    }
    fn down(&self, k: Button) -> bool {
        self.device.pressed(k.vk) || (k.alternate != 0 && self.device.pressed(k.alternate))
    }
    fn release(&mut self, i: usize, until: Instant) -> Result<()> {
        let k = self.sent[i].button;
        let mut attempts = 0;
        for delay in [0, 20, 80, 100, 100, 100] {
            if delay != 0 {
                if Instant::now() + Duration::from_millis(delay) > until {
                    return Err(Error::Unconfirmed);
                }
                self.device.delay(delay)
            }
            if !self.device.available() {
                return Err(Error::Unconfirmed);
            }
            if self.watch.conflict(k) {
                continue;
            }
            if !self.down(k) && (self.sent[i].accepted_up || delay != 0) {
                if !self.device.available() || self.watch.conflict(k) {
                    return Err(Error::Unconfirmed);
                }
                self.watch.mark(k, 0);
                self.sent.remove(i);
                if self.sent.is_empty() {
                    self.focus = None
                }
                return Ok(());
            }
            if !self.sent[i].accepted_up && matches!(delay, 0 | 20 | 80) && attempts < 3 {
                if !self.down(k) {
                    continue;
                }
                attempts += 1;
                self.up_attempts = self.up_attempts.saturating_add(1);
                self.sent[i].accepted_up = self.device.send(k.code, true);
                if self.sent[i].accepted_up
                    && !self.down(k)
                    && self.device.available()
                    && !self.watch.conflict(k)
                {
                    self.watch.mark(k, 0);
                    self.sent.remove(i);
                    if self.sent.is_empty() {
                        self.focus = None
                    }
                    return Ok(());
                }
            }
        }
        Err(Error::Unconfirmed)
    }
    pub fn trim(&mut self, want: &[Code]) -> Result<()> {
        let mut result = Ok(());
        let until = Instant::now() + Duration::from_millis(500);
        for modifier in [false, true] {
            for i in (0..self.sent.len()).rev() {
                if MODIFIERS.contains(&self.sent[i].button.code) == modifier
                    && !want.contains(&self.sent[i].button.code)
                    && let Err(e) = self.release(i, until)
                {
                    result = Err(e)
                }
            }
        }
        result
    }
    pub fn apply(&mut self, want: &[Code], valid: impl Fn() -> bool) -> Result<()> {
        self.trim(want)?;
        for &code in want {
            if self.sent.iter().any(|s| s.button.code == code) {
                continue;
            }
            if !valid() {
                return Err(Error::Stale);
            }
            if !self.device.available() {
                return Err(Error::Conflict);
            }
            let f = self.device.focus().ok_or(Error::Conflict)?;
            if self.focus.is_some_and(|old| old != f) {
                return Err(Error::Conflict);
            }
            let k = self.device.resolve(code, f).ok_or(Error::Invalid)?;
            if self
                .sent
                .iter()
                .any(|s| self.watch.conflict(s.button) || !self.down(s.button))
                || super::super::state::MODIFIERS
                    .iter()
                    .any(|&v| self.device.pressed(v) && !self.sent.iter().any(|s| s.button.vk == v))
                || self.sent.iter().any(|s| {
                    s.button.vk == k.vk
                        || (k.alternate != 0 && k.alternate == s.button.vk)
                        || s.button.alternate == k.vk
                })
            {
                return Err(Error::Conflict);
            }
            self.watch.mark(k, 1);
            if self.down(k) || self.device.focus() != Some(f) || self.watch.conflict(k) || !valid()
            {
                self.watch.mark(k, 0);
                return Err(Error::Conflict);
            }
            if !self.device.send(code, false) {
                self.watch.mark(k, 0);
                return Err(Error::Rejected);
            }
            self.sent.push(Sent {
                button: k,
                accepted_up: false,
            });
            self.focus = Some(f);
            if !valid() {
                return Err(Error::Stale);
            }
        }
        Ok(())
    }
}
