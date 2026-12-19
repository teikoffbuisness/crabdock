//! Resolve installed application icons without bundling any vendor artwork.
use super::*;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows_sys::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};

fn load(family: &str, light: bool) -> Option<Pixmap> {
    let mut count = 128;
    let mut chars = 32768;
    let mut buf = vec![0u16; chars as usize];
    let mut packages = vec![std::ptr::null_mut(); count as usize];
    // Output strings point into buf, which stays alive throughout this loop.
    unsafe {
        if GetPackagesByPackageFamily(
            pixels::wide(family).as_ptr(),
            &mut count,
            packages.as_mut_ptr(),
            &mut chars,
            buf.as_mut_ptr(),
        ) != 0
        {
            return None;
        }
        for package in packages.into_iter().take(count as usize) {
            let mut path = [0u16; 1024];
            let mut n = path.len() as u32;
            if GetPackagePathByFullName(package, &mut n, path.as_mut_ptr()) != 0 || n == 0 {
                continue;
            }
            let root =
                PathBuf::from(String::from_utf16_lossy(&path[..n as usize - 1])).join("assets");
            for name in [
                if light {
                    "Square44x44Logo.targetsize-48_altform-lightunplated.png"
                } else {
                    "Square44x44Logo.targetsize-48_altform-unplated.png"
                },
                "Square44x44Logo.png",
            ] {
                if let Ok(p) = Pixmap::load_png(root.join(name)) {
                    return Some(p);
                }
            }
        }
    }
    None
}
pub fn icon(i: usize, light: bool) -> Option<&'static Pixmap> {
    if i >= 2 {
        return None;
    }
    static ICONS: [OnceLock<Option<Pixmap>>; 4] = [const { OnceLock::new() }; 4];
    ICONS[2 * usize::from(light) + i]
        .get_or_init(|| {
            load(
                ["Claude_pzs8sxrjxfjjc", "OpenAI.Codex_2p2nqsd0c76g0"][i],
                light,
            )
        })
        .as_ref()
}
