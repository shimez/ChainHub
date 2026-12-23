use super::{CONFIG_FOLDER, EXIT, LOG_FOLDER, OPEN_WEB, RELOAD, STOP, core::MenuStatus};
use std::ptr;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

struct Popup(HMENU, Vec<HBITMAP>);

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let destroyed = DestroyMenu(self.0);
            debug_assert_ne!(destroyed, 0);
            for bitmap in self.1.drain(..) {
                let deleted = DeleteObject(bitmap);
                debug_assert_ne!(deleted, 0);
            }
        }
    }
}

impl Popup {
    fn new() -> Option<Self> {
        #[cfg(test)]
        tests::step()?;
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            return None;
        }
        #[cfg(test)]
        tests::record(handle);
        Some(Self(handle, Vec::new()))
    }

    fn append(&self, flags: u32, id: usize, label: &str) -> Option<()> {
        #[cfg(test)]
        tests::step()?;
        let wide: Vec<_> = label.encode_utf16().chain([0]).collect();
        let ok = unsafe { AppendMenuW(self.0, flags, id, wide.as_ptr()) };
        (ok != 0).then_some(())
    }

    fn attach(&mut self, mut child: Popup) -> Option<()> {
        self.append(MF_POPUP, child.0 as usize, "Status Details")?;
        // Only a successful append transfers recursive destruction to the parent.
        self.1.append(&mut child.1);
        std::mem::forget(child);
        Some(())
    }

    fn diagnostic(&self, text: &str) -> Option<()> {
        // Keep long OS errors readable; escape Win32 mnemonic and layout characters.
        let mut chars = text.chars().peekable();
        let mut prefix = "";
        loop {
            let part: String = chars.by_ref().take(52).collect();
            let label = part
                .replace('&', "&&")
                .replace(['\t', '\r', '\n', '\0'], " ");
            self.append(MF_GRAYED, 0, &format!("{prefix}{label}"))?;
            if chars.peek().is_none() {
                return Some(());
            }
            prefix = "    ";
        }
    }
}

// The native menu uses the system menu palette, not the WebUI or app theme.
#[repr(C)]
#[derive(Default)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

fn appearance(point: POINT) -> Option<(bool, u32)> {
    let mut hc = HighContrast {
        size: size_of::<HighContrast>() as u32,
        ..Default::default()
    };
    unsafe {
        if SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.size, (&raw mut hc).cast(), 0) == 0
            || hc.flags & 1 != 0
        {
            return None;
        }
        let dpi = super::GetDpiForWindow(WindowFromPoint(point));
        palette(GetSysColor(COLOR_MENU), GetSysColor(COLOR_MENUTEXT), dpi)
    }
}

fn palette(bg: u32, fg: u32, dpi: u32) -> Option<(bool, u32)> {
    let brightness = |c: u32| (c & 255) * 299 + ((c >> 8) & 255) * 587 + ((c >> 16) & 255) * 114;
    let (bg, fg) = (brightness(bg), brightness(fg));
    if dpi == 0 || bg.abs_diff(fg) < 90_000 {
        return None;
    }
    match bg {
        0..=90_000 if fg > bg => Some((true, dpi)),
        165_000.. if fg < bg => Some((false, dpi)),
        _ => None,
    }
}

// Order matches native-map.json and scripts/prepare-icons.ps1.
const POSITIONS: [u32; 7] = [3, 5, 6, 7, 8, 11, 12];
const SIZES: [usize; 4] = [16, 20, 24, 32];
const PIXELS: &[u8; 126336] = include_bytes!("../assets/icons/tray/menu.bgra");

impl Popup {
    fn decorate(&mut self, dark: bool, dpi: u32) -> Option<()> {
        let size = *SIZES
            .iter()
            .min_by_key(|&&n| (n * 6).abs_diff(dpi as usize))?;
        let mut offset = if dark { PIXELS.len() / 2 } else { 0 };
        offset += SIZES
            .iter()
            .take_while(|&&n| n < size)
            .map(|n| n * n * 4 * POSITIONS.len())
            .sum::<usize>();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        for pos in POSITIONS {
            let mut bits = ptr::null_mut();
            let bitmap = unsafe {
                CreateDIBSection(
                    ptr::null_mut(),
                    &info,
                    DIB_RGB_COLORS,
                    &mut bits,
                    ptr::null_mut(),
                    0,
                )
            };
            if bitmap.is_null() {
                return None;
            }
            self.1.push(bitmap);
            #[cfg(test)]
            tests::step()?;
            if bits.is_null() {
                return None;
            }
            let len = size * size * 4;
            let image = &PIXELS[offset..offset + len];
            unsafe { ptr::copy_nonoverlapping(image.as_ptr(), bits.cast(), len) };
            offset += len;
            let item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_BITMAP,
                hbmpItem: bitmap,
                ..Default::default()
            };
            if unsafe { SetMenuItemInfoW(self.0, pos, 1, &item) } == 0 {
                return None;
            }
        }
        Some(())
    }
}

fn build(status: &MenuStatus) -> Option<Popup> {
    let mut menu = Popup::new()?;
    menu.append(MF_GRAYED, 0, "ChainHub")?;
    menu.append(
        MF_GRAYED,
        0,
        &format!(
            "Version {} · {} · {}",
            env!("CARGO_PKG_VERSION"),
            crate::EDITION,
            crate::REVISION
        ),
    )?;
    menu.append(MF_GRAYED, 0, &format!("Status: {}", status.summary))?;
    let details = Popup::new()?;
    for line in &status.details {
        details.diagnostic(line)?;
    }
    menu.attach(details)?;
    menu.append(MF_SEPARATOR, 0, "")?;
    menu.append(MF_STRING, OPEN_WEB, "Open WebUI")?;
    if status.busy {
        menu.append(MF_GRAYED, RELOAD, "Reload Configuration (busy)")?;
    } else {
        menu.append(MF_STRING, RELOAD, "Reload Configuration")?;
    }
    menu.append(MF_STRING, CONFIG_FOLDER, "Open Configuration Folder")?;
    menu.append(MF_STRING, LOG_FOLDER, "Open Log Folder")?;
    menu.append(MF_SEPARATOR, 0, "")?;
    menu.append(MF_STRING, super::RELEASE_KEYS, "Release All Keys")?;
    menu.append(MF_STRING, STOP, "Stop All Chains")?;
    menu.append(MF_STRING, EXIT, "Exit")?;
    Some(menu)
}

pub(super) unsafe fn track(hwnd: HWND, status: &MenuStatus) -> i32 {
    let Some(mut menu) = build(status) else {
        return 0;
    };
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return 0;
        }
        if let Some((dark, dpi)) = appearance(point)
            && menu.decorate(dark, dpi).is_none()
        {
            // Never show a partially decorated popup.
            drop(menu);
            let Some(plain) = build(status) else { return 0 };
            menu = plain;
        }
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu.0,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static FAIL_AT: Cell<Option<usize>> = const { Cell::new(None) };
        static HANDLES: RefCell<Vec<HMENU>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn step() -> Option<()> {
        if let Some(left) = FAIL_AT.get() {
            FAIL_AT.set(Some(left.checked_sub(1)?));
        }
        Some(())
    }

    pub(super) fn record(handle: HMENU) {
        HANDLES.with_borrow_mut(|handles| handles.push(handle));
    }

    #[test]
    fn releases_popups_at_every_construction_failure_and_on_success() {
        let status = MenuStatus {
            summary: "Error".into(),
            details: vec!["Error: invalid".into()],
            busy: false,
        };
        // Two creates, three headings, one detail, attachment, separators and seven commands.
        for step in 0..=16 {
            FAIL_AT.set(Some(step));
            let result = build(&status);
            assert_eq!(result.is_some(), step == 16);
            drop(result);
            for handle in HANDLES.take() {
                assert_eq!(unsafe { IsMenu(handle) }, 0, "step {step}");
            }
        }
        FAIL_AT.set(None);
    }

    #[test]
    fn busy_popup_keeps_commands_and_wraps_unicode_errors() {
        let status = MenuStatus {
            summary: "Error".into(),
            details: vec![format!("{}&診断", "🔎".repeat(52))],
            busy: true,
        };
        let menu = build(&status).unwrap();
        unsafe {
            assert_eq!(GetMenuItemCount(menu.0), 13);
            assert_eq!(GetMenuItemID(menu.0, 10), super::super::RELEASE_KEYS as u32);
            let sub = GetSubMenu(menu.0, 3);
            assert_eq!(GetMenuItemCount(sub), 2);
            let mut label = [0; 128];
            let len = GetMenuStringW(sub, 1, label.as_mut_ptr(), 128, MF_BYPOSITION);
            assert_eq!(
                String::from_utf16_lossy(&label[..len as usize]),
                "    &&診断"
            );
            for (i, id) in [OPEN_WEB, RELOAD, CONFIG_FOLDER, LOG_FOLDER, STOP, EXIT]
                .iter()
                .enumerate()
            {
                let pos = POSITIONS[i + 1];
                assert_eq!(GetMenuItemID(menu.0, pos as i32), *id as u32);
                assert_eq!(
                    GetMenuState(menu.0, pos, MF_BYPOSITION) & MF_GRAYED != 0,
                    *id == RELOAD
                );
            }
        }
    }

    #[test]
    fn releases_partially_attached_images() {
        let status = MenuStatus {
            summary: "Running".into(),
            details: vec![],
            busy: false,
        };
        for n in 0..POSITIONS.len() {
            let mut popup = build(&status).unwrap();
            FAIL_AT.set(Some(n));
            assert!(popup.decorate(false, 96).is_none());
            FAIL_AT.set(None);
            let handles = popup.1.clone();
            assert_eq!(handles.len(), n + 1);
            drop(popup);
            for h in handles {
                let mut bmp = BITMAP::default();
                assert_eq!(
                    unsafe { GetObjectW(h, size_of::<BITMAP>() as i32, (&raw mut bmp).cast()) },
                    0
                );
            }
        }
    }

    #[test]
    fn native_menu_images_and_lifetime() {
        assert_eq!(palette(0x202020, 0xffffff, 144), Some((true, 144)));
        assert_eq!(palette(0xffffff, 0, 96), Some((false, 96)));
        assert_eq!(palette(0x808080, 0xffffff, 96), None);
        assert_eq!(palette(0xffffff, 0, 0), None);
        let status = MenuStatus {
            summary: "Running".into(),
            details: vec!["Test".into()],
            busy: false,
        };
        for dark in [false, true] {
            for (dpi, size) in [(96, 16), (120, 20), (144, 24), (192, 32)] {
                let mut popup = build(&status).unwrap();
                popup.decorate(dark, dpi).unwrap();
                let handles = popup.1.clone();
                for (&pos, &handle) in POSITIONS.iter().zip(&handles) {
                    let mut item = MENUITEMINFOW {
                        cbSize: size_of::<MENUITEMINFOW>() as u32,
                        fMask: MIIM_BITMAP,
                        ..Default::default()
                    };
                    let mut bmp = BITMAP::default();
                    unsafe {
                        assert_ne!(GetMenuItemInfoW(popup.0, pos, 1, &mut item), 0);
                        assert_eq!(item.hbmpItem, handle);
                        assert_ne!(
                            GetObjectW(handle, size_of::<BITMAP>() as i32, (&raw mut bmp).cast()),
                            0
                        );
                    }
                    assert_eq!((bmp.bmWidth, bmp.bmHeight), (size, size));
                }
                drop(popup);
                // Drain this thread's GDI batch before observing handle invalidation.
                assert_ne!(unsafe { GdiFlush() }, 0);
                for handle in handles {
                    // Type and size queries alone can succeed for a stale handle.
                    let mut bmp = BITMAP::default();
                    let len = unsafe {
                        GetObjectW(handle, size_of::<BITMAP>() as i32, (&raw mut bmp).cast())
                    };
                    assert_eq!(len, 0);
                }
                eprintln!("dpi={dpi} dark={dark} size={size} attached=7 released=7");
            }
        }
    }
}
