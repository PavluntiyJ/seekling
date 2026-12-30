//! Drawing and colours.

use super::{Hwnd, Rect, none};
use seekling_native::wide;
use std::ptr::null;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::HIGHCONTRASTW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW, WM_SETFONT};

pub use windows_sys::Win32::Graphics::Gdi::{COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT};
pub use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_END_ELLIPSIS, DT_RIGHT};

/// What something is drawn on.
#[derive(Clone, Copy)]
pub struct Dc(pub(super) HDC);

/// A brush or font. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Obj(pub(super) isize);

impl Obj {
    fn new(o: HGDIOBJ) -> Obj {
        Obj(o as isize)
    }
    fn raw(self) -> HGDIOBJ {
        self.0 as HGDIOBJ
    }
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

pub fn brush(color: u32) -> Obj {
    // SAFETY: takes a colour.
    Obj::new(unsafe { CreateSolidBrush(color) })
}
pub fn font(height: i32, weight: FONT_WEIGHT, face: &str) -> Obj {
    let quality = CLEARTYPE_QUALITY.into();
    // SAFETY: the text ends in a zero.
    Obj::new(unsafe {
        CreateFontW(-height, 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET.into(), 0, 0, quality, 0, wide(face).as_ptr())
    })
}
/// Deletes a brush or font. Only once nothing is left that holds it.
pub fn delete(o: Obj) {
    // SAFETY: Windows refuses what is no object, and what is in use.
    unsafe { DeleteObject(o.raw()) };
}
pub fn set_font(h: Hwnd, font: Obj) {
    // SAFETY: takes a font.
    unsafe { super::windows::send(h, WM_SETFONT, font.0 as usize, 1) };
}

pub fn system_color(which: SYS_COLOR_INDEX) -> u32 {
    // SAFETY: takes a number.
    unsafe { GetSysColor(which) }
}

/// Whether one of Windows' contrast themes is on.
pub fn high_contrast() -> bool {
    let n = size_of::<HIGHCONTRASTW>() as u32;
    let mut c = HIGHCONTRASTW { cbSize: n, ..Default::default() };
    // SAFETY: the record has its size in it.
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, n, (&raw mut c).cast(), 0) != 0 && c.dwFlags & 1 != 0 }
}

/// Dark or light window frames, and Mica in the title bar where Windows offers it.
pub fn set_frame(h: Hwnd, dark: bool) {
    for (what, value) in [(20, u32::from(dark)), (38, 2)] {
        // SAFETY: the value is a number of four bytes. An attribute that this Windows doesn't know makes the call fail.
        unsafe { DwmSetWindowAttribute(h.raw(), what, (&raw const value).cast(), 4) };
    }
}
/// Gives a control the parts of a theme.
pub fn set_theme(h: Hwnd, name: &str) {
    // SAFETY: the text ends in a zero.
    unsafe { SetWindowTheme(h.raw(), wide(name).as_ptr(), null()) };
}

/// Draws the window in answer to WM_PAINT.
pub fn paint(h: Hwnd, f: impl FnOnce(Dc)) {
    let mut p = PAINTSTRUCT::default();
    // SAFETY: the record is whole, and the same for both calls.
    unsafe {
        f(Dc(BeginPaint(h.raw(), &mut p)));
        EndPaint(h.raw(), &p);
    }
}

/// Something to measure texts with.
pub fn measure<T>(f: impl FnOnce(Dc) -> T) -> T {
    // SAFETY: what is made is deleted.
    unsafe {
        let dc = CreateCompatibleDC(none());
        let out = f(Dc(dc));
        DeleteDC(dc);
        out
    }
}

impl Dc {
    /// Draws a part in memory first, so that nobody sees half of it. It begins at the left upper corner.
    pub fn buffered(self, w: i32, h: i32, f: impl FnOnce(Dc)) {
        // SAFETY: what is made is deleted, and the bitmap is no longer in use by then.
        unsafe {
            let mem = CreateCompatibleDC(self.0);
            let bmp = CreateCompatibleBitmap(self.0, w.max(1), h);
            let old = SelectObject(mem, bmp);
            f(Dc(mem));
            BitBlt(self.0, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
    }

    /// Draws with a font and puts the old one back.
    pub fn with_font<T>(self, font: Obj, f: impl FnOnce() -> T) -> T {
        // SAFETY: takes a font.
        let old = unsafe { SelectObject(self.0, font.raw()) };
        let out = f();
        // SAFETY: that is the one that was there.
        unsafe { SelectObject(self.0, old) };
        out
    }

    pub fn flat(self, r: Rect, color: u32) {
        let b = brush(color);
        // SAFETY: takes a brush, and the record is whole.
        unsafe { FillRect(self.0, &r.raw(), b.raw()) };
        delete(b);
    }

    /// Draws a picture whose pixels have four bytes: blue, green, red and nothing.
    pub fn pixels(self, r: Rect, px: &[u8]) {
        let (w, h) = (r.w(), r.h());
        if w <= 0 || h <= 0 || px.len() != w as usize * h as usize * 4 {
            return;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // From top to bottom.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let (w, h) = (w as u32, h as u32);
        // SAFETY: there are as many pixels as the record says.
        unsafe { SetDIBitsToDevice(self.0, r.l, r.t, w, h, 0, 0, 0, h, px.as_ptr().cast(), &info, DIB_RGB_COLORS) };
    }

    pub fn text_color(self, color: u32) {
        // SAFETY: takes a colour.
        unsafe { SetTextColor(self.0, color) };
    }
    pub fn back_color(self, color: u32) {
        // SAFETY: takes a colour.
        unsafe { SetBkColor(self.0, color) };
    }

    /// Writes one line in the middle of a height. `how` says where from side to side, and whether dots stand for what doesn't fit.
    pub fn write(self, font: Obj, color: u32, text: &str, r: Rect, how: DRAW_TEXT_FORMAT) {
        self.text_color(color);
        // SAFETY: the text ends in a zero, and the record is whole.
        self.with_font(font, || unsafe {
            SetBkMode(self.0, TRANSPARENT as i32);
            DrawTextW(self.0, wide(text).as_ptr(), -1, &mut r.raw(), how | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        });
    }
    /// Writes from a point on, with the font that is there.
    pub fn write_at(self, x: i32, y: i32, text: &[u16]) {
        // SAFETY: the text is as long as it is said to be.
        unsafe {
            SetBkMode(self.0, TRANSPARENT as i32);
            TextOutW(self.0, x, y, text.as_ptr(), text.len() as i32);
        }
    }
    /// How wide and high a text is.
    pub fn extent(self, text: &[u16]) -> (i32, i32) {
        let mut s = SIZE::default();
        // SAFETY: the text is as long as it is said to be.
        unsafe { GetTextExtentPoint32W(self.0, text.as_ptr(), text.len() as i32, &mut s) };
        (s.cx, s.cy)
    }
}

/// A list of pictures. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Images(pub(super) HIMAGELIST);

impl Images {
    /// A list for pictures of this size.
    pub fn new(w: i32, h: i32) -> Images {
        // SAFETY: takes numbers.
        Images(unsafe { ImageList_Create(w, h, ILC_COLOR, 1, 1) })
    }
    pub fn delete(self) {
        // SAFETY: takes a list, or none.
        unsafe { ImageList_Destroy(self.0) };
    }
    pub fn size(self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: both numbers are there until the call is over.
        unsafe { ImageList_GetIconSize(self.0, &mut w, &mut h) };
        (w, h)
    }
    pub fn draw(self, i: i32, dc: Dc, x: i32, y: i32) {
        // SAFETY: takes a list and numbers.
        unsafe { ImageList_Draw(self.0, i, dc.0, x, y, ILD_TRANSPARENT) };
    }
}
