//! Small, top-down, premultiplied BGRA DIBs. All GDI selections are scoped.
use std::{
    ptr::{null, null_mut},
    slice,
};
use tiny_skia::Pixmap;
use windows_sys::{
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    core::w,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub struct Dib {
    pub dc: HDC,
    pub bitmap: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Dib {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 12_000_000 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ptr = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let prev = SelectObject(dc, bitmap);
            let mut out = Self {
                dc,
                bitmap,
                prev,
                bits: ptr.cast(),
                w,
                h,
            };
            out.bytes().fill(0);
            Some(out)
        }
    }
    fn bytes(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }
    pub fn write(&mut self, p: &Pixmap) {
        for (dst, src) in self
            .bytes()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(p.data().as_chunks::<4>().0.iter())
        {
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
        }
    }
    pub fn present(&mut self, hwnd: HWND, x: i32, y: i32) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: self.w,
                    cy: self.h,
                },
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
    pub fn tray_icon(&self) -> HICON {
        unsafe {
            let mask = CreateBitmap(self.w, self.h, 1, 1, null());
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: 1,
                hbmMask: mask,
                hbmColor: self.bitmap,
                ..Default::default()
            });
            DeleteObject(mask);
            icon
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

type TextKey = (String, i32, i32, i32, bool, bool, [u8; 4]);
type TextCache = std::collections::HashMap<TextKey, std::rc::Rc<Pixmap>>;
thread_local! {
    static LABELS:std::cell::RefCell<TextCache>=std::cell::RefCell::new(TextCache::new());
    static WIDTHS:std::cell::RefCell<std::collections::HashMap<(String,u32,bool),f32>>=std::cell::RefCell::new(std::collections::HashMap::new());
}
// Peaks can change every 33 ms. Rasterize each static string just once.
pub fn label(
    s: &str,
    width: i32,
    height: i32,
    font: i32,
    bold: bool,
    center: bool,
    ink: [u8; 4],
) -> Option<std::rc::Rc<Pixmap>> {
    let key = (s.to_owned(), width, height, font, bold, center, ink);
    LABELS.with_borrow_mut(|cache| {
        if let Some(entry) = cache.get(&key) {
            return Some(entry.clone());
        }
        let image = std::rc::Rc::new(rasterize(s, width, height, font, bold, center, ink)?);
        if cache.len() >= 96
            || cache.values().map(|p| p.data().len()).sum::<usize>() > 3 * 1024 * 1024
        {
            cache.clear()
        }
        if s.len() < 2048 && image.data().len() < 512 * 1024 {
            cache.insert(key, image.clone());
        }
        Some(image)
    })
}
fn rasterize(
    s: &str,
    width: i32,
    height: i32,
    font: i32,
    bold: bool,
    center: bool,
    ink: [u8; 4],
) -> Option<Pixmap> {
    let sample = 3;
    let mut dib = Dib::new(width * sample, height * sample)?;
    let mut rect = RECT {
        right: width * sample,
        bottom: height * sample,
        ..Default::default()
    };
    unsafe {
        let font = CreateFontW(
            -font * sample,
            0,
            0,
            0,
            if bold { 600 } else { 450 },
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            ANTIALIASED_QUALITY as _,
            0,
            w!("Segoe UI Variable Text"),
        );
        if font.is_null() {
            return None;
        }
        let prev = SelectObject(dib.dc, font);
        SetBkMode(dib.dc, TRANSPARENT as _);
        SetTextColor(dib.dc, 0xffffff);
        DrawTextW(
            dib.dc,
            wide(s).as_ptr(),
            -1,
            &mut rect,
            DT_END_ELLIPSIS
                | DT_SINGLELINE
                | DT_NOPREFIX
                | DT_VCENTER
                | if center { DT_CENTER } else { DT_LEFT },
        );
        GdiFlush();
        SelectObject(dib.dc, prev);
        DeleteObject(font);
    }
    let mut p = Pixmap::new(width as _, height as _)?;
    let src = dib.bytes();
    let stride = (width * sample * 4) as usize;
    let n = sample as usize;
    for (index, dst) in p.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let start = (index / width as usize) * stride * n + (index % width as usize) * n * 4;
        let mut sum = 0u32;
        for row in 0..n {
            for col in 0..n {
                sum += src[start + row * stride + col * 4 + 1] as u32
            }
        }
        let coverage = sum as f32 / (255 * n * n) as f32;
        let a = (coverage.powf(0.84) * f32::from(ink[3])).round() as u32;
        for c in 0..3 {
            dst[c] = (ink[c] as u32 * a / 255) as u8
        }
        dst[3] = a as u8;
    }
    Some(p)
}
pub fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    if s.len() > 2048 {
        return measure(s, size, bold);
    }
    WIDTHS.with_borrow_mut(|cache| {
        if cache.len() >= 128 {
            cache.clear()
        }
        *cache
            .entry((s.to_owned(), size.to_bits(), bold))
            .or_insert_with(|| measure(s, size, bold))
    })
}
fn measure(s: &str, size: f32, bold: bool) -> f32 {
    let mut bounds = SIZE::default();
    let Some(d) = Dib::new(1, 1) else { return 100. };
    unsafe {
        let font = CreateFontW(
            -(size * 3.).round() as i32,
            0,
            0,
            0,
            if bold { 600 } else { 450 },
            0,
            0,
            0,
            1,
            0,
            0,
            4,
            0,
            w!("Segoe UI Variable Text"),
        );
        let old = SelectObject(d.dc, font);
        let text = wide(s);
        GetTextExtentPoint32W(d.dc, text.as_ptr(), text.len() as i32 - 1, &mut bounds);
        SelectObject(d.dc, old);
        DeleteObject(font);
    }
    (bounds.cx as f32 / 3.).ceil()
}
