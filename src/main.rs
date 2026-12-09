#![windows_subsystem = "windows"]

use std::{io, mem::size_of, ptr};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const TRAY_EVENT: u32 = WM_APP + 1;
const EXIT: usize = 1;

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

unsafe fn add_icon(hwnd: HWND) -> bool {
    unsafe {
        let mut data = icon_data(hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_EVENT;
        data.hIcon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
        for (dest, src) in data.szTip.iter_mut().zip("ChainHub".encode_utf16()) {
            *dest = src;
        }
        !data.hIcon.is_null() && Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let version: Vec<u16> = concat!("Version ", env!("CARGO_PKG_VERSION"), "\0")
            .encode_utf16()
            .collect();
        let mut point = POINT::default();
        let ready = AppendMenuW(menu, MF_GRAYED, 0, w!("ChainHub")) != 0
            && AppendMenuW(menu, MF_GRAYED, 0, version.as_ptr()) != 0
            && AppendMenuW(menu, MF_STRING, EXIT, w!("Exit")) != 0
            && GetCursorPos(&mut point) != 0;
        let mut command = 0;
        if ready {
            SetForegroundWindow(hwnd);
            command = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                hwnd,
                ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
        }
        DestroyMenu(menu);
        if command == EXIT as i32 {
            DestroyWindow(hwnd);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            TRAY_EVENT if lp as u32 == WM_RBUTTONUP => {
                show_menu(hwnd);
                0
            }
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                PostQuitMessage(0);
                0
            }
            // Explorer broadcasts this registered message after rebuilding the tray.
            id if id >= 0xc000 && id as isize == GetWindowLongPtrW(hwnd, GWLP_USERDATA) => {
                add_icon(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe fn run() -> io::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("ChainHub.TrayWindow"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("ChainHub"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, taskbar_created as isize);
        if !add_icon(hwnd) {
            DestroyWindow(hwnd);
            return Err(io::Error::other("ChainHub tray icon registration failed"));
        }
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                -1 => {
                    let error = io::Error::last_os_error();
                    DestroyWindow(hwnd);
                    return Err(error);
                }
                0 => return Ok(()),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

fn main() -> io::Result<()> {
    unsafe {
        let mutex = CreateMutexW(ptr::null(), 0, w!("Local\\ChainHub.Instance"));
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        // Merely holding the named handle keeps the session-local marker alive.
        let result = if GetLastError() == ERROR_ALREADY_EXISTS {
            Ok(())
        } else {
            run()
        };
        CloseHandle(mutex);
        result
    }
}
