#![windows_subsystem = "windows"]

mod core;
mod engine;
mod keyboard;
mod logging;
mod menu;
mod midi;
#[cfg(feature = "trial")]
mod trial;
mod webui;
use std::{
    cell::RefCell,
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
    sync::{Arc, Mutex},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, CreateMutexW, SetEvent},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const TRAY_EVENT: u32 = WM_APP + 1;
const STATUS_EVENT: u32 = WM_APP + 2;
const WEB_ERROR: u32 = WM_APP + 3;
const EDITION: &str = env!("CHAINHUB_EDITION");
const REVISION: &str = env!("CHAINHUB_REVISION");
struct Notifications {
    window: Mutex<Option<usize>>,
    fallback: OwnedHandle,
}
impl Notifications {
    fn new(hwnd: HWND) -> io::Result<Arc<Self>> {
        let event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Arc::new(Self {
            window: Mutex::new(Some(hwnd as usize)),
            fallback: unsafe { OwnedHandle::from_raw_handle(event) },
        }))
    }
    fn post(&self, send: impl FnOnce(HWND) -> bool) {
        let window = self.window.lock().unwrap();
        if let Some(handle) = *window
            && !send(handle as HWND)
        {
            // Auto-reset event owned until the last producer and waiter are gone.
            unsafe {
                SetEvent(self.fallback.as_raw_handle());
            }
        }
    }
    fn detach(&self) {
        *self.window.lock().unwrap() = None;
    }
}
struct App {
    halt: tokio::sync::mpsc::Sender<()>,
    reload: tokio::sync::mpsc::Sender<chainhub::startup::Request>,
    status: Arc<core::Status>,
    exit: tokio::sync::watch::Sender<bool>,
    notifications: Arc<Notifications>,
    web: Option<webui::Server>,
    web_error: Option<&'static str>,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn tooltip(data: &mut NOTIFYICONDATAW) {
    let status = APP.with_borrow(|a| {
        a.as_ref()
            .map(|a| a.status.tooltip())
            .unwrap_or_else(|| "Starting".into())
    });
    let text = format!("ChainHub - {status}");
    for (dst, src) in data.szTip[..127].iter_mut().zip(text.encode_utf16()) {
        *dst = src;
    }
}
const EXIT: usize = 1;
const CONFIG_FOLDER: usize = 2;
const LOG_FOLDER: usize = 3;
const STOP: usize = 4;
const RELOAD: usize = 5;
const OPEN_WEB: usize = 6;

fn open_folder(logs: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = std::thread::Builder::new()
        .name("ChainHub Shell".into())
        .spawn(move || {
            if let Some(root) = std::env::var_os("LOCALAPPDATA") {
                let mut path = std::path::PathBuf::from(root).join("ChainHub");
                if logs {
                    path.push("logs");
                }
                use std::os::windows::ffi::OsStrExt;
                let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
                unsafe {
                    ShellExecuteW(
                        ptr::null_mut(),
                        w!("open"),
                        wide.as_ptr(),
                        ptr::null(),
                        ptr::null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
            BUSY.store(false, Ordering::Release);
        });
    if started.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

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
        tooltip(&mut data);
        !data.hIcon.is_null() && Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Some(status) = APP.with_borrow(|a| {
            let app = a.as_ref()?;
            let mut status = app.status.menu();
            if let Some(error) = app.web_error {
                status.summary.push_str(" | WebUI error");
                status.details.push(error.into());
            }
            Some(status)
        }) else {
            return;
        };
        let command = menu::track(hwnd, &status);
        if command == EXIT as i32 {
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        } else if command == OPEN_WEB as i32 {
            APP.with_borrow_mut(|app| {
                if let Some(app) = app
                    && !*app.exit.borrow()
                {
                    app.web_error = None;
                    if webui::Server::open(
                        &mut app.web,
                        app.notifications.clone(),
                        app.status.clone(),
                        app.reload.clone(),
                    )
                    .is_err()
                    {
                        PostMessageW(hwnd, WEB_ERROR, 0, 0);
                    }
                }
            });
        } else if command == STOP as i32 {
            APP.with_borrow(|app| {
                if let Some(a) = app {
                    let _ = a.halt.try_send(());
                }
            });
        } else if command == RELOAD as i32 {
            APP.with_borrow(|app| {
                if let Some(a) = app
                    && !a.status.config_busy()
                {
                    let _ = a.reload.try_send(chainhub::startup::Request::Reload);
                }
            });
        } else if command == CONFIG_FOLDER as i32 || command == LOG_FOLDER as i32 {
            open_folder(command == LOG_FOLDER as i32);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            #[cfg(feature = "trial")]
            WM_POWERBROADCAST => {
                // A sent broadcast can be dispatched inside the wait. Queue a
                // wake so the loop resamples interrupt time even without input.
                PostMessageW(hwnd, WM_NULL, 0, 0);
                1
            }
            WEB_ERROR => {
                let error = if wp == 0 {
                    "WebUI server failed. Retry Open WebUI."
                } else {
                    "Could not open the default browser. Retry Open WebUI."
                };
                APP.with_borrow_mut(|app| {
                    if let Some(app) = app {
                        app.web_error = Some(error);
                    }
                });
                let mut data = icon_data(hwnd);
                data.uFlags = NIF_INFO;
                data.dwInfoFlags = NIIF_ERROR;
                for (dst, src) in data.szInfoTitle.iter_mut().zip("ChainHub".encode_utf16()) {
                    *dst = src;
                }
                for (dst, src) in data.szInfo.iter_mut().zip(error.encode_utf16()) {
                    *dst = src;
                }
                Shell_NotifyIconW(NIM_MODIFY, &data);
                0
            }
            WM_CLOSE => {
                EndMenu();
                APP.with_borrow_mut(|app| {
                    if let Some(app) = app {
                        app.exit.send_replace(true);
                        if let Some(server) = app.web.take() {
                            server.shutdown();
                        }
                    }
                });
                0
            }
            STATUS_EVENT => {
                APP.with_borrow(|a| {
                    if let Some(app) = a {
                        app.status.acknowledge()
                    }
                });
                let mut data = icon_data(hwnd);
                data.uFlags = NIF_TIP;
                tooltip(&mut data);
                Shell_NotifyIconW(NIM_MODIFY, &data);
                0
            }
            TRAY_EVENT if lp as u32 == WM_RBUTTONUP => {
                let closing = APP.with_borrow(|app| app.as_ref().is_none_or(|a| *a.exit.borrow()));
                if !closing {
                    show_menu(hwnd);
                }
                0
            }
            WM_DESTROY => {
                APP.with_borrow(|a| {
                    if let Some(a) = a {
                        a.notifications.detach()
                    }
                });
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
        let target = match Notifications::new(hwnd) {
            Ok(target) => target,
            Err(e) => {
                DestroyWindow(hwnd);
                return Err(e);
            }
        };
        let producer = target.clone();
        let status =
            core::Status::new(move || producer.post(|h| PostMessageW(h, STATUS_EVENT, 0, 0) != 0));
        let (halt, halt_rx) = tokio::sync::mpsc::channel(1);
        let (reload, reload_rx) = tokio::sync::mpsc::channel(1);
        status.midi.loopback_channel(reload.downgrade());
        let (exit, worker) = match core::start(status.clone(), halt_rx, reload_rx) {
            Ok(pair) => pair,
            Err(err) => {
                DestroyWindow(hwnd);
                return Err(err);
            }
        };
        APP.set(Some(App {
            reload,
            halt,
            status,
            exit,
            notifications: target.clone(),
            web: None,
            web_error: None,
        }));
        let handles = [worker.as_raw_handle(), target.fallback.as_raw_handle()];
        let mut msg = MSG::default();
        #[cfg(feature = "trial")]
        let mut notified = false;
        let result = loop {
            #[cfg(feature = "trial")]
            let timeout = trial::wait(&mut notified, || trial::notify(hwnd));
            #[cfg(not(feature = "trial"))]
            let timeout = u32::MAX;
            match MsgWaitForMultipleObjectsEx(
                2,
                handles.as_ptr(),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            ) {
                0 => break Ok(()), // A terminated OS thread is signalled even on unwind.
                #[cfg(feature = "trial")]
                WAIT_TIMEOUT => continue,
                1 => {
                    SendMessageW(hwnd, STATUS_EVENT, 0, 0);
                }
                2 => {
                    if PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_QUIT {
                            break Ok(());
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                _ => break Err(io::Error::last_os_error()),
            }
        };
        target.detach();
        if let Some(server) = APP.take().and_then(|app| app.web) {
            server.shutdown();
        }
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        result
    }
}

fn lock_folder(dir: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::create_dir_all(dir)?;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join("instance.lock"))
}

fn main() -> io::Result<()> {
    #[cfg(feature = "trial")]
    trial::start();
    unsafe {
        let mutex = CreateMutexW(ptr::null(), 0, w!("Local\\ChainHub.Instance"));
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        // Merely holding the named handle keeps the session-local marker alive.
        let duplicate = GetLastError() == ERROR_ALREADY_EXISTS;
        let _session = OwnedHandle::from_raw_handle(mutex);
        if duplicate {
            return Ok(());
        }
        let _folder = match lock_folder(&chainhub::startup::folder()?) {
            Ok(file) => file,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => return Ok(()),
            Err(e) => return Err(e),
        };
        run()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    #[test]
    fn failed_post_wakes_gui_next_change_and_late_worker() {
        let target = Notifications::new(ptr::null_mut()).unwrap();
        let producer = target.clone();
        let status = core::Status::new(move || producer.post(|_| false));
        for _ in 0..2 {
            status.changed();
            assert_eq!(
                unsafe { WaitForSingleObject(target.fallback.as_raw_handle(), 1000) },
                WAIT_OBJECT_0
            );
            status.acknowledge();
        }
        let late = target.clone();
        target.detach();
        std::thread::spawn(move || late.post(|_| panic!("post after teardown")))
            .join()
            .unwrap();
    }
    #[test]
    fn thread_completion_is_signalled_without_gui_post() {
        let worker = std::thread::spawn(|| {});
        let handle = worker.as_raw_handle();
        assert_eq!(
            unsafe { MsgWaitForMultipleObjectsEx(1, &handle, 1000, 0, 0) },
            WAIT_OBJECT_0
        );
        worker.join().unwrap();
    }
    #[test]
    fn detach_serializes_with_in_flight_post() {
        use std::sync::mpsc;
        let target = Notifications::new(ptr::null_mut()).unwrap();
        let (entered, inside) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                target.post(move |_| {
                    entered.send(()).unwrap();
                    wait.recv().unwrap();
                    true
                })
            });
            inside.recv().unwrap();
            assert!(matches!(
                target.window.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            scope.spawn(|| target.detach());
            release.send(()).unwrap();
        });
        target.post(|_| panic!("post after detach returned"));
    }
}
