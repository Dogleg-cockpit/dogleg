//! Dogleg in the system tray. It starts the server without a window, starts
//! it again when it stops, and installs new versions at a quiet moment.
#![windows_subsystem = "windows"]
mod icon;
mod net;
mod pair;
#[cfg(any(not(feature = "owner"), test))]
#[cfg_attr(feature = "owner", allow(dead_code))]
mod release;
mod server;
#[cfg(feature = "owner")]
mod source;
mod update;
mod wall;

use serde_json::{Value, json};
use server::{HIDDEN, Job, Server, log};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use update::{Build, Outcome};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};

/// How long it has to stay quiet before an update goes in.
const QUIET: Duration = Duration::from_secs(10);
/// How long the app before this one watches whether the server comes up.
pub const HANDOVER: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Now {
    /// What the server does, and whether that needs a look.
    line: String,
    trouble: bool,
    update: String,
    codes: Value,
    moment: Option<(Instant, Value)>,
}
pub struct Shared {
    pub root: PathBuf,
    pub args: Vec<String>,
    /// For the tests. The app never starts it by itself, because the
    /// simulator has other pairings and paired displays would ask for a code.
    pub simulator: bool,
    /// Also for the tests: no icon and no shortcuts.
    pub unseen: bool,
    now: Mutex<Now>,
    pub ready: Mutex<Option<Build>>,
    /// The last failed step, as written to the log.
    pub failure: Mutex<String>,
    pub check: AtomicBool,
    install: AtomicBool,
    restart: AtomicBool,
    quit: AtomicBool,
    aside: AtomicBool,
    /// The handle that marks this app as the one running.
    single: AtomicUsize,
    /// Where the server listens, and whether with https on this PC alone too.
    at: Mutex<SocketAddr>,
    tls: bool,
    /// An address picked in the menu.
    pick: Mutex<Option<Ipv4Addr>>,
    /// The address is new, and nobody has opened the pairing window since.
    fresh: AtomicBool,
    /// For a Windows notification: title, text, and whether it is about
    /// pairing and waits for the codes.
    news: Mutex<Option<(String, String, bool)>>,
    /// Why Windows Firewall keeps other devices out, and a wish to look again.
    wall: Mutex<Option<&'static str>>,
    look: AtomicBool,
}
impl Shared {
    pub fn url(&self) -> String {
        let at = *self.at.lock().unwrap();
        let secure = !at.ip().is_loopback() || self.tls;
        format!("{}://{at}/", if secure { "https" } else { "http" })
    }
    /// The server goes to another address. Browsers keep a pairing for one
    /// address only, so every display has to be paired there once.
    fn moved(&self, to: SocketAddr) {
        *self.at.lock().unwrap() = to;
        let displays = !to.ip().is_loopback();
        self.renewed(displays);
        if displays {
            self.tell("Dogleg has a new address", &format!("{}\nClick here to pair your displays with it.", self.url()), true);
        }
        self.status(&format!("Moving to {to}"), false);
    }
    pub fn tell(&self, title: &str, text: &str, codes: bool) {
        *self.news.lock().unwrap() = Some((title.into(), text.into(), codes));
    }
    /// Kept over a restart, or an update could take the news away.
    fn renewed(&self, on: bool) {
        self.fresh.store(on, Ordering::Relaxed);
        update::keep(self, "newAddress", json!(on));
    }
    fn pairing(&self) -> pair::Codes {
        pair::Codes::new(&self.url(), &self.now.lock().unwrap().codes, self.wall.lock().unwrap().is_some())
    }
    pub fn dir(&self) -> PathBuf {
        self.root.join(r".local\app")
    }
    /// The first app for this folder gets the mark.
    fn claim(&self) -> bool {
        let name: String = self.root.to_string_lossy().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        // SAFETY: a name that ends in zero, and a handle closed at most once.
        unsafe {
            let mark = CreateMutexW(null(), 0, wide(&format!("Dogleg{name}")).as_ptr());
            if mark.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(mark);
                return false;
            }
            self.single.store(mark as usize, Ordering::Relaxed);
        }
        true
    }
    /// Makes room for the next version of this app, or comes back.
    pub fn step_aside(&self, on: bool) {
        self.aside.store(on, Ordering::Relaxed);
        if on {
            let mark = self.single.swap(0, Ordering::Relaxed);
            if mark != 0 {
                // SAFETY: the swap makes this the only one to close it.
                unsafe { CloseHandle(mark as HANDLE) };
            }
        } else {
            self.claim();
        }
    }
    /// Why an update has to wait, from the server's last word.
    fn wait(&self) -> Option<String> {
        match &self.now.lock().unwrap().moment {
            Some((at, m)) if at.elapsed() < Duration::from_secs(3) => m["wait"].as_str().map(str::to_owned),
            _ => Some("no word from the server".into()),
        }
    }
    fn status(&self, line: &str, trouble: bool) {
        let mut now = self.now.lock().unwrap();
        if now.line != line {
            log(&self.dir().join("app.log"), line);
        }
        now.line = line.to_owned();
        now.trouble = trouble;
    }
}
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
#[cfg(not(feature = "owner"))]
fn message(text: &str) {
    let text = text.to_owned();
    // Its own thread, so the icon keeps working while it is open.
    std::thread::spawn(move || {
        // SAFETY: both texts outlive the call.
        unsafe { MessageBoxW(null_mut(), wide(&text).as_ptr(), wide("Dogleg").as_ptr(), MB_OK | MB_SETFOREGROUND) }
    });
}
fn open(target: &str) {
    // SAFETY: texts that outlive the call.
    unsafe { ShellExecuteW(null_mut(), null(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}
/// One hidden PowerShell call with its input in variables, never in the text.
fn powershell(script: &str, vars: &[(&str, &str)]) -> Option<String> {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .envs(vars.iter().copied())
        .stdin(Stdio::null())
        .creation_flags(HIDDEN)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
/// "Startup" or "Programs": the shortcut there, whether it exists or not.
fn shortcut(folder: &str) -> Option<PathBuf> {
    let base = Path::new(&std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs");
    Some(if folder == "Startup" { base.join("Startup") } else { base }.join("Dogleg.lnk"))
}
fn link(shared: &Shared, folder: &str, on: bool) {
    let Some(file) = shortcut(folder) else { return };
    if !on {
        let _ = fs::remove_file(file);
        return;
    }
    let icon = shared.dir().join("dogleg.ico");
    let _ = fs::write(&icon, icon::file());
    powershell(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:DD_LINK); $s.TargetPath=$env:DD_EXE; $s.WorkingDirectory=$env:DD_ROOT; $s.IconLocation=$env:DD_ICON; $s.Save()",
        &[
            ("DD_LINK", &file.to_string_lossy()),
            ("DD_EXE", &shared.root.join("Dogleg.exe").to_string_lossy()),
            ("DD_ROOT", &shared.root.to_string_lossy()),
            ("DD_ICON", &icon.to_string_lossy()),
        ],
    );
}
const PUBLIC: &str = "Windows has this network as Public, not Private";
/// The displays are only for a private network, as in Start.ps1.
fn private(at: &SocketAddr) -> Result<(), &'static str> {
    if at.ip().is_loopback() {
        return Ok(());
    }
    let script = "$a=Get-NetIPAddress -AddressFamily IPv4 -IPAddress $env:DD_IP -ErrorAction Stop; (Get-NetConnectionProfile -InterfaceIndex $a.InterfaceIndex -ErrorAction Stop).NetworkCategory";
    match powershell(script, &[("DD_IP", &at.ip().to_string())]).as_deref() {
        Some("Private") => Ok(()),
        Some(_) => Err(PUBLIC),
        None => Err("Waiting for the network"),
    }
}

/// A commit by its first letters, a release number whole.
fn short(version: &str) -> &str {
    if version.contains('.') { version } else { version.get(..7).unwrap_or(version) }
}
/// Starts the server, watches it and swaps builds. The only thread that does.
fn run(shared: Arc<Shared>, at: SocketAddr, job: Arc<Job>, after: bool) {
    let mut server = Server::new(shared.clone(), at, job);
    shared.status("Starting", false);
    let mut watch = net::Watch::new();
    let mut tried: Option<Instant> = None;
    let mut public = 0;
    loop {
        if shared.quit.load(Ordering::Relaxed) {
            return;
        }
        if let Some(to) = watch.look(&shared, server.at) {
            (server.at, tried) = (to, None);
        }
        if let Some(why) = &watch.gone {
            shared.status(why, true);
            tried = None;
        } else if tried.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            match private(&server.at) {
                Ok(()) => break,
                Err(why) => {
                    shared.status(why, true);
                    // The second time: right after a start Windows may not know the network yet.
                    public += (why == PUBLIC) as u32;
                    if public == 2 {
                        shared.tell("Dogleg is waiting", &format!("{why}. If this is your home network, click here, open its properties and choose Private network."), false);
                    }
                }
            }
            tried = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let began = Instant::now();
    let mut failures = 0u32;
    let mut later: Option<Instant> = None;
    let mut since = Instant::now();
    let mut next = Some(Instant::now());
    let mut quiet: Option<Instant> = None;
    let mut held = String::new();
    let mut asked: Option<(Value, Instant)> = None;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        if shared.quit.load(Ordering::Relaxed) {
            server.stop();
            return;
        }
        if shared.restart.swap(false, Ordering::Relaxed) {
            shared.status("Restarting", false);
            server.stop();
            (failures, next) = (0, Some(Instant::now()));
        }
        let gone = watch.gone.is_some();
        if let Some(to) = watch.look(&shared, server.at) {
            server.stop();
            server.at = to;
            (failures, next) = (0, Some(Instant::now()));
        } else if gone && watch.gone.is_none() && !server.alive() {
            // The address is back.
            (failures, next) = (0, Some(Instant::now()));
        }
        // Without its address the server could not start, nor an update prove itself.
        if let Some(why) = &watch.gone {
            shared.status(why, true);
            continue;
        }
        if next.is_some_and(|at| at <= Instant::now()) {
            next = None;
            since = Instant::now();
            if let Err(e) = server.start() {
                shared.status(&format!("Could not start: {e}"), true);
            }
        }
        if server.alive() {
            if since.elapsed() > Duration::from_secs(60) {
                failures = 0;
            }
            if shared.now.lock().unwrap().moment.is_some() {
                match watch.refused() {
                    Some(why) => shared.status(why, true),
                    None => shared.status(&format!("Running at {}", server.at), false),
                }
            }
        } else if next.is_none() {
            if after && began.elapsed() < HANDOVER {
                // The app before this one still waits, and puts itself back.
                shared.status("The server did not start after the update", true);
                return;
            }
            // Slower each time: the network may be late, or the game too new.
            let wait = [2, 5, 15, 60, 300][failures.min(4) as usize];
            failures += 1;
            shared.status(&format!("The server stopped. Trying again in {wait} s, see the log"), true);
            next = Some(Instant::now() + Duration::from_secs(wait));
        }
        // With the server down there is nothing an update could interrupt.
        let wait = if server.alive() { shared.wait() } else { None };
        quiet = if wait.is_none() { quiet.or(Some(Instant::now())) } else { None };
        let calm = quiet.is_some_and(|at| at.elapsed() >= QUIET);

        // scripts/restart.ps1 asks through a file and waits for the answer.
        let request = shared.dir().join("request.json");
        if asked.is_none()
            && let Some(call) = fs::read(&request).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            let _ = fs::remove_file(&request);
            asked = Some((call, Instant::now()));
        }
        if let Some((call, at)) = asked.take() {
            let answer = |result: &str, why: &str| {
                let file = shared.dir().join("answer.json");
                let fresh = file.with_extension("new");
                let text = json!({"id":call["id"],"result":result,"why":why}).to_string();
                let _ = fs::write(&fresh, text).and_then(|()| fs::rename(&fresh, &file));
            };
            if calm || call["force"] == true {
                let build = Build { server: call["exe"].as_str().map(PathBuf::from), ..Default::default() };
                shared.status("Restarting", false);
                match update::install(&build, &mut server, &shared) {
                    Outcome::RolledBack(why) => answer("ROLLED BACK", &why),
                    Outcome::Down(why) => answer("DOWN", &why),
                    Outcome::Busy(why) => answer("BUSY", &why),
                    _ => answer("RESTARTED", ""),
                }
                (next, quiet) = (None, None);
            } else if at.elapsed() > Duration::from_secs(90) {
                answer("HELD", &wait.unwrap_or_default());
            } else {
                asked = Some((call, at));
            }
            continue;
        }

        if later.is_some_and(|at| at > Instant::now()) {
            continue;
        }
        let Ok(mut ready) = shared.ready.try_lock() else { continue };
        let Some(build) = ready.clone() else { continue };
        let now = shared.install.swap(false, Ordering::Relaxed);
        if !now && !(calm && update::automatic(&shared)) {
            let line = match &wait {
                Some(why) => format!("Update ready. It waits: {why}"),
                None => "Update ready".into(),
            };
            if line != held {
                log(&shared.dir().join("update.log"), &line);
                held = line.clone();
            }
            shared.now.lock().unwrap().update = line;
            continue;
        }
        shared.now.lock().unwrap().update = "Installing the update".into();
        let outcome = update::install(&build, &mut server, &shared);
        if let Outcome::Busy(_) = outcome {
            later = Some(Instant::now() + Duration::from_secs(5));
            continue;
        }
        log(&shared.dir().join("update.log"), &format!("{outcome:?}"));
        let text = match outcome {
            Outcome::Busy(why) => why,
            Outcome::HandedOver => {
                shared.quit.store(true, Ordering::Relaxed);
                return;
            }
            Outcome::Installed => format!("Updated to {}", build.version.as_deref().map_or("a new build", short)),
            Outcome::RolledBack(why) => format!("Update taken back: {why}"),
            Outcome::Down(why) => {
                shared.status(&why, true);
                why
            }
        };
        shared.now.lock().unwrap().update = text;
        *ready = None;
        (next, quiet) = (None, None);
    }
}

/// The page of Windows' settings where a network becomes Private.
const NETWORK: &str = "ms-settings:network-status";
const TRAY: u32 = WM_APP + 1;
/// The list of addresses in the menu. Those in it count on from here.
const PLACES: usize = 100;
/// What the icon shows now, to change it only when it differs.
static SHOWN: Mutex<(String, Option<[u8; 3]>)> = Mutex::new((String::new(), None));

fn tray(window: HWND, what: u32, tip: &str, dot: Option<[u8; 3]>) -> bool {
    let picture = icon::picture(dot);
    // SAFETY: a structure of the size Windows is told, and an icon Windows
    // copies before it is destroyed.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = CreateIconFromResourceEx(picture.as_ptr(), picture.len() as u32, 1, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR);
        for (to, from) in data.szTip[..127].iter_mut().zip(tip.encode_utf16()) {
            *to = from;
        }
        let good = Shell_NotifyIconW(what, &data) != 0;
        DestroyIcon(data.hIcon);
        good
    }
}
/// A notification beside the clock. Windows holds it back while a game fills
/// the screen, so it never comes up over one.
fn notify(window: HWND, title: &str, text: &str) {
    // SAFETY: a structure of the size Windows is told. Both texts end in zero.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        for (to, from) in data.szInfoTitle[..63].iter_mut().zip(title.encode_utf16()) {
            *to = from;
        }
        for (to, from) in data.szInfo[..255].iter_mut().zip(text.encode_utf16()) {
            *to = from;
        }
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}
fn pair_again(shared: &Shared) {
    pair::show(shared.pairing());
    if shared.fresh.load(Ordering::Relaxed) {
        shared.renewed(false);
    }
}
fn refresh(window: HWND, shared: &Shared) {
    if shared.unseen {
        return;
    }
    let mut shown = SHOWN.lock().unwrap();
    if shared.aside.load(Ordering::Relaxed) {
        if !shown.0.is_empty() {
            tray(window, NIM_DELETE, "", None);
            *shown = Default::default();
        }
        return;
    }
    let (tip, dot) = {
        let now = shared.now.lock().unwrap();
        let fresh = shared.fresh.load(Ordering::Relaxed);
        let shut = shared.wall.lock().unwrap().is_some();
        let dot = if now.trouble || fresh || shut {
            Some([255, 176, 32])
        } else if now.update.starts_with("Update ready") {
            Some([150, 120, 255])
        } else {
            None
        };
        let news = if shut {
            "Windows Firewall keeps other devices out\n"
        } else if fresh {
            "New address: pair your displays again\n"
        } else {
            ""
        };
        (format!("Dogleg: {}\n{news}{}", now.line, now.update), dot)
    };
    if *shown != (tip.clone(), dot) {
        let what = if shown.0.is_empty() { NIM_ADD } else { NIM_MODIFY };
        if tray(window, what, &tip, dot) {
            *shown = (tip, dot);
        }
    }
    let running = shared.now.lock().unwrap().codes.is_object();
    let mut news = shared.news.lock().unwrap();
    if !shown.0.is_empty()
        && let Some((title, text, _)) = news.take_if(|(_, _, codes)| running || !*codes)
    {
        notify(window, &title, &text);
    }
}
fn menu(window: HWND, shared: &Arc<Shared>) {
    let (line, update, running) = {
        let now = shared.now.lock().unwrap();
        (now.line.clone(), now.update.clone(), now.codes.is_object())
    };
    let public = line.ends_with(PUBLIC);
    let ready = update.starts_with("Update ready");
    let starts = shortcut("Startup").is_some_and(|f| f.exists());
    let automatic = update::automatic(shared);
    let fresh = shared.fresh.load(Ordering::Relaxed);
    let shut = shared.wall.lock().unwrap().is_some();
    let at = shared.at.lock().unwrap().ip();
    let mut places = net::places();
    places.push(net::Place { ip: Ipv4Addr::LOCALHOST, adapter: String::new(), name: "Only this PC".into(), home: false });
    let tick = |on: bool| if on { MF_CHECKED } else { 0 };
    let items: [(usize, &str, u32); 18] = [
        (0, &line, MF_GRAYED),
        (0, &update, MF_GRAYED),
        (12, if public { "Set your home network to Private in Windows..." } else { "" }, 0),
        (11, if shut { "Windows Firewall keeps other devices out. Let them in..." } else { "" }, 0),
        (10, if fresh { "New address: pair your displays again..." } else { "" }, if running { 0 } else { MF_GRAYED }),
        (0, "", MF_SEPARATOR),
        (1, "Open dashboard", if running { 0 } else { MF_GRAYED }),
        (2, "Pair a device...", if running { 0 } else { MF_GRAYED }),
        (PLACES, "Network address", MF_POPUP),
        (0, "", MF_SEPARATOR),
        (3, "Install update now", if ready { 0 } else { MF_GRAYED }),
        (4, "Check for updates", 0),
        (5, "Update by itself", tick(automatic)),
        (6, "Start with Windows", tick(starts)),
        (0, "", MF_SEPARATOR),
        (7, "Restart Dogleg", 0),
        (8, "Open logs", 0),
        (9, "Quit", 0),
    ];
    // SAFETY: the menu is destroyed again, and Windows copies the texts.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        for (id, text, flags) in items {
            if flags != MF_SEPARATOR && text.is_empty() {
                continue;
            }
            if id == PLACES {
                // Goes with the menu it is in.
                let list = CreatePopupMenu();
                for (n, p) in places.iter().enumerate() {
                    let text = format!("{}   {}", p.ip, p.name).replace('&', "&&");
                    AppendMenuW(list, tick(p.ip == at), PLACES + 1 + n, wide(&text).as_ptr());
                }
                AppendMenuW(menu, flags, list as usize, wide(text).as_ptr());
                continue;
            }
            // An ampersand would underline the letter after it.
            AppendMenuW(menu, flags, id, wide(&text.replace('&', "&&")).as_ptr());
        }
        SetMenuDefaultItem(menu, 1, 0);
        let mut mouse = POINT::default();
        GetCursorPos(&mut mouse);
        // Without this the menu stays open after a click elsewhere.
        SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, mouse.x, mouse.y, 0, window, null());
        DestroyMenu(menu);
        picked
    };
    match picked {
        1 => open(&shared.url()),
        2 | 10 => pair_again(shared),
        11 => wall::open(shared),
        12 => open(NETWORK),
        3 => shared.install.store(true, Ordering::Relaxed),
        4 => shared.check.store(true, Ordering::Relaxed),
        5 => update::set_automatic(shared, !automatic),
        6 => {
            let shared = shared.clone();
            std::thread::spawn(move || link(&shared, "Startup", !starts));
        }
        7 => shared.restart.store(true, Ordering::Relaxed),
        8 => open(&shared.dir().to_string_lossy()),
        9 => shared.quit.store(true, Ordering::Relaxed),
        n => {
            if let Some(p) = (n as usize).checked_sub(PLACES + 1).and_then(|n| places.get(n)) {
                *shared.pick.lock().unwrap() = Some(p.ip);
            }
        }
    }
}
unsafe extern "system" fn handle(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static BACK: OnceLock<u32> = OnceLock::new();
    let back = *BACK.get_or_init(|| {
        // SAFETY: a text that outlives the call.
        unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }
    });
    let Some(shared) = SHARED.get() else {
        // SAFETY: passes on what Windows sent.
        return unsafe { DefWindowProcW(window, what, w, l) };
    };
    match what {
        TRAY if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) => menu(window, shared),
        // A click on the notification.
        TRAY if l as u32 == NIN_BALLOONUSERCLICK => {
            if shared.now.lock().unwrap().line.ends_with(PUBLIC) {
                open(NETWORK);
            } else if shared.wall.lock().unwrap().is_some() {
                wall::open(shared);
            } else if shared.fresh.load(Ordering::Relaxed) && shared.now.lock().unwrap().codes.is_object() {
                pair_again(shared);
            } else {
                menu(window, shared);
            }
        }
        WM_TIMER => refresh(window, shared),
        // Explorer started again and lost all icons.
        n if n == back => *SHOWN.lock().unwrap() = Default::default(),
        // SAFETY: passes on what Windows sent.
        _ => return unsafe { DefWindowProcW(window, what, w, l) },
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let own = std::env::current_exe().unwrap_or_default();
    let root = args
        .iter()
        .position(|a| a == "--root")
        .and_then(|n| args.get(n + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| own.parent().unwrap_or(Path::new(".")).to_owned());
    let config: Value = fs::read(root.join("config.local.json"))
        .or_else(|_| fs::read(root.join("config.example.json")))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let at: Option<SocketAddr> = format!("{}:{}", config["bind"].as_str().unwrap_or_default(), config["port"]).parse().ok();
    let Some(at) = at.filter(|_| root.join(server::PROGRAM).exists()) else {
        // SAFETY: both texts outlive the call.
        unsafe { MessageBoxW(null_mut(), wide("Dogleg.exe has to stay in the Dogleg folder, beside Start.ps1. If you have not set it up yet, run Setup.cmd there.").as_ptr(), wide("Dogleg").as_ptr(), MB_OK) };
        return;
    };
    let shared = Arc::new(Shared {
        args: args.iter().filter(|a| *a != "--after-update").cloned().collect(),
        simulator: has("--simulator"),
        unseen: has("--unseen"),
        now: Default::default(),
        ready: Default::default(),
        failure: Default::default(),
        check: Default::default(),
        install: Default::default(),
        restart: Default::default(),
        quit: Default::default(),
        aside: Default::default(),
        single: Default::default(),
        at: Mutex::new(at),
        tls: config["tls"] == true,
        pick: Default::default(),
        fresh: Default::default(),
        news: Default::default(),
        wall: Default::default(),
        look: Default::default(),
        root,
    });
    let after = has("--after-update");
    let began = Instant::now();
    while !shared.claim() {
        if !after {
            // Already running: starting it again means "show me".
            open(&shared.url());
            return;
        }
        if began.elapsed() > Duration::from_secs(30) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let first = !shared.dir().exists();
    let _ = fs::create_dir_all(shared.dir());
    shared.fresh.store(update::state(&shared)["newAddress"] == true, Ordering::Relaxed);
    let _ = SHARED.set(shared.clone());
    let job = Arc::new(Job::new());
    let keeper = {
        let (shared, job) = (shared.clone(), job.clone());
        std::thread::spawn(move || run(shared, at, job, after))
    };
    {
        let shared = shared.clone();
        std::thread::spawn(move || wall::follow(shared));
    }
    {
        let shared = shared.clone();
        std::thread::spawn(move || {
            if !shared.unseen && shortcut("Programs").is_some_and(|f| !f.exists()) {
                link(&shared, "Programs", true);
            }
            // The app before this one still writes down that the update went well.
            if after {
                std::thread::sleep(HANDOVER);
            }
            #[cfg(feature = "owner")]
            source::follow(shared, job);
            #[cfg(not(feature = "owner"))]
            release::follow(shared, job);
        });
    }
    // Whoever starts it for the first time sees no window, so show the page.
    // Without a passphrase that page could only wait.
    #[cfg(not(feature = "owner"))]
    if !shared.unseen && !after {
        if !shared.root.join(r".local\telemetry.dpapi").exists() {
            message("There is no game telemetry passphrase yet, so Dogleg cannot read the game. Quit it in the tray beside the clock, run Setup.cmd and paste the passphrase there.");
        } else if first {
            let shared = shared.clone();
            std::thread::spawn(move || {
                for _ in 0..120 {
                    std::thread::sleep(Duration::from_millis(500));
                    if shared.now.lock().unwrap().codes.is_object() {
                        // With the code filled in, so nobody has to look for it.
                        let codes = shared.pairing();
                        open(&pair::link(&codes.url, &codes.control));
                        message("Dogleg runs in the system tray, beside the clock. Its page opens in your browser: press Pair display there. Click the icon to open the page again, pair a tablet or quit.");
                        return;
                    }
                }
            });
        }
    }
    #[cfg(feature = "owner")]
    let _ = first;
    // SAFETY: the usual window and message loop, on the thread that made them.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide("DoglegTray");
        let module = GetModuleHandleW(null());
        let mut look: WNDCLASSW = std::mem::zeroed();
        look.lpfnWndProc = Some(handle);
        look.hInstance = module;
        look.lpszClassName = class.as_ptr();
        RegisterClassW(&look);
        // Never shown. It takes the clicks on the icon.
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
        SetTimer(window, 1, 500, None);
        let mut next: MSG = std::mem::zeroed();
        while !keeper.is_finished() && GetMessageW(&mut next, null_mut(), 0, 0) > 0 {
            TranslateMessage(&next);
            DispatchMessageW(&next);
        }
        shared.step_aside(true);
        refresh(window, &shared);
    }
}
