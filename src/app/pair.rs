//! The window that pairs a device: a QR code to scan and the same code to
//! type. A switch picks control or viewing, since a camera that sees two
//! codes may read the wrong one.
//!
//! The QR code is the address with the code behind a #, which a browser never
//! sends by itself. Both change at every start of the server.
use crate::wide;
use qrcodegen::{QrCode, QrCodeEcc};
use std::{
    ptr::null_mut,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
};

#[derive(Clone, Default)]
pub struct Codes {
    pub url: String,
    pub control: String,
    pub display: String,
    /// Windows Firewall keeps other devices out.
    pub shut: bool,
}
impl Codes {
    pub fn new(url: &str, codes: &serde_json::Value, shut: bool) -> Self {
        let code = |k: &str| codes[k].as_str().unwrap_or_default().to_owned();
        Self { url: url.to_owned(), control: code("shortControl"), display: code("shortDisplay"), shut }
    }
}
static CODES: Mutex<Option<Codes>> = Mutex::new(None);
const CLASS: &str = "DoglegPair";
/// At 100 percent.
const SIZE: (i32, i32) = (400, 590);
/// Left, top, width and height of the switch.
const SWITCH: (i32, i32, i32, i32) = (50, 110, 300, 38);
/// Whether it shows the code for display only. Opens on CONTROL.
static VIEW: AtomicBool = AtomicBool::new(false);
const GUEST: &str = if cfg!(feature = "owner") { "To look, without buttons" } else { "A guest: the cockpit only" };

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
pub fn link(url: &str, code: &str) -> String {
    format!("{url}#pair={code}")
}
/// Only this PC opens an address that begins like this.
fn alone(url: &str) -> bool {
    url.contains("//127.")
}

/// The half of the switch at this place, if any: true is display only.
fn pressed(x: i32, y: i32) -> Option<bool> {
    let (left, top, w, h) = SWITCH;
    ((left..left + w).contains(&x) && (top..top + h).contains(&y)).then_some(x >= left + w / 2)
}
fn turn(window: HWND, view: bool) {
    VIEW.store(view, Ordering::Relaxed);
    // SAFETY: a window of this thread.
    unsafe { InvalidateRect(window, std::ptr::null(), 0) };
}
unsafe fn text(dc: HDC, words: &str, at: RECT, size: i32, bold: bool, color: u32, center: bool) {
    // SAFETY: the font is taken out of the picture before it is deleted.
    unsafe {
        let font = CreateFontW(-size, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
        let before = SelectObject(dc, font);
        SetTextColor(dc, color);
        let words = wide(words);
        let mut at = at;
        DrawTextW(dc, words.as_ptr(), -1, &mut at, DT_WORDBREAK | DT_NOPREFIX | if center { DT_CENTER } else { DT_LEFT });
        SelectObject(dc, before);
        DeleteObject(font);
    }
}
unsafe fn fill(dc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
    // SAFETY: a brush that is deleted after its only use.
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }, brush);
        DeleteObject(brush);
    }
}
unsafe fn draw(window: HWND, codes: &Codes) {
    let (dark, soft, accent, white) = (rgb(8, 18, 28), rgb(150, 175, 190), rgb(94, 214, 240), rgb(255, 255, 255));
    // SAFETY: everything between BeginPaint and EndPaint of this window.
    unsafe {
        let mut paint: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(window, &mut paint);
        let mut all = RECT::default();
        GetClientRect(window, &mut all);
        let dpi = GetDpiForSystem() as i32;
        let px = |n: i32| n * dpi / 96;
        let place = |x: i32, y: i32, w: i32, h: i32| RECT { left: px(x), top: px(y), right: px(x + w), bottom: px(y + h) };
        fill(dc, 0, 0, all.right, all.bottom, dark);
        SetBkMode(dc, TRANSPARENT as i32);
        let hint = if alone(&codes.url) {
            "Only this PC can open Dogleg now. To use a tablet or laptop, click the tray icon and pick your home network under Network address."
        } else if codes.shut {
            "Windows Firewall keeps other devices out now. Click the tray icon and choose to let them in, then scan this."
        } else {
            "Scan it with the camera of the device, or open the address and type the 8 digits."
        };
        text(dc, &codes.url, place(12, 16, 376, 28), px(18), true, white, true);
        text(dc, hint, place(24, 46, 352, 60), px(14), false, soft, true);
        let view = VIEW.load(Ordering::Relaxed);
        for (n, name) in ["CONTROL", "DISPLAY ONLY"].into_iter().enumerate() {
            let (left, on) = (SWITCH.0 + SWITCH.2 / 2 * n as i32, view == (n == 1));
            fill(dc, px(left), px(SWITCH.1), px(SWITCH.2 / 2), px(SWITCH.3), if on { accent } else { rgb(22, 42, 58) });
            text(dc, name, place(left, SWITCH.1 + 8, SWITCH.2 / 2, 24), px(15), true, if on { dark } else { soft }, true);
        }
        let (what, code) = if view { (GUEST, &codes.display) } else { ("Can press keys and change things", &codes.control) };
        text(dc, what, place(24, 158, 352, 20), px(13), false, soft, true);
        let (x, y, side) = (px(50), px(186), px(300));
        fill(dc, x, y, side, side, white);
        if let Ok(qr) = QrCode::encode_text(&link(&codes.url, code), QrCodeEcc::Medium) {
            // Whole pixels for each point, and the white edge a reader needs.
            let point = (side / (qr.size() + 8)).max(1);
            let edge = (side - point * qr.size()) / 2;
            for (row, column) in (0..qr.size()).flat_map(|r| (0..qr.size()).map(move |c| (r, c))) {
                if qr.get_module(column, row) {
                    fill(dc, x + edge + column * point, y + edge + row * point, point, point, 0);
                }
            }
        }
        text(dc, code, place(24, 494, 352, 46), px(34), true, white, true);
        text(dc, "New codes come with every start. Keep them private.", place(24, 552, 352, 24), px(13), false, soft, true);
        EndPaint(window, &paint);
    }
}
unsafe extern "system" fn handle(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match what {
        WM_PAINT => {
            let codes = CODES.lock().unwrap().clone().unwrap_or_default();
            // SAFETY: Windows asked this window to paint itself.
            unsafe { draw(window, &codes) };
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: no pointers.
            let dpi = unsafe { GetDpiForSystem() } as i32;
            let at = |n: isize| n as i16 as i32 * 96 / dpi;
            if let Some(view) = pressed(at(l), at(l >> 16)) {
                turn(window, view);
            }
            0
        }
        // Tab, space, left and right.
        WM_KEYDOWN if matches!(w, 0x09 | 0x20 | 0x25 | 0x27) => {
            turn(window, !VIEW.load(Ordering::Relaxed));
            0
        }
        WM_KEYDOWN if w == 0x1b => {
            // SAFETY: a window of this thread.
            unsafe { DestroyWindow(window) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends the loop of this thread only.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: passes on what Windows sent.
        _ => unsafe { DefWindowProcW(window, what, w, l) },
    }
}
/// Paints the open window again, if there is one.
fn again() -> HWND {
    // SAFETY: a window that is gone by then makes both calls do nothing.
    unsafe {
        let window = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
        if !window.is_null() {
            InvalidateRect(window, std::ptr::null(), 0);
        }
        window
    }
}
/// The server started again: an open window shows its new codes, where it is.
pub fn renew(codes: Codes) {
    let mut now = CODES.lock().unwrap();
    if now.is_some() {
        *now = Some(codes);
        drop(now);
        again();
    }
}
/// The firewall opened or closed while the window is open.
pub fn shut(on: bool) {
    let mut now = CODES.lock().unwrap();
    if let Some(codes) = now.as_mut().filter(|c| c.shut != on) {
        codes.shut = on;
        drop(now);
        again();
    }
}
/// Opens the window, or brings the open one to the front.
pub fn show(codes: Codes) {
    let open = CODES.lock().unwrap().replace(codes).is_some();
    if open {
        // SAFETY: as above.
        unsafe { SetForegroundWindow(again()) };
        return;
    }
    VIEW.store(false, Ordering::Relaxed);
    let class = wide(CLASS);
    // Its own thread, so the icon keeps working while it is open.
    std::thread::spawn(move || {
        // SAFETY: the usual window and message loop, on the thread that made them.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let mut look: WNDCLASSW = std::mem::zeroed();
            look.lpfnWndProc = Some(handle);
            look.hInstance = module;
            look.lpszClassName = class.as_ptr();
            look.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&look);
            let style = WS_CAPTION | WS_SYSMENU;
            let dpi = GetDpiForSystem() as i32;
            let mut size = RECT { left: 0, top: 0, right: SIZE.0 * dpi / 96, bottom: SIZE.1 * dpi / 96 };
            AdjustWindowRect(&mut size, style, 0);
            let (w, h) = (size.right - size.left, size.bottom - size.top);
            let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
            let window = CreateWindowExW(0, class.as_ptr(), wide("Pair a device with Dogleg").as_ptr(), style | WS_VISIBLE, x, y, w, h, null_mut(), null_mut(), module, std::ptr::null());
            if !window.is_null() {
                SetForegroundWindow(window);
                let mut next: MSG = std::mem::zeroed();
                while GetMessageW(&mut next, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&next);
                    DispatchMessageW(&next);
                }
            }
        }
        *CODES.lock().unwrap() = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_address_in_the_code() {
        assert_eq!(link("https://192.0.2.7:4173/", "00000042"), "https://192.0.2.7:4173/#pair=00000042");
        // Small enough to read across a desk: at most 33 points wide.
        let long = link("https://255.255.255.255:41830/", "12345678");
        assert!(QrCode::encode_text(&long, QrCodeEcc::Medium).unwrap().size() <= 33);
        assert!(alone("http://127.0.0.1:4173/") && !alone("https://192.0.2.7:4173/"));
    }
    #[test]
    fn the_switch() {
        assert_eq!(pressed(60, 120), Some(false));
        assert_eq!(pressed(340, 120), Some(true));
        assert_eq!(pressed(60, 200), None);
    }
    /// `<test program> pair::tests::look --ignored` shows it for ten seconds.
    #[test]
    #[ignore = "Opens a window"]
    fn look() {
        show(Codes { url: "https://192.0.2.7:4173/".into(), control: "12345678".into(), display: "00000042".into(), shut: false });
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
