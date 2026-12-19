#![windows_subsystem = "windows"]
mod antigravity;
mod core;
mod limits;
mod media;
mod muelle;
mod pixels;
mod render;
mod runtime;
mod settings;
mod startup;
mod view;
mod win;
mod worker;

use std::{env, fs, path::PathBuf, process};
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

fn start() -> Result<(), String> {
    let dir = PathBuf::from(env::var_os("APPDATA").ok_or("APPDATA is missing")?).join("CrabDock");
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--settings") => {
            unsafe {
                let h = FindWindowW(w!("CrabDock.Surface"), w!("CrabDock"));
                if !h.is_null() {
                    PostMessageW(h, WM_COMMAND, 1, 0);
                    return Ok(());
                }
            }
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join("config.json");
            if !path.exists() {
                core::Config::default()
                    .save(&path)
                    .map_err(|e| e.to_string())?;
            }
            settings::open(path);
        }
        Some("--quit") => {
            unsafe {
                let h = FindWindowW(w!("CrabDock.Surface"), w!("CrabDock"));
                if !h.is_null() {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
            return Ok(());
        }
        Some("--claude-status") => {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            if let Some(line) = limits::status_line(&dir) {
                println!("{line}")
            }
            return Ok(());
        }
        _ => {}
    }
    let Some(_instance) = win::single() else {
        if core::Config::load(&dir.join("config.json")).is_ok_and(|c| c.hide_tray) {
            unsafe {
                let h = FindWindowW(w!("CrabDock.Surface"), w!("CrabDock"));
                if !h.is_null() {
                    PostMessageW(h, WM_COMMAND, 1, 0);
                }
            }
        }
        return Ok(());
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = std::panic::catch_unwind(|| runtime::run(&dir))
        .unwrap_or_else(|_| Err("CrabDock stopped after a panic.".into()));
    win::finished();
    result
}
fn main() {
    if let Err(e) = start() {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                pixels::wide(&e).as_ptr(),
                w!("CrabDock"),
                MB_ICONERROR,
            );
        }
        process::exit(1)
    }
}
