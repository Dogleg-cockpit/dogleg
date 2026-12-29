//! Alerts and rock names drawn over the game. This is a separate window that
//! sits on top of the borderless game. It takes no clicks and no focus, and
//! nothing here touches the game's process, files or input.
//!
//! The game reports no scan number, so a rock is named from the number the
//! player types in the mining tools or, only when switched on, from the number
//! visible on the screen.
use crate::{App, control::Access, layouts::Rule, mining};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[cfg(test)]
use std::fs;

/// How long a typed number and a number read off the screen stay up.
const TYPED: Duration = Duration::from_secs(20);
pub(crate) const SEEN: Duration = Duration::from_secs(2);
const LINES: usize = 4;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Top,
    Left,
    Right,
    Bottom,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    alerts: bool,
    pub(crate) rocks: bool,
    /// Read the scan number off the screen. Off until the player asks.
    pub(crate) read: bool,
    place: Place,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            alerts: true,
            rocks: true,
            read: false,
            place: Place::Top,
        }
    }
}
/// One line over the game.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    text: String,
    color: u32,
}
const ROCK: u32 = 0x1d5c50;
const LISTED: u32 = 0x8a3d00;
const MEMORY: u32 = 0x8a3a12;
const DEATH: u32 = 0x5c1a22;
const GEAR: u32 = 0x6b4a00;
const EXIT: u32 = 0x0b5a3e;

pub struct Overlay {
    path: String,
    pub(crate) settings: Mutex<Settings>,
    typed: Mutex<Option<(Instant, u32)>>,
    /// Numbers on the screen, with the last time each was read.
    pub(crate) seen: Mutex<Vec<(u32, Instant)>>,
    shown: Mutex<Vec<String>>,
    pub(crate) reading: AtomicBool,
}
impl Overlay {
    pub fn open(mock: bool) -> Self {
        Self::at(format!(
            ".local/overlay-{}.json",
            if mock { "mock" } else { "live" }
        ))
    }
    fn at(path: String) -> Self {
        let settings = crate::store::get(&path);
        Self {
            path,
            settings: Mutex::new(settings),
            typed: Default::default(),
            seen: Default::default(),
            shown: Default::default(),
            reading: Default::default(),
        }
    }
    fn save(&self, next: Settings) -> std::io::Result<()> {
        let mut settings = self.settings.lock().unwrap();
        crate::store::put(&self.path, serde_json::to_vec(&next)?)?;
        *settings = next;
        Ok(())
    }
    /// What the player should see now.
    fn lines(
        &self,
        frame: &Value,
        fresh: bool,
        rule: impl Fn(&str) -> Rule,
        listed: impl Fn(&str) -> bool,
    ) -> Vec<Line> {
        let settings = *self.settings.lock().unwrap();
        let mut lines = vec![];
        // A test from the alert editor shows even with alerts off.
        if let Some(id) = frame["alertTest"]["id"].as_str() {
            let r = rule(id);
            let level = r.limit.map_or(String::new(), |_| {
                format!(" {}%", frame["alertTest"]["percent"])
            });
            lines.push(Line {
                text: format!("TEST {}{level}", r.label),
                color: r.color,
            });
        }
        // The player asked for this one jump, so it shows with alerts off too.
        if fresh && let Some(text) = exit(&frame["data"]["exit"]) {
            lines.push(Line { text, color: EXIT });
        }
        // Long enough to read while the game fades out.
        if settings.alerts && frame["death"]["age"].as_u64().is_some_and(|age| age < 30) {
            let text = |k: &str| frame["death"][k].as_str().unwrap_or_default().to_owned();
            lines.extend(["title", "detail"].map(|k| Line {
                text: text(k),
                color: DEATH,
            }));
        }
        if settings.alerts && frame["gear"]["age"].as_u64().is_some_and(|age| age < 20) {
            let text = |k: &str| frame["gear"][k].as_str().unwrap_or_default();
            lines.extend([text("title").to_uppercase(), text("text").into()].map(|text| Line { text, color: GEAR }));
        }
        if settings.alerts && frame["memory"]["level"].as_u64() > Some(0) {
            lines.push(Line {
                text: format!("PC MEMORY {}% USED", frame["memory"]["used"]),
                color: MEMORY,
            });
        }
        if settings.alerts && fresh {
            lines.extend(alerts(frame, &rule));
        }
        lines.truncate(LINES);
        if settings.rocks {
            let mut numbers: Vec<u32> = vec![];
            if let Some((at, n)) = *self.typed.lock().unwrap()
                && at.elapsed() < TYPED
            {
                numbers.push(n);
            }
            if settings.read {
                let seen = self.seen.lock().unwrap();
                numbers.extend(
                    seen.iter()
                        .filter(|(_, at)| at.elapsed() < SEEN)
                        .map(|s| s.0),
                );
            }
            let mut once = vec![];
            numbers.retain(|n| !once.contains(n) && (once.push(*n), true).1);
            for n in numbers.into_iter().take(3) {
                let name = mining::name(n).unwrap_or("No known rock".into());
                // The build list on the Crafting page still lacks it.
                let mark = if listed(&name) { "  ON YOUR LIST" } else { "" };
                lines.push(Line {
                    text: format!("{n}  {name}{mark}"),
                    color: if mark.is_empty() { ROCK } else { LISTED },
                });
            }
        }
        lines
    }
}
/// The last seconds before the planned exit from quantum travel.
fn exit(d: &Value) -> Option<String> {
    let s = d["s"].as_f64().filter(|_| d["state"] == "on")?;
    match s {
        _ if s > 10. || s < -3. => None,
        _ if s > 0. => Some(format!("EXIT QUANTUM IN {}", s.ceil())),
        _ => Some("EXIT QUANTUM NOW".into()),
    }
}
/// The alert rules of public/alerts.js, most urgent first. The player's own
/// limits, colors and switches apply.
fn alerts(frame: &Value, rule: &impl Fn(&str) -> Rule) -> Vec<Line> {
    let d = &frame["data"];
    if !matches!(
        frame["status"].as_str(),
        Some("Connected" | "On foot" | "EVA")
    ) || !d.is_object()
    {
        return vec![];
    }
    let foot = matches!(d["movement"].as_str(), Some("On foot" | "EVA"));
    let quiet = |k: &str| !d["quiet"][k].is_null();
    let low = |k: &str, value: &Value| {
        let r = rule(k);
        value.as_f64().filter(|n| {
            r.enabled && *n >= 0. && r.limit.is_some_and(|limit| *n <= limit as f64 / 100.)
        })
    };
    let lit = |k: &str| {
        let level = d["warnings"][k].as_i64().filter(|n| (3..=6).contains(n))?;
        (!quiet(k) && rule(k).enabled).then_some(level)
    };
    let pct = |n: f64| format!("{}%", (n * 100.).round());
    let (mut urgent, mut rest) = (vec![], vec![]);
    let line = |k: &str, text: String| Line {
        text,
        color: rule(k).color,
    };
    if let Some(n) = low("personal", &d["vitalHealth"]) {
        urgent.push(line("personal", format!("HEALTH {}", pct(n))));
    }
    if let Some(n) = low("oxygen", &d["oxygen"]) {
        urgent.push(line("oxygen", format!("O₂ {}", pct(n))));
    }
    if !foot {
        if let Some(n) = low("hull", &d["health"]) {
            urgent.push(line("hull", format!("HULL {}", pct(n))));
        } else if d["underFire"] == true && rule("combat").enabled {
            let hull = d["health"].as_f64().map(pct).unwrap_or_default();
            rest.push(line("combat", format!("COMBAT {hull}").trim().into()));
        }
        for (k, text) in [
            ("missile", "MISSILE"),
            ("hit", "HIT"),
            ("proximity", "PROXIMITY"),
        ] {
            if lit(k).is_some() {
                urgent.push(line(k, text.into()));
            }
        }
        if d["landed"] == false {
            let empty = vec![];
            let faces = d["faces"].as_array().unwrap_or(&empty);
            let weakest = faces
                .iter()
                .enumerate()
                .filter_map(|(i, v)| Some((i, v.as_f64()?)))
                .filter(|(_, n)| *n >= 0.)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let side = |i: usize| match faces.len() {
                2 | 4 => ["FRONT", "BACK", "LEFT", "RIGHT"][i],
                _ => "SHIELD",
            };
            if !quiet("shield") {
                let whole = d["shield"].as_f64();
                // The worst of the whole shield and its weakest face.
                let worst = weakest
                    .map(|(i, n)| (side(i), n))
                    .into_iter()
                    .chain(whole.map(|n| ("SHIELD", n)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((name, n)) = worst
                    && low("critical", &json!(n)).is_some()
                {
                    urgent.push(line("critical", format!("{name} {}", pct(n))));
                } else if let Some((i, n)) = weakest
                    && low("face", &json!(n)).is_some()
                {
                    rest.push(line("face", format!("{} {}", side(i), pct(n))));
                } else if let Some(n) = low("shield", &d["shield"]) {
                    rest.push(line("shield", format!("SHIELD {}", pct(n))));
                }
            }
            if let Some(n) = low("h2", &d["h2"]) {
                urgent.push(line("h2", format!("HYDROGEN {}", pct(n))));
            }
            if let Some(n) = low("qt", &d["qt"]) {
                rest.push(line("qt", format!("QUANTUM FUEL {}", pct(n))));
            }
            if d["boostCritical"] == true && rule("boost").enabled {
                rest.push(line("boost", "BOOST LIMIT".into()));
            }
        }
        for k in [
            "shields",
            "power",
            "cooling",
            "thrusters",
            "weapons",
            "radar",
            "drive",
        ] {
            if let Some(level) = lit(k) {
                let cause = d["weaponIssue"]["short"]
                    .as_str()
                    .filter(|_| k == "weapons");
                let text = format!("{} {}", rule(k).label, cause.unwrap_or_default());
                let list = if level >= 5 { &mut urgent } else { &mut rest };
                list.push(line(k, text.trim().into()));
            }
        }
    }
    urgent.append(&mut rest);
    urgent
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Set { settings: Settings },
    Scan { number: u32 },
}
fn view(app: &App, access: &Access) -> Json<Value> {
    let o = &app.overlay;
    // The lines can name another player, as the death notice does, and that
    // name stays on this PC for a display without the control role.
    let shown = if access.control { o.shown.lock().unwrap().clone() } else { vec![] };
    Json(json!({
        "settings":*o.settings.lock().unwrap(),
        "shown":shown,
        "reading":o.reading.load(Ordering::Relaxed),
        "control":access.control
    }))
}
pub async fn get(State(app): State<Arc<App>>, Extension(access): Extension<Access>) -> Json<Value> {
    view(&app, &access)
}
pub async fn post(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(edit): Json<Edit>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    match edit {
        Edit::Set { settings } => app
            .overlay
            .save(settings)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        Edit::Scan { number } => {
            if mining::name(number).is_none() {
                return Err(StatusCode::BAD_REQUEST);
            }
            *app.overlay.typed.lock().unwrap() = Some((Instant::now(), number));
        }
    }
    Ok(view(&app, &access))
}
/// The simulator never draws on the screen.
pub fn start(app: Arc<App>) {
    if app.feed.simulated {
        return;
    }
    let state = app.clone();
    crate::keep::thread("scan marks", move || {
        let mut marks = screen::Marks::new();
        loop {
            std::thread::sleep(Duration::from_millis(60));
            let asked = state.scan.asked();
            let game = if asked.is_empty() { None } else { screen::game() };
            let unit = game.map_or(1., |g| (g.bottom - g.top) as f32 / 1440.);
            let bars = asked.into_iter().map(|b| b.map(|n| (n * unit).round() as i32));
            marks.update(game, bars.collect());
        }
    });
    let state = app.clone();
    crate::keep::thread("overlay", move || {
        let mut window = screen::Window::new();
        let mut last = (Value::Null, Instant::now());
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let game = screen::game();
            let lines = if game.is_some() {
                let frame = state.layouts.frame(&state.feed, true);
                if frame["sequence"] != last.0 {
                    last = (frame["sequence"].clone(), Instant::now());
                }
                let fresh = last.1.elapsed() < Duration::from_millis(2500);
                state
                    .overlay
                    .lines(
                        &frame,
                        fresh,
                        |id| state.layouts.rule(id),
                        |rock| state.bench.lacks(rock),
                    )
            } else {
                vec![]
            };
            *state.overlay.shown.lock().unwrap() = lines.iter().map(|l| l.text.clone()).collect();
            let place = state.overlay.settings.lock().unwrap().place;
            window.update(game, &lines, place);
        }
    });
}

/// The Windows side: one click-through window.
pub mod screen {
    use super::{Line, Place};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    };

    pub(crate) fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    /// Where the game is, while it is the window in front.
    pub fn game() -> Option<RECT> {
        // Anti-cheat can stop Windows from naming the program. The window's
        // own title then stands in, as it does for the keyboard bridge.
        match crate::bridge::front() {
            (Some(name), _) if name.eq_ignore_ascii_case("StarCitizen.exe") => {}
            (None, title) if title.trim() == "Star Citizen" => {}
            _ => return None,
        }
        // SAFETY: plain queries with a buffer that outlives the call.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut area = RECT::default();
            (GetWindowRect(GetForegroundWindow(), &mut area) != 0
                && area.right - area.left >= 640
                && area.bottom - area.top >= 480)
                .then_some(area)
        }
    }
    /// A memory bitmap of 32-bit pixels, top row first.
    pub(crate) struct Canvas {
        pub dc: HDC,
        bitmap: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u8,
        pub width: i32,
        pub height: i32,
    }
    impl Canvas {
        pub fn new(width: i32, height: i32) -> Option<Self> {
            // `pixels` counts on this size. A height below zero would turn
            // into a bitmap all the same, and into a wrong length there.
            if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
                return None;
            }
            // SAFETY: every handle is checked, and Drop releases them.
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                if dc.is_null() {
                    return None;
                }
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = width;
                info.bmiHeader.biHeight = -height;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let mut bits = null_mut();
                let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if bitmap.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let old = SelectObject(dc, bitmap);
                Some(Self {
                    dc,
                    bitmap,
                    old,
                    bits: bits.cast(),
                    width,
                    height,
                })
            }
        }
        pub fn pixels(&mut self) -> &mut [u8] {
            // SAFETY: the section holds width × height 4-byte pixels and lives
            // as long as self. GdiFlush finishes drawing first.
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(
                    self.bits,
                    self.width as usize * self.height as usize * 4,
                )
            }
        }
    }
    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: handles made in new, released once.
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bitmap);
                DeleteDC(self.dc);
            }
        }
    }
    /// A font that is given back however `paint` ends. Windows lets one
    /// program hold ten thousand such handles and then draws nothing more.
    struct Font(HGDIOBJ);
    impl Drop for Font {
        fn drop(&mut self) {
            // SAFETY: made by CreateFontW, selected nowhere by now, released once.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
    /// The lines as colored plates, one under the other, ready to blend.
    fn paint(lines: &[Line], screen: i32) -> Option<Canvas> {
        let unit = (screen as f32 / 1080.).max(0.7);
        let (text, plate, gap, pad) = (
            (26. * unit) as i32,
            (40. * unit) as i32,
            (6. * unit) as i32,
            (18. * unit) as i32,
        );
        let face = wide("Bahnschrift SemiBold Condensed");
        // SAFETY: GDI calls on handles made here, all released below.
        unsafe {
            let font = CreateFontW(
                -text,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                face.as_ptr(),
            );
            let held = Font(font);
            let probe = Canvas::new(1, 1)?;
            let before = SelectObject(probe.dc, font);
            let words: Vec<Vec<u16>> = lines
                .iter()
                .map(|l| l.text.encode_utf16().collect())
                .collect();
            let widths: Vec<i32> = words
                .iter()
                .map(|w| {
                    let mut size = SIZE::default();
                    GetTextExtentPoint32W(probe.dc, w.as_ptr(), w.len() as i32, &mut size);
                    size.cx
                })
                .collect();
            SelectObject(probe.dc, before);
            let width = widths.iter().max()? + pad * 2;
            let height = lines.len() as i32 * (plate + gap) - gap;
            let mut canvas = Canvas::new(width, height)?;
            let before = SelectObject(canvas.dc, font);
            SetBkMode(canvas.dc, TRANSPARENT as i32);
            SetTextColor(canvas.dc, 0xffffff);
            SetTextAlign(canvas.dc, TA_CENTER);
            for (n, w) in words.iter().enumerate() {
                let y = n as i32 * (plate + gap) + (plate - text) / 2 - text / 12;
                TextOutW(canvas.dc, width / 2, y, w.as_ptr(), w.len() as i32);
            }
            SelectObject(canvas.dc, before);
            drop(held);
            // GDI knows no alpha. White on black gives the coverage of each
            // pixel, which then mixes the text into its plate.
            for (i, p) in canvas.pixels().chunks_exact_mut(4).enumerate() {
                let (x, y) = (i as i32 % width, i as i32 / width);
                let row = (y / (plate + gap)) as usize;
                let half = widths[row] / 2 + pad;
                let inside = y % (plate + gap) < plate && (x - width / 2).abs() < half;
                if !inside {
                    p.fill(0);
                    continue;
                }
                let ink = p[0].max(p[1]).max(p[2]) as u32;
                let back = 215u32;
                let alpha = back + (255 - back) * ink / 255;
                for (c, shift) in [(0, 0), (1, 8), (2, 16)] {
                    let own = (lines[row].color >> shift) & 255;
                    p[c] = ((own * (255 - ink) / 255 * back + 255 * ink) / 255).min(alpha) as u8;
                }
                p[3] = alpha as u8;
            }
            Some(canvas)
        }
    }
    /// A window over the game, made on the thread that updates it.
    fn window(class: &str) -> HWND {
        // SAFETY: a standard window with the default procedure. NOACTIVATE
        // and TRANSPARENT keep focus and clicks with the game.
        let handle = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let name = wide(class);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST,
            name.as_ptr(),
            wide("Dogleg overlay").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
        };
        if handle.is_null() {
            tracing::warn!("The overlay window could not be made");
        }
        handle
    }
    /// Puts a picture on such a window, above the game.
    fn put(handle: HWND, canvas: &Canvas, x: i32, y: i32) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the canvas outlives the call that copies it.
        unsafe {
            UpdateLayeredWindow(
                handle,
                null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: canvas.width,
                    cy: canvas.height,
                },
                canvas.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            SetWindowPos(
                handle,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    /// Lets Windows know the window still answers.
    fn pump() {
        // SAFETY: messages of this thread's own windows.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }
    /// Yellow corners on boxes the scan asks for. The scan finds everything by
    /// a place's weakest color, and yellow has no blue, so it does not see them.
    pub struct Marks {
        handle: HWND,
        shown: Option<(Vec<[i32; 4]>, [i32; 4])>,
    }
    /// A window lives as long as its thread. The thread outlives a fault in
    /// the code that draws, so what was on the screen then is taken off here.
    fn close(handle: HWND) {
        if !handle.is_null() {
            // SAFETY: called by the owner of the window, on the thread that made it.
            unsafe { DestroyWindow(handle) };
        }
    }
    impl Drop for Marks {
        fn drop(&mut self) {
            close(self.handle);
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            close(self.handle);
        }
    }
    const YELLOW: [u8; 4] = [0, 200, 255, 255];
    impl Marks {
        pub fn new() -> Self {
            Self { handle: window("DoglegMarks"), shown: None }
        }
        /// `bars` are in places of the game's picture.
        pub fn update(&mut self, game: Option<RECT>, bars: Vec<[i32; 4]>) {
            if self.handle.is_null() {
                return;
            }
            pump();
            let Some(area) = game.filter(|_| !bars.is_empty()) else {
                if self.shown.take().is_some() {
                    // SAFETY: this thread's own window.
                    unsafe { ShowWindow(self.handle, SW_HIDE) };
                }
                return;
            };
            let next = (bars, [area.left, area.top, area.right, area.bottom]);
            if self.shown.as_ref() == Some(&next) {
                return;
            }
            let edge = |n: usize| next.0.iter().map(move |b| b[n]);
            let (left, top) = (edge(0).min().unwrap_or(0), edge(1).min().unwrap_or(0));
            let (right, bottom) = (edge(2).max().unwrap_or(0), edge(3).max().unwrap_or(0));
            let Some(mut canvas) = Canvas::new(right - left, bottom - top) else { return };
            let width = canvas.width;
            let pixels = canvas.pixels();
            pixels.fill(0);
            for b in &next.0 {
                for y in b[1] - top..b[3] - top {
                    for x in b[0] - left..b[2] - left {
                        pixels[((y * width + x) * 4) as usize..][..4].copy_from_slice(&YELLOW);
                    }
                }
            }
            put(self.handle, &canvas, area.left + left, area.top + top);
            self.shown = Some(next);
        }
    }
    pub struct Window {
        handle: HWND,
        shown: Option<(Vec<Line>, (i32, i32, i32, i32), Place)>,
    }
    impl Window {
        /// Made on the thread that updates it.
        pub fn new() -> Self {
            Self {
                handle: window("DoglegOverlay"),
                shown: None,
            }
        }
        pub fn update(&mut self, game: Option<RECT>, lines: &[Line], place: Place) {
            if self.handle.is_null() {
                return;
            }
            pump();
            let Some(area) = game.filter(|_| !lines.is_empty()) else {
                if self.shown.take().is_some() {
                    // SAFETY: this thread's own window.
                    unsafe { ShowWindow(self.handle, SW_HIDE) };
                }
                return;
            };
            let next = (
                lines.to_vec(),
                (area.left, area.top, area.right, area.bottom),
                place,
            );
            if self.shown.as_ref() == Some(&next) {
                return;
            }
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let Some(canvas) = paint(lines, height) else {
                return;
            };
            let edge = height / 14;
            let x = match place {
                Place::Left => area.left + edge,
                Place::Right => area.right - canvas.width - edge,
                _ => area.left + (width - canvas.width) / 2,
            };
            let y = match place {
                Place::Top => area.top + edge,
                Place::Bottom => area.bottom - canvas.height - height / 5,
                _ => area.top + height / 3,
            };
            put(self.handle, &canvas, x, y);
            self.shown = Some(next);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        /// Writes the painted plates to .local/overlay.bmp for a look.
        #[test]
        fn plates_are_painted() {
            let line = |text: &str, color| Line {
                text: text.into(),
                color,
            };
            let lines = [
                line("HULL 41%", 0xb21f39),
                line("BOOST LIMIT", 0x744210),
                line("17080  Iron × 4", super::super::ROCK),
            ];
            let mut canvas = paint(&lines, 1440).unwrap();
            let (width, height) = (canvas.width, canvas.height);
            let pixels = canvas.pixels().to_vec();
            assert_eq!(pixels.len(), (width * height * 4) as usize);
            // Plates under the text, nothing between or beside them.
            assert!(pixels.chunks_exact(4).any(|p| p[3] == 255));
            assert!(pixels.chunks_exact(4).any(|p| p[3] == 0));
            // Blending needs every color at or below its alpha.
            assert!(
                pixels
                    .chunks_exact(4)
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            );
            if let Ok(path) = std::env::var("DOGLEG_OVERLAY_SHOT") {
                let mut raw = format!("P6\n{width} {height}\n255\n").into_bytes();
                raw.extend(pixels.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]));
                std::fs::write(path, raw).unwrap();
            }
        }
        /// The real window, far outside every screen.
        #[test]
        fn window_never_takes_focus() {
            let area = RECT {
                left: -30000,
                top: -30000,
                right: -28080,
                bottom: -28920,
            };
            let lines = [Line {
                text: "HULL 41%".into(),
                color: 0xb21f39,
            }];
            let mut window = Window::new();
            assert!(!window.handle.is_null());
            // SAFETY: queries on this test's own window.
            unsafe {
                window.update(Some(area), &lines, Place::Top);
                assert_ne!(IsWindowVisible(window.handle), 0);
                assert_ne!(GetForegroundWindow(), window.handle);
                let style = GetWindowLongW(window.handle, GWL_EXSTYLE) as u32;
                for bit in [WS_EX_TRANSPARENT, WS_EX_NOACTIVATE, WS_EX_TOPMOST] {
                    assert_ne!(style & bit, 0);
                }
                let mut r = RECT::default();
                GetWindowRect(window.handle, &mut r);
                assert!(r.left > area.left && r.right < area.right && r.top > area.top);
                assert!(r.right - r.left > 80);
                window.update(None, &lines, Place::Top);
                assert_eq!(IsWindowVisible(window.handle), 0);
                window.update(Some(area), &[], Place::Top);
                assert_eq!(IsWindowVisible(window.handle), 0);
                // Gone with its owner, as after a fault in the thread.
                window.update(Some(area), &lines, Place::Top);
                let handle = window.handle;
                drop(window);
                assert_eq!(IsWindow(handle), 0);
            }
            // Nothing to read out there, but the whole path runs.
            #[cfg(feature = "screen")]
            assert_eq!(crate::sight::read(area), Some(vec![]));
        }
        /// The corners are where they should be, in a color with no blue, and
        /// the window takes no focus.
        #[test]
        fn marks_take_no_focus() {
            let area = RECT { left: -30000, top: -30000, right: -27440, bottom: -28560 };
            let mut marks = Marks::new();
            assert!(!marks.handle.is_null());
            marks.update(Some(area), vec![[1900, 500, 1912, 580], [1900, 570, 1980, 580]]);
            // SAFETY: queries on this test's own window.
            unsafe {
                assert_ne!(IsWindowVisible(marks.handle), 0);
                assert_ne!(GetForegroundWindow(), marks.handle);
                let mut r = RECT::default();
                GetWindowRect(marks.handle, &mut r);
                assert_eq!((r.left, r.top, r.right, r.bottom), (-28100, -29500, -28020, -29420));
                marks.update(Some(area), vec![]);
                assert_eq!(IsWindowVisible(marks.handle), 0);
                let handle = marks.handle;
                drop(marks);
                assert_eq!(IsWindow(handle), 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rule(id: &str) -> Rule {
        crate::layouts::default_rule(id)
    }
    fn texts(frame: &Value) -> Vec<String> {
        alerts(frame, &rule).into_iter().map(|l| l.text).collect()
    }
    #[test]
    fn alert_lines() {
        let mut f = json!({"status":"Connected","data":{
            "movement":"Seated","landed":false,"health":0.4,"shield":0.6,
            "faces":[0.9,0.18,0.8,0.7],"h2":0.05,"qt":0.5,"vitalHealth":1.0,"oxygen":0.97,
            "warnings":{"missile":3,"power":5,"weapons":4,"radar":2},
            "weaponIssue":{"short":"OVERHEAT"},"quiet":{}}});
        assert_eq!(
            texts(&f),
            [
                "HULL 40%",
                "MISSILE",
                "HYDROGEN 5%",
                "POWER",
                "BACK 18%",
                "WEAPONS OVERHEAT"
            ]
        );
        // A critical face overrides, and flight modes explain their warnings.
        f["data"]["faces"][1] = json!(0.1);
        assert!(texts(&f).contains(&"BACK 10%".to_owned()));
        f["data"]["quiet"] = json!({"shield":"NAV mode","weapons":"NAV mode"});
        assert_eq!(texts(&f), ["HULL 40%", "MISSILE", "HYDROGEN 5%", "POWER"]);
        f["data"]["health"] = json!(0.9);
        f["data"]["underFire"] = json!(true);
        assert!(texts(&f).contains(&"COMBAT 90%".to_owned()));
        f["data"]["movement"] = json!("On foot");
        assert!(texts(&f).is_empty());
        f["status"] = json!("Waiting for host");
        f["data"]["vitalHealth"] = json!(0.1);
        assert!(texts(&f).is_empty());
    }
    #[test]
    fn exit_line() {
        let line = |s: f64, state: &str| exit(&json!({"state":state,"s":s}));
        assert_eq!(line(2.2, "on").unwrap(), "EXIT QUANTUM IN 3");
        assert_eq!(line(-0.1, "on").unwrap(), "EXIT QUANTUM NOW");
        assert!(line(11., "on").is_none() && line(-4., "on").is_none());
        assert!(line(2., "off").is_none() && exit(&Value::Null).is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "tables"), ignore = "Needs the game's tables")]
    fn typed_and_read_numbers() {
        let path =
            std::env::temp_dir().join(format!("dogleg-overlay-{}.json", rand::random::<u64>()));
        let o = Overlay::at(path.to_str().unwrap().into());
        let text = |o: &Overlay| -> Vec<String> {
            let all = o.lines(&json!({}), true, rule, |rock| rock.starts_with("Iron"));
            all.into_iter().map(|l| l.text).collect()
        };
        o.seen.lock().unwrap().push((3170, Instant::now()));
        assert!(text(&o).is_empty(), "reading the screen starts off");
        *o.typed.lock().unwrap() = Some((Instant::now(), 17080));
        assert_eq!(text(&o), ["17080  Iron × 4  ON YOUR LIST"]);
        let read = Settings {
            read: true,
            ..Default::default()
        };
        o.save(read).unwrap();
        assert_eq!(text(&o).len(), 2);
        assert_eq!(*Overlay::at(o.path.clone()).settings.lock().unwrap(), read);
        let _ = fs::remove_file(path);
    }
}
