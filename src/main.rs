#![windows_subsystem = "windows"]

mod core;
mod engine;
mod inputs;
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
    rc::Rc,
    sync::{Arc, Mutex},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::*,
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
const RELEASE_KEYS: usize = 7;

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

// The tray exists before APP is installed and outlives APP during shutdown.
thread_local! {static TRAY: RefCell<Option<Rc<TrayIcon>>> = const { RefCell::new(None) };}

struct TrayIcon(HICON);

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0) };
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDpiForWindow(hwnd: HWND) -> u32;
    fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
}

fn tray_icon(dpi: u32) -> Option<Rc<TrayIcon>> {
    unsafe {
        // The hidden message window need not have the taskbar's DPI.
        let dpi = if dpi == 0 {
            GetDpiForWindow(FindWindowW(w!("Shell_TrayWnd"), ptr::null()))
        } else {
            dpi
        };
        let metric = |index| {
            if dpi == 0 {
                GetSystemMetrics(index)
            } else {
                GetSystemMetricsForDpi(index, dpi)
            }
        };
        let (cx, cy) = (metric(SM_CXSMICON), metric(SM_CYSMICON));
        if cx <= 0 || cy <= 0 {
            return None;
        }
        // LR_SHARED caches by resource name, not by requested dimensions.
        let icon = LoadImageW(
            GetModuleHandleW(ptr::null()),
            101 as *const u16,
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        );
        (!icon.is_null()).then(|| Rc::new(TrayIcon(icon)))
    }
}

fn current_icon() -> Option<Rc<TrayIcon>> {
    TRAY.with_borrow(Clone::clone)
}

fn set_icon(
    hwnd: HWND,
    add: bool,
    next: Option<Rc<TrayIcon>>,
    send: impl FnOnce(u32, &NOTIFYICONDATAW) -> bool,
) -> bool {
    // Only re-registration needs a fallback: a failed refresh leaves the tray alone.
    let Some(icon) = next.or_else(|| if add { current_icon() } else { None }) else {
        return false;
    };
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON;
    data.hIcon = icon.0;
    if add {
        data.uFlags |= NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_EVENT;
        tooltip(&mut data);
    }
    if !send(if add { NIM_ADD } else { NIM_MODIFY }, &data) {
        return false;
    }
    TRAY.set(Some(icon));
    true
}

fn update_icon(hwnd: HWND, add: bool, dpi: u32) -> bool {
    set_icon(hwnd, add, tray_icon(dpi), |op, data| unsafe {
        Shell_NotifyIconW(op, data) != 0
    })
}

fn notify_balloon(mut data: NOTIFYICONDATAW, fallback: u32) {
    // Pin the active image across the Shell call, including reentrant refreshes.
    let icon = current_icon();
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = if let Some(icon) = &icon {
        data.hBalloonIcon = icon.0;
        NIIF_USER
    } else {
        fallback
    };
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

unsafe fn open_webui(hwnd: HWND) {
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
                unsafe { PostMessageW(hwnd, WEB_ERROR, 0, 0) };
            }
        }
    });
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Some(status) = APP.with_borrow(|a| {
            let app = a.as_ref()?;
            let mut status = app.status.menu();
            let keys = app.status.keyboard.snapshot();
            status.details.push(format!(
                "Keyboard output: {} held, {}",
                keys["output"]["held"],
                keys["output"]["release"].as_str().unwrap_or("unknown")
            ));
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
            open_webui(hwnd);
        } else if command == RELEASE_KEYS as i32 {
            APP.with_borrow(|app| {
                if let Some(a) = app {
                    a.status.keyboard.release()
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

// The Shell reports the double click separately from both button releases.
fn tray_event(event: u32, open: impl FnOnce(), menu: impl FnOnce()) -> bool {
    match event {
        WM_LBUTTONDBLCLK => open(),
        WM_RBUTTONUP => menu(),
        _ => return false,
    }
    true
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_WTSSESSION_CHANGE => {
                APP.with_borrow(|app| {
                    if let Some(a) = app {
                        let inputs = &a.status.inputs;
                        match wp as u32 {
                            WTS_SESSION_LOCK => inputs.barrier(1, true),
                            WTS_SESSION_UNLOCK => inputs.barrier(1, false),
                            WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT | WTS_SESSION_LOGOFF => {
                                inputs.barrier(2, true)
                            }
                            WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT | WTS_SESSION_LOGON => {
                                inputs.barrier(2, false)
                            }
                            _ => inputs.invalidate(),
                        }
                    }
                });
                0
            }
            WM_POWERBROADCAST => {
                if matches!(
                    wp as u32,
                    PBT_APMSUSPEND
                        | PBT_APMRESUMEAUTOMATIC
                        | PBT_APMRESUMECRITICAL
                        | PBT_APMRESUMESUSPEND
                ) {
                    APP.with_borrow(|app| {
                        if let Some(a) = app {
                            a.status.inputs.barrier(4, wp as u32 == PBT_APMSUSPEND)
                        }
                    });
                }
                // A sent broadcast can be dispatched inside the wait. Queue a
                // wake so the loop resamples interrupt time even without input.
                #[cfg(feature = "trial")]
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
                for (dst, src) in data.szInfoTitle.iter_mut().zip("ChainHub".encode_utf16()) {
                    *dst = src;
                }
                for (dst, src) in data.szInfo.iter_mut().zip(error.encode_utf16()) {
                    *dst = src;
                }
                notify_balloon(data, NIIF_ERROR);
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
            TRAY_EVENT => {
                let menu = || {
                    let closing =
                        APP.with_borrow(|app| app.as_ref().is_none_or(|a| *a.exit.borrow()));
                    if !closing {
                        show_menu(hwnd);
                    }
                };
                if tray_event(lp as u32, || open_webui(hwnd), menu) {
                    0
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                let dpi = if msg == WM_DPICHANGED {
                    (wp & 0xffff) as u32
                } else {
                    0
                };
                update_icon(hwnd, false, dpi);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_DESTROY => {
                APP.with_borrow(|a| {
                    if let Some(a) = a {
                        a.notifications.detach()
                    }
                });
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                TRAY.set(None);
                PostQuitMessage(0);
                0
            }
            // Explorer broadcasts this registered message after rebuilding the tray.
            id if id >= 0xc000 && id as isize == GetWindowLongPtrW(hwnd, GWLP_USERDATA) => {
                update_icon(hwnd, true, 0);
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
        if !update_icon(hwnd, true, 0) {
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
        let registered = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0;
        if !registered {
            APP.with_borrow(|s| s.as_ref().unwrap().status.inputs.barrier(8, true));
        }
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
                // The handle is signalled: collect the result without waiting on
                // outstanding native requests that were isolated at shutdown.
                0 => {
                    break worker
                        .join()
                        .unwrap_or_else(|_| Err(io::Error::other("core worker failed")));
                }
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
        if registered {
            WTSUnRegisterSessionNotification(hwnd);
        }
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

    fn icon_size(icon: HICON) -> Option<(i32, i32)> {
        use windows_sys::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
        unsafe {
            let mut info = ICONINFO::default();
            if GetIconInfo(icon, &mut info) == 0 {
                return None;
            }
            let mut bitmap = BITMAP::default();
            let bytes = size_of::<BITMAP>() as i32;
            let read = GetObjectW(info.hbmColor, bytes, (&raw mut bitmap).cast());
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
            assert_eq!(read, bytes);
            Some((bitmap.bmWidth, bitmap.bmHeight))
        }
    }

    #[test]
    fn tray_clicks_only_open_on_double_click() {
        let (mut opens, mut menus) = (0, 0);
        for event in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
            tray_event(event, || opens += 1, || menus += 1);
        }
        assert_eq!((opens, menus), (1, 0));
        assert!(tray_event(WM_RBUTTONUP, || panic!(), || menus += 1));
        assert_eq!(menus, 1);
        assert!(!tray_event(WM_LBUTTONUP, || panic!(), || panic!()));
    }

    #[test]
    fn tray_icon_sizes_and_lifetime() {
        let hwnd = ptr::null_mut();
        let initial = tray_icon(0).unwrap();
        eprintln!("taskbar metrics: {:?}", icon_size(initial.0).unwrap());
        assert!(set_icon(hwnd, true, Some(initial), |op, data| {
            assert_eq!(op, NIM_ADD);
            assert_eq!(data.uCallbackMessage, TRAY_EVENT);
            true
        }));
        let active = current_icon().unwrap().0;
        assert!(!set_icon(hwnd, false, None, |_, _| panic!("no image")));
        let rejected = tray_icon(144).unwrap();
        let failed = rejected.0;
        assert!(!set_icon(hwnd, false, Some(rejected), |_, _| false));
        assert_eq!(icon_size(failed), None);
        assert_eq!(current_icon().unwrap().0, active);
        assert!(set_icon(hwnd, true, None, |op, data| {
            assert_eq!(op, NIM_ADD);
            assert_eq!(data.hIcon, active);
            icon_size(active).is_some()
        }));

        for i in 0..64 {
            let dpi = [96, 120, 144, 192][i % 4];
            let old = current_icon().unwrap().0;
            let next = tray_icon(dpi).unwrap();
            let size = icon_size(next.0).unwrap();
            if i < 4 {
                eprintln!("dpi={dpi} bitmap={size:?}");
            }
            assert_eq!(size, unsafe {
                (
                    GetSystemMetricsForDpi(SM_CXSMICON, dpi),
                    GetSystemMetricsForDpi(SM_CYSMICON, dpi),
                )
            });
            assert_ne!(next.0, old);
            assert!(set_icon(hwnd, false, Some(next), |op, _| {
                assert_eq!(op, NIM_MODIFY);
                icon_size(old).is_some()
            }));
            assert_eq!(icon_size(old), None);
        }
        // Simulate a notification in progress while the tray is re-registered.
        let pinned = current_icon().unwrap();
        let old = pinned.0;
        assert!(set_icon(hwnd, true, tray_icon(96), |op, _| op == NIM_ADD));
        assert!(icon_size(old).is_some());
        drop(pinned);
        assert_eq!(icon_size(old), None);
        let last = current_icon().unwrap().0;
        TRAY.set(None);
        assert_eq!(icon_size(last), None);
    }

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
