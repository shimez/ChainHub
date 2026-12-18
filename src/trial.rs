use super::*;
use windows_sys::Win32::System::WindowsProgramming::QueryInterruptTime;

const TICKS_PER_MS: u64 = 10_000;
const LIMIT: u64 = 3_600_000 * TICKS_PER_MS;

struct Clock {
    start: u64,
    last: u64,
    fault: bool,
}
pub struct Sample {
    pub remaining_ms: u32,
    pub clock_fault: bool,
}
impl Clock {
    fn new(now: u64) -> Self {
        Self {
            start: now,
            last: now,
            fault: false,
        }
    }
    fn read(&mut self, now: u64) -> Sample {
        self.fault |= now < self.last;
        self.last = now;
        let left = if self.fault {
            0
        } else {
            LIMIT.saturating_sub(now - self.start)
        };
        Sample {
            remaining_ms: left.div_ceil(TICKS_PER_MS) as u32,
            clock_fault: self.fault,
        }
    }
}

// Serialize the read itself, not just publication: two concurrent readers
// completing in reverse order must not be mistaken for a clock regression.
static CLOCK: std::sync::LazyLock<Mutex<Clock>> =
    std::sync::LazyLock::new(|| Mutex::new(Clock::new(ticks())));

fn ticks() -> u64 {
    let mut value = 0;
    // Biased interrupt time includes sleep and hibernation; no wall clock.
    unsafe { QueryInterruptTime(&mut value) };
    value
}
pub fn start() {
    std::sync::LazyLock::force(&CLOCK);
}
#[cfg(test)]
thread_local! { static CONTROL: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
pub(crate) fn boundary(offset: i64) {
    CONTROL.set(Some(LIMIT.checked_add_signed(offset).unwrap()));
}
pub fn sample() -> Sample {
    #[cfg(test)]
    if let Some(now) = CONTROL.get() {
        return Clock::new(0).read(now);
    }
    CLOCK.lock().unwrap().read(ticks())
}
pub fn wait(notified: &mut bool, send: impl FnOnce()) -> u32 {
    if *notified {
        return u32::MAX;
    }
    let remaining = sample().remaining_ms;
    if remaining != 0 {
        return remaining;
    }
    *notified = true;
    send();
    u32::MAX
}
pub fn notify(hwnd: HWND) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO;
    for (dst, src) in data
        .szInfoTitle
        .iter_mut()
        .zip("ChainHub · Trial Edition".encode_utf16())
    {
        *dst = src;
    }
    for (dst, src) in data.szInfo.iter_mut().zip(
        "体験時間に到達しました。新規Chain起動は停止中です。実行中の処理とMIDI転送は継続します。"
            .encode_utf16(),
    ) {
        *dst = src;
    }
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

#[test]
fn c05_elapsed_resume_and_one_notification() {
    start();
    let mut clock = Clock::new(90);
    assert_eq!(clock.read(90).remaining_ms, 3_600_000);
    assert_eq!(clock.read(90 + LIMIT - 1).remaining_ms, 1);
    assert_eq!(clock.read(90 + LIMIT + 1).remaining_ms, 0);
    assert!(clock.read(89).clock_fault);
    assert_eq!(clock.read(91).remaining_ms, 0);
    let mut notified = false;
    let mut count = 0;
    boundary(-1);
    assert_eq!(wait(&mut notified, || count += 1), 1);
    for delta in [0, 1, 10_000_000, 900_000_000] {
        boundary(delta);
        assert_eq!(wait(&mut notified, || count += 1), u32::MAX);
    }
    assert_eq!(count, 1);
    println!(
        "C05 resume / message / Explorer rebuild / reload: notification requests={count}; rollback latched"
    );
}
