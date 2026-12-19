//! Per-user login setting. Keep machine-specific paths out of portable config.
use crate::pixels::wide;
use std::{env, io, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
    core::w,
};
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("CrabDock");
fn checked(code: u32) -> Result<(), String> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Автозапуск: {}",
            io::Error::from_raw_os_error(code as i32)
        ))
    }
}
fn command(path: &str) -> Result<Vec<u16>, String> {
    let value = wide(&format!("\"{path}\""));
    if value.len() > 260 {
        return Err("Слишком длинный путь для автозапуска Windows.".into());
    }
    Ok(value)
}
fn read() -> Result<Option<Vec<u16>>, String> {
    let mut data = vec![0u16; 32768];
    let mut bytes = (data.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    checked(err)?;
    data.truncate(bytes as usize / 2);
    Ok(Some(data))
}
pub fn enabled() -> Result<bool, String> {
    read().map(|v| v.is_some())
}
pub fn set(on: bool) -> Result<(), String> {
    let path = env::current_exe().map_err(|e| e.to_string())?;
    let value = command(path.to_str().ok_or("Недопустимый путь CrabDock")?)?;
    if on {
        if enabled()? {
            return Err("Запись автозапуска уже существует. Откройте настройки заново.".into());
        }
        checked(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        })
    } else {
        let Some(old) = read()? else { return Ok(()) };
        let old = String::from_utf16_lossy(&old);
        let file = std::path::Path::new(old.trim_end_matches('\0').trim_matches('"'));
        if !file
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("CrabDock.exe"))
        {
            return Err("Запись автозапуска принадлежит другой программе.".into());
        }
        checked(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) })
    }
}
#[test]
fn quotes_entire_path() {
    assert_eq!(
        command(r"C:\Мои программы\CrabDock.exe").unwrap(),
        wide(r#""C:\Мои программы\CrabDock.exe""#)
    );
    assert!(command(&"x".repeat(260)).is_err())
}
