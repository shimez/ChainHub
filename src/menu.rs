use super::{CONFIG_FOLDER, EXIT, LOG_FOLDER, OPEN_WEB, RELOAD, STOP, core::MenuStatus};
use std::ptr;
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

struct Popup(HMENU);

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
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
        Some(Self(handle))
    }

    fn append(&self, flags: u32, id: usize, label: &str) -> Option<()> {
        #[cfg(test)]
        tests::step()?;
        let wide: Vec<_> = label.encode_utf16().chain([0]).collect();
        let ok = unsafe { AppendMenuW(self.0, flags, id, wide.as_ptr()) };
        (ok != 0).then_some(())
    }

    fn attach(&self, child: Popup) -> Option<()> {
        self.append(MF_POPUP, child.0 as usize, "Status Details")?;
        // Only a successful append transfers recursive destruction to the parent.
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

fn build(status: &MenuStatus) -> Option<Popup> {
    let menu = Popup::new()?;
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
    menu.append(MF_STRING, OPEN_WEB, "Open WebUI")?;
    if status.busy {
        menu.append(MF_GRAYED, RELOAD, "Reload Configuration (busy)")?;
    } else {
        menu.append(MF_STRING, RELOAD, "Reload Configuration")?;
    }
    menu.append(MF_STRING, CONFIG_FOLDER, "Open Configuration Folder")?;
    menu.append(MF_STRING, LOG_FOLDER, "Open Log Folder")?;
    menu.append(MF_STRING, STOP, "Stop All Chains")?;
    menu.append(MF_STRING, EXIT, "Exit")?;
    Some(menu)
}

pub(super) unsafe fn track(hwnd: HWND, status: &MenuStatus) -> i32 {
    let Some(menu) = build(status) else { return 0 };
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return 0;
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
        // Two creates, three headings, one detail, attachment and six commands.
        for step in 0..=13 {
            FAIL_AT.set(Some(step));
            let result = build(&status);
            assert_eq!(result.is_some(), step == 13);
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
            assert_eq!(GetMenuItemCount(menu.0), 10);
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
                let pos = i as u32 + 4;
                assert_eq!(GetMenuItemID(menu.0, pos as i32), *id as u32);
                assert_eq!(
                    GetMenuState(menu.0, pos, MF_BYPOSITION) & MF_GRAYED != 0,
                    *id == RELOAD
                );
            }
        }
    }
}
