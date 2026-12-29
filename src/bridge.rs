//! The keyboard bridge. One deliberate tap on a paired control device becomes
//! one press of the player's own keyboard binding for that action, sent to the
//! game window on this PC. Nothing here runs on its own: the only caller is
//! the paired command handler in `control.rs`. No sequences, no repeats, no
//! game memory. A control the game's SDK lists is never pressed from here.
use crate::{
    App,
    bindings::{Book, Bound},
    control::Access,
};
use axum::{
    Json,
    extract::{Extension, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    sync::{Arc, LazyLock},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId},
};

#[cfg(feature = "keys")]
const MANIFEST: &str = include_str!("../bridge.json");
#[cfg(not(feature = "keys"))]
const MANIFEST: &str = r#"{"controls":[]}"#;
/// The controls the bridge may press, by the game's own action names.
pub static CONTROLS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(MANIFEST).expect("valid bridge manifest")
});
const TRACE: &str = ".local/bridge-trace.txt";
fn controls() -> impl Iterator<Item = &'static Value> {
    CONTROLS["controls"].as_array().into_iter().flatten()
}
/// The manifest entry for one control.
fn spec(id: &str) -> Option<&'static Value> {
    controls().find(|c| c["id"] == id)
}

/// One key as the game sees it: a hardware scan code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub code: u16,
    pub extended: bool,
}
const MODIFIERS: [&str; 6] = ["lalt", "ralt", "lctrl", "rctrl", "lshift", "rshift"];
/// The game's name for a key, as its binding files spell it.
fn key(name: &str) -> Option<(Key, String)> {
    let plain = |code| Key {
        code,
        extended: false,
    };
    let wide = |code| Key {
        code,
        extended: true,
    };
    const ROWS: [(&str, u16); 4] = [
        ("1234567890", 0x02),
        ("qwertyuiop", 0x10),
        ("asdfghjkl", 0x1e),
        ("zxcvbnm", 0x2c),
    ];
    if name.len() == 1 {
        let c = name.chars().next()?;
        let (row, first) = ROWS.iter().find(|(row, _)| row.contains(c))?;
        return Some((
            plain(first + row.find(c)? as u16),
            c.to_ascii_uppercase().to_string(),
        ));
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        let code = match n {
            1..=10 => 0x3a + n,
            11 | 12 => 0x4c + n,
            13..=15 => 0x57 + n,
            _ => return None,
        };
        return Some((plain(code), format!("F{n}")));
    }
    if let Some(n) = name.strip_prefix("np_") {
        let (key, text) = match n {
            "0" => (plain(0x52), "0"),
            "1" => (plain(0x4f), "1"),
            "2" => (plain(0x50), "2"),
            "3" => (plain(0x51), "3"),
            "4" => (plain(0x4b), "4"),
            "5" => (plain(0x4c), "5"),
            "6" => (plain(0x4d), "6"),
            "7" => (plain(0x47), "7"),
            "8" => (plain(0x48), "8"),
            "9" => (plain(0x49), "9"),
            "add" => (plain(0x4e), "+"),
            "subtract" => (plain(0x4a), "−"),
            "multiply" => (plain(0x37), "×"),
            "divide" => (wide(0x35), "÷"),
            "period" => (plain(0x53), "."),
            "enter" => (wide(0x1c), "Enter"),
            _ => return None,
        };
        return Some((key, format!("Num {text}")));
    }
    let (key, text) = match name {
        "escape" => (plain(0x01), "Esc"),
        "minus" => (plain(0x0c), "-"),
        "equals" => (plain(0x0d), "="),
        "backspace" => (plain(0x0e), "Backspace"),
        "tab" => (plain(0x0f), "Tab"),
        "lbracket" => (plain(0x1a), "["),
        "rbracket" => (plain(0x1b), "]"),
        "enter" => (plain(0x1c), "Enter"),
        "lctrl" => (plain(0x1d), "Left Ctrl"),
        "semicolon" => (plain(0x27), ";"),
        "apostrophe" => (plain(0x28), "'"),
        "tilde" => (plain(0x29), "`"),
        "lshift" => (plain(0x2a), "Left Shift"),
        "backslash" => (plain(0x2b), "\\"),
        "comma" => (plain(0x33), ","),
        "period" => (plain(0x34), "."),
        "slash" => (plain(0x35), "/"),
        "rshift" => (plain(0x36), "Right Shift"),
        "lalt" => (plain(0x38), "Left Alt"),
        "space" => (plain(0x39), "Space"),
        "capslock" => (plain(0x3a), "Caps Lock"),
        "scrolllock" => (plain(0x46), "Scroll Lock"),
        "rctrl" => (wide(0x1d), "Right Ctrl"),
        "ralt" => (wide(0x38), "Right Alt"),
        "home" => (wide(0x47), "Home"),
        "up" => (wide(0x48), "Up"),
        "pgup" => (wide(0x49), "Page Up"),
        "left" => (wide(0x4b), "Left"),
        "right" => (wide(0x4d), "Right"),
        "end" => (wide(0x4f), "End"),
        "down" => (wide(0x50), "Down"),
        "pgdn" => (wide(0x51), "Page Down"),
        "insert" => (wide(0x52), "Insert"),
        "delete" => (wide(0x53), "Delete"),
        _ => return None,
    };
    Some((key, text.to_owned()))
}
/// A binding such as "f6+lalt": the keys to hold together, modifiers first,
/// and how to show it to the player.
pub fn chord(input: &str) -> Result<(Vec<Key>, String), String> {
    let mut names: Vec<&str> = input.split('+').map(str::trim).collect();
    if names.is_empty() || names.len() > 4 || names.iter().any(|n| n.is_empty()) {
        return Err("The game binding is empty".into());
    }
    // A stable sort keeps the bound key last, after any modifiers.
    names.sort_by_key(|n| !MODIFIERS.contains(n));
    let mut keys = Vec::new();
    let mut text = Vec::new();
    for name in names {
        let (k, label) =
            key(name).ok_or_else(|| format!("The bridge cannot press the key \"{name}\""))?;
        keys.push(k);
        text.push(label);
    }
    Ok((keys, text.join(" + ")))
}
/// Show a keyboard binding the way the bridge names keys, or as the game
/// spells it when the bridge does not know the key.
pub fn pretty(input: &str) -> String {
    chord(input).map_or_else(|_| input.to_owned(), |(_, text)| text)
}

/// A resolved press, ready to send.
#[derive(Debug)]
pub struct Press {
    keys: Vec<Key>,
    /// "Left Alt + F5"
    pub text: String,
    ms: u64,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Off,
    Simulated,
    Live,
}
pub struct Bridge {
    mode: Mode,
    pub book: Arc<Book>,
    /// Controls the player switched off. Kept in `.local/bridge.json`.
    off: Mutex<HashSet<String>>,
    store: Option<PathBuf>,
    /// One press at a time, so held modifiers never leak into the next key.
    busy: Arc<tokio::sync::Mutex<()>>,
    /// What the simulator would have pressed.
    pub sent: Mutex<Vec<String>>,
}
impl Bridge {
    fn new(mode: Mode, book: Book, store: Option<PathBuf>) -> Self {
        let off = store
            .as_deref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|v| v["off"].as_array().cloned())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .filter(|id| spec(id).is_some())
            .collect();
        Self {
            mode,
            book: Arc::new(book),
            off: Mutex::new(off),
            store,
            busy: Default::default(),
            sent: Default::default(),
        }
    }
    /// Presses nothing. Tests and a switched-off configuration use this.
    pub fn off(book: Book) -> Self {
        Self::new(Mode::Off, book, None)
    }
    /// Resolves bindings and records what it would press, without pressing.
    pub fn simulated(book: Book) -> Self {
        Self::new(Mode::Simulated, book, None)
    }
    /// Presses real keys into the game window.
    pub fn live(book: Book) -> Self {
        Self::new(Mode::Live, book, Some(PathBuf::from(".local/bridge.json")))
    }
    /// `None` for anything that is not a bridge control. Otherwise the press
    /// for the player's current binding, or why there is none.
    pub fn resolve(&self, id: &str) -> Option<Result<Press, String>> {
        spec(id).map(|spec| {
            if self.mode == Mode::Off {
                return Err("The keyboard bridge is off".to_owned());
            }
            if self.off.lock().unwrap().contains(id) {
                return Err("Switched off in Bindings".to_owned());
            }
            let none = || "No keyboard key is bound in the game".to_owned();
            let map = spec["map"].as_str().unwrap_or_default();
            let (input, special) = match self.book.keyboard(map, id) {
                Some(Bound::Yours(set, special)) => (set[0].1.clone(), special),
                Some(Bound::Game(list)) => (list[0].clone(), false),
                Some(Bound::Cleared | Bound::None) => return Err(none()),
                // The default profile is not on this PC: use the noted default.
                None => (spec["default"].as_str().ok_or_else(none)?.to_owned(), false),
            };
            if special {
                return Err("Double-tap binding, never pressed".into());
            }
            let (keys, text) = chord(&input)?;
            let ms = if spec["press"] == "hold" {
                CONTROLS["holdMs"].as_u64().unwrap_or(450)
            } else {
                CONTROLS["tapMs"].as_u64().unwrap_or(60)
            };
            Ok(Press {
                keys,
                text,
                ms: ms.clamp(30, 800),
            })
        })
    }
    /// Whether any control could be pressed right now.
    pub fn ready(&self) -> bool {
        self.mode != Mode::Off
            && controls()
                .filter_map(|c| c["id"].as_str())
                .any(|id| matches!(self.resolve(id), Some(Ok(_))))
    }
    /// Every control with its key or the reason it has none.
    pub fn status(&self) -> Value {
        let off = self.off.lock().unwrap().clone();
        let controls: Vec<_> = controls()
            .filter_map(|spec| Some((spec["id"].as_str()?, spec)))
            .map(|(id, spec)| {
                let mut row = json!({"id":id,"label":spec["label"],"group":spec["group"],"map":spec["map"],"press":spec["press"],"on":!off.contains(id)});
                match self.resolve(id) {
                    Some(Ok(press)) => {
                        row["ready"] = json!(true);
                        row["keys"] = json!(press.text);
                    }
                    Some(Err(reason)) => {
                        row["ready"] = json!(false);
                        row["reason"] = json!(reason);
                    }
                    None => {}
                }
                row
            })
            .collect();
        json!({
            "mode": match self.mode { Mode::Off => "off", Mode::Simulated => "simulated", Mode::Live => "live" },
            "controls": controls,
        })
    }
    fn switch(&self, id: &str, on: bool) -> bool {
        if spec(id).is_none() {
            return false;
        }
        let mut off = self.off.lock().unwrap();
        if on {
            off.remove(id);
        } else {
            off.insert(id.to_owned());
        }
        if let Some(path) = &self.store {
            let mut list: Vec<_> = off.iter().collect();
            list.sort();
            let _ = crate::store::put(path, json!({"off":list}).to_string());
        }
        true
    }
    /// Send one resolved press. The caller has already passed the gate.
    pub async fn press(&self, id: &str, press: Press) -> Result<String, String> {
        // The turn goes with the press itself. A display that drops its request
        // halfway ends this call, and the keys already held must still keep the
        // next press waiting.
        let turn = self.busy.clone().lock_owned().await;
        match self.mode {
            Mode::Off => Err("The keyboard bridge is off".into()),
            Mode::Simulated => {
                self.sent
                    .lock()
                    .unwrap()
                    .push(format!("{id} {} {}", press.text, press.ms));
                Ok(format!("Simulated key · {}", press.text))
            }
            Mode::Live => {
                let (keys, ms) = (press.keys, press.ms);
                let result = tokio::task::spawn_blocking(move || {
                    let _turn = turn;
                    crate::press::press(&keys, ms)
                })
                .await
                .unwrap_or_else(|_| Err("The key press did not finish".into()));
                trace(&match &result {
                    Ok(()) => format!("{id} | {} | {ms} ms | sent", press.text),
                    Err(why) => format!("{id} | {} | refused: {why}", press.text),
                });
                result.map(|()| format!("Pressed {}", press.text))
            }
        }
    }
}
/// A short local record of what the bridge pressed, to review after a session.
/// Key names such as "Num −" are letters of several bytes, and the shared
/// helper cuts an old half off without splitting one.
fn trace(line: &str) {
    crate::feed::note(TRACE, line);
}

/// The window in front: the file name of the program that owns it, and
/// its title for when Windows will not name the program.
pub fn front() -> (Option<String>, String) {
    // SAFETY: plain Win32 queries with buffers that outlive the calls.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return (None, String::new());
        }
        let mut caption = [0u16; 128];
        let n = GetWindowTextW(window, caption.as_mut_ptr(), caption.len() as i32);
        let title = String::from_utf16_lossy(&caption[..n.clamp(0, 127) as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return (None, title);
        }
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        let path = String::from_utf16_lossy(&buffer[..(len as usize).min(buffer.len())]);
        let name = path.rsplit(['\\', '/']).next().unwrap_or_default().to_owned();
        (ok.then_some(name), title)
    }
}

/// The Bindings view: every binding the game knows, plus what the bridge can press.
pub async fn view(State(app): State<Arc<App>>) -> Result<Json<Value>, StatusCode> {
    let bridge = app.feed.bridge.clone();
    tokio::task::spawn_blocking(move || {
        let mut out = bridge.book.snapshot();
        out["bridge"] = bridge.status();
        Json(out)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    id: String,
    on: bool,
}
/// The per-control enable switch. Turning a control on never presses it.
pub async fn switch(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Json(ask): Json<Switch>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if !app.feed.bridge.switch(&ask.id, ask.on) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(app.feed.bridge.status()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::tests::{DEFAULTS, PROFILE};
    #[test]
    fn key_names() {
        let codes = |input: &str| -> Vec<(u16, bool)> {
            chord(input)
                .unwrap()
                .0
                .iter()
                .map(|k| (k.code, k.extended))
                .collect()
        };
        assert_eq!(codes("f5"), [(0x3f, false)]);
        assert_eq!(codes("f10"), [(0x44, false)]);
        assert_eq!(codes("f11"), [(0x57, false)]);
        assert_eq!(codes("f12"), [(0x58, false)]);
        // The game writes the modifier on either side. It always goes down first.
        assert_eq!(codes("f6+lalt"), [(0x38, false), (0x40, false)]);
        assert_eq!(codes("ralt+np_5"), [(0x38, true), (0x4c, false)]);
        assert_eq!(codes("rctrl+lshift+k"), [(0x1d, true), (0x2a, false), (0x25, false)]);
        assert_eq!(codes("1"), [(0x02, false)]);
        assert_eq!(codes("0"), [(0x0b, false)]);
        assert_eq!(codes("m"), [(0x32, false)]);
        assert_eq!(codes("np_divide"), [(0x35, true)]);
        assert_eq!(codes("np_enter"), [(0x1c, true)]);
        assert_eq!(codes("up"), [(0x48, true)]);
        assert_eq!(codes("np_8"), [(0x48, false)]);
        assert_eq!(chord("lalt+f5").unwrap().1, "Left Alt + F5");
        assert_eq!(pretty("np_8"), "Num 8");
        assert_eq!(pretty("mouse1"), "mouse1");
        for bad in ["", "f5+", "mouse1", "f16", "maxis_z", "a+b+c+d+e"] {
            assert!(chord(bad).is_err(), "{bad}");
        }
        // Every default in the manifest is a key the bridge can press.
        for spec in controls() {
            let id = spec["id"].as_str().unwrap();
            if let Some(default) = spec["default"].as_str() {
                assert!(chord(default).is_ok(), "{id}");
            }
            assert!(crate::control::DECK["catalog"][id]["bridge"].is_string());
        }
    }
    #[tokio::test]
    #[cfg_attr(not(feature = "keys"), ignore = "Needs the keyboard bridge")]
    async fn resolves_the_players_binding() {
        let bridge = Bridge::simulated(Book::files(Some(PROFILE.into()), Some(DEFAULTS.into())));
        let press = |id: &str| bridge.resolve(id).unwrap();
        assert_eq!(press("v_engineering_assignment_weapons_increase").unwrap().text, "F5");
        let down = press("v_engineering_assignment_engine_decrease").unwrap();
        assert_eq!((down.text.as_str(), down.ms), ("Left Alt + F6", 60));
        assert_eq!(press("v_engineering_assignment_engine_max").unwrap().ms, 450);
        assert_eq!(press("v_weapon_countermeasure_decoy_launch").unwrap().text, "H");
        assert_eq!(press("v_shield_raise_level_forward").unwrap().text, "Num 8");
        assert!(press("v_shield_raise_level_back").unwrap_err().contains("No keyboard key"));
        assert!(press("v_shield_reset_level").unwrap_err().contains("Double-tap"));
        assert!(bridge.resolve("v_lights").is_none());
        assert!(bridge.ready());
        let sent = bridge
            .press("v_shield_raise_level_forward", press("v_shield_raise_level_forward").unwrap())
            .await
            .unwrap();
        assert_eq!(sent, "Simulated key · Num 8");
        assert_eq!(*bridge.sent.lock().unwrap(), ["v_shield_raise_level_forward Num 8 60"]);
        // The switch stops one control and nothing else.
        assert!(bridge.switch("v_shield_raise_level_forward", false));
        assert!(press("v_shield_raise_level_forward").unwrap_err().contains("Switched off"));
        assert!(press("v_shield_raise_level_left").is_ok());
        assert!(!bridge.switch("v_lights", false));
        let status = bridge.status();
        let row = |id: &str| {
            status["controls"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(row("v_shield_raise_level_forward")["on"], false);
        assert_eq!(row("v_shield_raise_level_left")["keys"], "Num 4");
        assert_eq!(row("v_shield_raise_level_back")["ready"], false);
        assert!(bridge.switch("v_shield_raise_level_forward", true));
        assert!(press("v_shield_raise_level_forward").is_ok());
    }
    #[test]
    #[ignore = "Reads which window is in front on this PC. Presses nothing"]
    fn window_in_front() {
        let (program, title) = front();
        println!("program {program:?}, title {} characters", title.chars().count());
        assert!(program.is_some());
    }
    #[tokio::test]
    #[cfg_attr(not(feature = "keys"), ignore = "Needs the keyboard bridge")]
    async fn off_and_fallback() {
        // No default profile on this PC: the noted defaults stand in, and an
        // action with none stays unbound.
        let bridge = Bridge::simulated(Book::files(None, None));
        assert_eq!(
            bridge.resolve("v_engineering_assignment_reset").unwrap().unwrap().text,
            "F8"
        );
        let least = bridge.resolve("v_engineering_assignment_shields_min").unwrap().unwrap();
        assert_eq!((least.text.as_str(), least.ms), ("Left Alt + F7", 450));
        assert!(bridge.resolve("v_shield_reset_level").unwrap().is_err());
        let off = Bridge::off(Book::files(Some(PROFILE.into()), Some(DEFAULTS.into())));
        assert!(!off.ready());
        let refused = off.resolve("v_engineering_assignment_reset").unwrap();
        assert!(refused.unwrap_err().contains("bridge is off"));
    }
}
