//! A separate UI thread keeps native file and colour pickers off the island loop.
use crate::{
    core::{Config, Monitors, Theme},
    pixels::{Dib, wide},
    render::{
        Crab,
        glass::{self, Action, Regions},
    },
};
use std::{
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::Dialogs::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::w,
};
const CLASS: *const u16 = w!("CrabDock.Glass");
fn choose_sprite(h: HWND, c: &mut Config) -> Result<(), String> {
    let mut buf = [0u16; 32768];
    let mut picker = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: w!("PNG\0*.png\0"),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as _,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut picker) } != 0 {
        let end = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
        if Crab::load(&path).is_none() {
            return Err("Этот PNG не подходит для спрайта краба.".into());
        }
        c.sprite_path = Some(path)
    }
    Ok(())
}
fn choose_accent(h: HWND, c: &mut Config) {
    let mut colors = [0u32; 16];
    let [r, g, b] = c.rgb();
    let mut picker = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as _,
        hwndOwner: h,
        lpCustColors: colors.as_mut_ptr(),
        rgbResult: u32::from_le_bytes([r, g, b, 0]),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    if unsafe { ChooseColorW(&mut picker) } != 0 {
        let [r, g, b, _] = picker.rgbResult.to_le_bytes();
        c.accent = format!("#{r:02X}{g:02X}{b:02X}");
    }
}
fn change(h: HWND, id: Action, c: &mut Config) -> Result<(), String> {
    use Action::*;
    match id {
        Normal => c.compact = false,
        Compact => c.compact = true,
        Limits => c.limits ^= true,
        Claude => c.claude ^= true,
        Codex => c.codex ^= true,
        Ag => c.antigravity ^= true,
        Remaining => c.show_remaining ^= true,
        Island => c.island ^= true,
        Crab => c.crab ^= true,
        BrowserShow => c.browser_hide = false,
        BrowserHide => c.browser_hide = true,
        HideTray => c.hide_tray ^= true,
        Notify => c.notifications ^= true,
        Light => {
            c.theme = if c.theme == Theme::Light {
                Theme::Dark
            } else {
                Theme::Light
            }
        }
        All => {
            c.monitors = if c.monitors == Monitors::All {
                Monitors::Primary
            } else {
                Monitors::All
            }
        }
        Minus | Plus => {
            c.animation_speed =
                (c.animation_speed + if id == Plus { 0.25 } else { -0.25 }).clamp(0.25, 3.)
        }
        Color(i) => c.accent = glass::PALETTE[i].into(),
        Custom => choose_accent(h, c),
        Sprite => choose_sprite(h, c)?,
        Clear => c.sprite_path = None,
        Startup | Close | Cancel | Save => {}
    }
    Ok(())
}
fn commit(path: &Path, original: &Config, draft: &Config) -> Result<(), String> {
    if Config::load(path)? != *original {
        return Err("Настройки изменились. Откройте окно заново.".into());
    }
    if draft == original {
        return Ok(());
    }
    draft.save(path).map_err(|e| e.to_string())
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                PostQuitMessage(0);
                0
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    0,
                    0,
                    SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                PostMessageW(h, WM_APP, 0, 0);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
fn warn(h: HWND, msg: &str) {
    unsafe {
        MessageBoxW(h, wide(msg).as_ptr(), w!("CrabDock"), MB_ICONWARNING);
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
fn start(path: &Path) -> Result<(), String> {
    let mut original = Config::load(path)?;
    let mut applied = false;
    let mut saved_startup = crate::startup::enabled().unwrap_or(false);
    let mut startup = saved_startup;
    let mut c = original.clone();
    unsafe {
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            CLASS,
            w!("CrabDock · Настройки"),
            WS_POPUP | WS_SYSMENU,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let _window = Window(h);
        let mut work = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) == 0 {
            return Err("Не удалось определить размер рабочего стола".into());
        }
        let max_scale = ((work.bottom - work.top - 16) as f32 / glass::H)
            .min((work.right - work.left - 16) as f32 / glass::W)
            .max(0.5);
        let scale = || (GetDpiForWindow(h) as f32 / 96.).clamp(0.5, max_scale);
        let mut s = scale();
        let mut hover = None;
        let mut pressed = None;
        let mut regions = Regions::new();
        let mut dirty = true;
        let mut first = true;
        let mut msg = MSG::default();
        loop {
            if dirty {
                let (p, targets) = glass::render(&c, s, hover, applied, startup);
                regions = targets;
                let (width, height) = (p.width() as i32, p.height() as i32);
                let mut dib = Dib::new(width, height).ok_or("Не удалось создать окно настроек")?;
                dib.write(&p);
                let mut r = RECT::default();
                GetWindowRect(h, &mut r);
                if first {
                    r.left = work.left + (work.right - work.left - width) / 2;
                    r.top = work.top + (work.bottom - work.top - height) / 2;
                }
                dib.present(h, r.left, r.top);
                if first {
                    ShowWindow(h, SW_SHOW);
                    SetForegroundWindow(h);
                    first = false;
                }
                dirty = false;
            }
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            let mut action = None;
            if msg.hwnd == h {
                match msg.message {
                    WM_APP => {
                        s = scale();
                        dirty = true;
                    }
                    WM_KEYDOWN if msg.wParam == 27 => break,
                    WM_KEYDOWN if msg.wParam == 13 => action = Some(Action::Save),
                    WM_KEYDOWN if msg.wParam == 9 => {
                        let index = regions
                            .iter()
                            .position(|(id, _)| Some(*id) == hover)
                            .map_or(0, |i| (i + 1) % regions.len());
                        hover = Some(regions[index].0);
                        dirty = true;
                    }
                    WM_KEYDOWN if msg.wParam == 32 => action = hover,
                    WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                        let x = msg.lParam as i16 as f32 / s;
                        let y = (msg.lParam >> 16) as i16 as f32 / s;
                        let over = regions.iter().find(|(_, b)| b.contains(x, y)).map(|v| v.0);
                        if hover != over {
                            hover = over;
                            dirty = true
                        }
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if over.is_some() { IDC_HAND } else { IDC_ARROW },
                        ));
                        if msg.message == WM_LBUTTONDOWN {
                            pressed = over;
                            if over.is_none() && y < 90. {
                                SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                            }
                        } else if msg.message == WM_LBUTTONUP && pressed.take() == over {
                            action = over
                        }

                        if action.is_none() {
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            match action {
                Some(Action::Cancel | Action::Close) => break,
                Some(Action::Startup) => {
                    startup = !startup;
                    applied = false;
                    dirty = true;
                }
                Some(Action::Save) => match commit(path, &original, &c) {
                    Ok(()) => {
                        original = c.clone();
                        if startup != saved_startup {
                            if let Err(e) = crate::startup::set(startup) {
                                warn(h, &e);
                                continue;
                            }
                            saved_startup = startup;
                        }
                        applied = true;
                        dirty = true;
                    }
                    Err(e) => warn(h, &e),
                },
                Some(id) => {
                    applied = false;
                    if let Err(e) = change(h, id, &mut c) {
                        warn(h, &e)
                    }
                    dirty = true;
                }
                None => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}
pub fn open(path: PathBuf) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::AcqRel) {
        unsafe {
            SetForegroundWindow(FindWindowW(CLASS, w!("CrabDock · Настройки")));
        }
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = start(&path) {
            warn(null_mut(), &e)
        }
        OPEN.store(false, Ordering::Release);
    });
}
#[test]
fn modes_and_switches() {
    let orig = Config::parse("{}").unwrap();
    let mut c = orig.clone();
    for id in [Action::Compact, Action::Claude, Action::Ag] {
        change(null_mut(), id, &mut c).unwrap()
    }
    assert!(c.compact && !c.claude && c.codex && !c.antigravity);
    assert!(!orig.compact && orig.claude && orig.antigravity);
    change(null_mut(), Action::Normal, &mut c).unwrap();
    assert!(!c.compact && !c.hide_tray);
    change(null_mut(), Action::HideTray, &mut c).unwrap();
    assert!(
        Config::parse(&serde_json::to_string(&c).unwrap())
            .unwrap()
            .hide_tray
    );
    change(null_mut(), Action::HideTray, &mut c).unwrap();
    assert_eq!(c.hide_tray, orig.hide_tray)
}

#[test]
fn browser_choice_is_idempotent() {
    let mut c = Config::default();
    for (action, hidden) in [(Action::BrowserShow, false), (Action::BrowserHide, true)] {
        for _ in 0..2 {
            change(null_mut(), action, &mut c).unwrap();
            assert_eq!(c.browser_hide, hidden);
        }
    }
}
