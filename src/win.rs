use crate::{
    core::Monitors,
    pixels::{Dib, wide},
    render::Crab,
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    time::Duration,
};
use tiny_skia::Pixmap;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Console::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const ICON_MSG: u32 = WM_APP + 1;
const HOTKEY_TOGGLE: i32 = 1;
static HOST: AtomicUsize = AtomicUsize::new(0);
static RESTART: AtomicU32 = AtomicU32::new(0);
static CLOSED: AtomicBool = AtomicBool::new(false);
thread_local! {static QUEUE:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};}
pub enum Event {
    Click(HWND, bool, i32, i32),
    Settings,
    Menu,
    Toggle,
    Displays,
    DeviceChange,
    Restart,
    Quit,
}
fn enqueue(e: Event) {
    QUEUE.with(|q| q.borrow_mut().push(e))
}
pub fn events() -> Vec<Event> {
    QUEUE.with(|q| q.take())
}
pub fn poll() -> bool {
    unsafe {
        let mut msg = MSG::default();
        for _ in 0..256 {
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}
pub fn wait(ms: u32) {
    unsafe {
        MsgWaitForMultipleObjectsEx(0, null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}
unsafe extern "system" fn console(code: u32) -> i32 {
    if !matches!(
        code,
        CTRL_C_EVENT
            | CTRL_BREAK_EVENT
            | CTRL_CLOSE_EVENT
            | CTRL_LOGOFF_EVENT
            | CTRL_SHUTDOWN_EVENT
    ) {
        return 0;
    }
    let h = HOST.load(Ordering::Acquire) as HWND;
    if h.is_null() {
        return 0;
    }
    unsafe {
        PostMessageW(h, WM_CLOSE, 0, 0);
    }
    for _ in 0..150 {
        if CLOSED.load(Ordering::Acquire) {
            return 1;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    1
}
pub fn finished() {
    CLOSED.store(true, Ordering::Release);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let host = h as usize == HOST.load(Ordering::Acquire);
    match msg {
        WM_COMMAND if host && wp == 1 => enqueue(Event::Settings),
        WM_CLOSE => enqueue(Event::Quit),
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION if host && wp != 0 => enqueue(Event::Quit),
        WM_DEVICECHANGE if host => enqueue(Event::DeviceChange),
        WM_DISPLAYCHANGE if host => enqueue(Event::Displays),
        WM_DPICHANGED => enqueue(Event::Displays),
        WM_LBUTTONUP | WM_RBUTTONUP => enqueue(Event::Click(
            h,
            msg == WM_RBUTTONUP,
            lp as i16 as i32,
            (lp >> 16) as i16 as i32,
        )),
        ICON_MSG if host => match lp as u32 {
            WM_LBUTTONUP => enqueue(Event::Toggle),
            WM_RBUTTONUP | WM_CONTEXTMENU => enqueue(Event::Menu),
            _ => {}
        },
        WM_HOTKEY if host && wp as i32 == HOTKEY_TOGGLE => enqueue(Event::Toggle),
        m if host && m == RESTART.load(Ordering::Acquire) && m != 0 => enqueue(Event::Restart),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    0
}
pub fn init() -> Result<Window, String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("CrabDock.Surface"),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let host = Window::new("CrabDock", false)?;
        HOST.store(host.h as usize, Ordering::Release);
        RESTART.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Release,
        );
        AttachConsole(ATTACH_PARENT_PROCESS);
        SetConsoleCtrlHandler(Some(console), 1);
        Ok(host)
    }
}

/// Registers the global Ctrl+Alt+H shortcut that hides/shows the island.
/// Returns false when another program already owns the combination.
pub fn hotkey(host: &Window) -> bool {
    unsafe {
        RegisterHotKey(
            host.h,
            HOTKEY_TOGGLE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'H' as u32,
        ) != 0
    }
}

pub struct Window {
    pub h: HWND,
    pub rect: RECT,
    shown: bool,
    dib: Option<Dib>,
}
impl Window {
    pub fn new(title: &str, layered: bool) -> Result<Self, String> {
        let style = WS_EX_TOOLWINDOW
            | if title == "CrabDock" {
                0
            } else {
                WS_EX_NOACTIVATE | WS_EX_TOPMOST
            }
            | if layered { WS_EX_LAYERED } else { 0 };
        let h = unsafe {
            CreateWindowExW(
                style,
                w!("CrabDock.Surface"),
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if h.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Self {
            h,
            rect: RECT::default(),
            shown: false,
            dib: None,
        })
    }
    pub fn hide(&mut self) {
        if self.shown {
            unsafe {
                ShowWindow(self.h, SW_HIDE);
            }
            self.shown = false
        }
    }
    pub fn contains(&self, p: POINT) -> bool {
        let r = self.rect;
        self.shown && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if !self.shown
            || self.rect.left != x
            || self.rect.top != y
            || self.rect.right != x + w
            || self.rect.bottom != y + h
        {
            unsafe {
                SetWindowPos(
                    self.h,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            self.rect = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            self.shown = true
        }
    }
    pub fn draw(&mut self, p: &Pixmap, x: i32, y: i32) {
        let (w, h) = (p.width() as i32, p.height() as i32);
        if self.dib.is_none()
            || self.rect.right - self.rect.left != w
            || self.rect.bottom - self.rect.top != h
        {
            self.dib = Dib::new(w, h);
        }
        if let Some(dib) = &mut self.dib {
            dib.write(p);
            dib.present(self.h, x, y);
            self.place(x, y, w, h);
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

pub struct Tray {
    data: NOTIFYICONDATAW,
}
impl Tray {
    pub fn new(h: HWND) -> Self {
        let icon = Dib::new(44, 32)
            .map(|mut d| {
                d.write(&Crab::builtin().draw(0, 1.));
                d.tray_icon()
            })
            .unwrap_or(null_mut());
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: ICON_MSG,
            hIcon: icon,
            ..Default::default()
        };
        for (d, s) in data.szTip.iter_mut().zip("CrabDock".encode_utf16()) {
            *d = s
        }
        let tray = Self { data };
        tray.add();
        tray
    }
    pub fn add(&self) {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.data);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
            DestroyIcon(self.data.hIcon);
        }
    }
}
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
pub fn menu(items: &[(usize, &str)]) -> i32 {
    unsafe {
        let h = HOST.load(Ordering::Relaxed) as HWND;
        let m = CreatePopupMenu();
        if m.is_null() {
            return 0;
        }
        for &(n, label) in items {
            AppendMenuW(
                m,
                if n == 0 { MF_SEPARATOR } else { MF_STRING },
                n,
                wide(label).as_ptr(),
            );
        }
        let p = cursor();
        SetForegroundWindow(h);
        let selected = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            h,
            null(),
        );
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
        selected
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}
unsafe extern "system" fn mon(m: HMONITOR, _dc: HDC, _r: *mut RECT, ptr: LPARAM) -> i32 {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    let (mut dpi, mut v) = (96, 96);
    unsafe {
        if GetMonitorInfoW(m, &mut info) != 0 {
            GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut v);
            let b = info.rcMonitor;
            (*(ptr as *mut Vec<Screen>)).push(Screen {
                x: b.left,
                y: b.top,
                w: b.right - b.left,
                h: b.bottom - b.top,
                scale: (dpi as f32 / 96.).clamp(0.75, 5.),
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
    }
    1
}
pub fn screens(choice: Monitors) -> Vec<Screen> {
    let mut result: Vec<Screen> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(mon), (&raw mut result) as isize);
    }
    result.retain(|s| s.primary || choice == Monitors::All);
    result
}
impl Screen {
    pub fn center(self) -> i32 {
        self.x + self.w / 2
    }
    pub fn browser_tabs(self) -> bool {
        use windows_sys::Win32::System::Threading::*;
        unsafe {
            let h = GetForegroundWindow();
            let mut r = RECT::default();
            if h.is_null()
                || IsZoomed(h) == 0
                || IsIconic(h) != 0
                || GetWindowRect(h, &mut r) == 0
                || r.top > self.y
                || r.bottom <= self.y
                || r.left > self.center()
                || r.right <= self.center()
            {
                return false;
            }
            match class(h).as_str() {
                "MozillaWindowClass" => return true,
                "Chrome_WidgetWin_1" | "Chrome_WidgetWin_0" => {}
                _ => return false,
            }
            // Electron apps use the same class as Chromium.
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let guard = Handle(process);
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(guard.0, 0, buf.as_mut_ptr(), &mut n) == 0 {
                return false;
            }
            matches!(
                String::from_utf16_lossy(&buf[..n as usize])
                    .to_ascii_lowercase()
                    .rsplit('\\')
                    .next(),
                Some(
                    "chrome.exe"
                        | "msedge.exe"
                        | "brave.exe"
                        | "opera.exe"
                        | "vivaldi.exe"
                        | "browser.exe"
                        | "chromium.exe"
                        | "arc.exe"
                )
            )
        }
    }
    pub fn full(self) -> bool {
        unsafe {
            let h = GetForegroundWindow();
            let mut r = RECT::default();
            if h.is_null() || IsIconic(h) != 0 || GetWindowRect(h, &mut r) == 0 {
                return false;
            }
            if r.left > self.x
                || r.top > self.y
                || r.right < self.x + self.w
                || r.bottom < self.y + self.h
            {
                return false;
            }
            if IsZoomed(h) != 0 && (GetWindowLongPtrW(h, GWL_STYLE) as u32) & WS_CAPTION != 0 {
                return false;
            }
            !matches!(
                class(h).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            )
        }
    }
}

pub fn class(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 128) };
    String::from_utf16_lossy(&buf[..n as usize])
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub struct Instance {
    _mutex: Handle,
}
pub fn single() -> Option<Instance> {
    unsafe {
        let h = CreateMutexW(null(), 0, w!("Local\\CrabDock.UI.v1"));
        if h.is_null() {
            return None;
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let guard = Handle(h);
        (!exists).then_some(Instance { _mutex: guard })
    }
}
