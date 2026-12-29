//! Swaps a new version in at a quiet moment.
//!
//! It comes from source.rs or release.rs, and has to start on the simulator
//! before it may replace anything. What ran before is kept, and comes back
//! when the new one does not come up on LIVE.
use crate::{
    HANDOVER, Shared,
    server::{HIDDEN, Job, Server, end, log},
};
use serde_json::{Value, json};
use std::{
    fs, io,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// A build to install. What is absent stays as it is.
#[derive(Clone, Default)]
pub struct Build {
    /// The commit, or the number of a release.
    pub version: Option<String>,
    pub server: Option<PathBuf>,
    pub app: Option<PathBuf>,
    pub pages: Option<PathBuf>,
    /// Scripts, notes and the like: a folder, and what to take from it.
    pub rest: Option<(PathBuf, Vec<PathBuf>)>,
}
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Installed,
    /// The new app has started and took over. This one has to leave.
    HandedOver,
    RolledBack(String),
    Down(String),
    /// Nothing was touched.
    Busy(String),
}

pub fn state(shared: &Shared) -> Value {
    fs::read(shared.dir().join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}))
}
pub fn keep(shared: &Shared, key: &str, value: Value) {
    // The menu and the watch over the server both write here.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock();
    let mut all = state(shared);
    all[key] = value;
    let file = shared.dir().join("state.json");
    let fresh = file.with_extension("new");
    // Whoever reads the file just then holds it for a moment. A lost line could
    // bring back an update that failed, or forget the new address.
    for _ in 0..10 {
        if fs::write(&fresh, all.to_string()).and_then(|()| fs::rename(&fresh, &file)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
pub fn automatic(shared: &Shared) -> bool {
    // Somebody who builds the public version from a clone keeps what they built.
    let own = cfg!(not(feature = "owner")) && shared.root.join(".git").exists();
    !state(shared)["manual"].as_bool().unwrap_or(own)
}
pub fn set_automatic(shared: &Shared, on: bool) {
    keep(shared, "manual", json!(!on));
}
pub fn say(shared: &Shared, text: &str) {
    let mut now = shared.now.lock().unwrap();
    if now.update != text {
        log(&shared.dir().join("update.log"), text);
        now.update = text.to_owned();
    }
}
/// Where the versions before and after this one lie.
pub fn beside(shared: &Shared, name: &str) -> PathBuf {
    if cfg!(feature = "owner") { shared.root.join(".tools/app").join(name) } else { shared.dir().join(name) }
}

/// Starts the build on the simulator and asks it for a page.
pub fn trial(ready: &Path, program: &str, job: &Job) -> Result<(), String> {
    let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let config = json!({"bind":"127.0.0.1","port":port,"manifest":"none"});
    fs::write(ready.join("config.local.json"), config.to_string()).map_err(|e| e.to_string())?;
    let mut child = Command::new(ready.join(program))
        .arg("--mock")
        .current_dir(ready)
        .env_remove("DOGLEG_APP")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(HIDDEN)
        .spawn()
        .map_err(|e| e.to_string())?;
    job.hold(&child);
    let began = Instant::now();
    let mut good = false;
    while !good && began.elapsed() < Duration::from_secs(60) && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(250));
        good = page(port).is_ok_and(|head| head.starts_with("HTTP/1.1 200"));
    }
    let _ = child.kill();
    let _ = child.wait();
    if good { Ok(()) } else { Err("the new build did not start on the simulator".into()) }
}
fn page(port: u16) -> io::Result<String> {
    let mut to = TcpStream::connect(("127.0.0.1", port))?;
    to.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(to, "GET /ipad.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
    let mut head = [0; 12];
    to.read_exact(&mut head)?;
    Ok(String::from_utf8_lossy(&head).into_owned())
}
/// Windows and the virus scanner hold a program file for a moment after it
/// stopped or was written, so each step is tried for a while.
fn patient<T>(what: impl Fn() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..60 {
        match what() {
            Err(e) if matches!(e.kind(), io::ErrorKind::PermissionDenied) || e.raw_os_error() == Some(32) => {
                std::thread::sleep(Duration::from_millis(500))
            }
            other => return other,
        }
    }
    what()
}
fn same(a: &Path, b: &Path) -> bool {
    matches!((fs::read(a), fs::read(b)), (Ok(a), Ok(b)) if a == b)
}
/// Copies beside the target first, so the target is never half written.
pub fn swap_in(from: &Path, to: &Path) -> io::Result<()> {
    if same(from, to) {
        return Ok(());
    }
    let fresh = to.with_extension("next");
    patient(|| fs::copy(from, &fresh))?;
    patient(|| fs::rename(&fresh, to))
}
/// Moves a program that may still run out of the way and puts the new one there.
fn replace(from: &Path, to: &Path, before: &Path) -> io::Result<()> {
    let fresh = to.with_extension("next");
    patient(|| fs::copy(from, &fresh))?;
    if to.exists() {
        patient(|| if before.exists() { fs::remove_file(before) } else { Ok(()) })?;
        patient(|| fs::rename(to, before))?;
    }
    patient(|| fs::rename(&fresh, to))
}
fn put_back(before: &Path, to: &Path) -> io::Result<()> {
    let bad = to.with_extension("failed");
    let _ = fs::remove_file(&bad);
    patient(|| fs::rename(to, &bad))?;
    patient(|| fs::copy(before, to))?;
    let _ = fs::remove_file(&bad);
    Ok(())
}
fn files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, out);
            } else if let Ok(part) = path.strip_prefix(base) {
                out.push(part.to_owned());
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}
fn same_pages(a: &Path, b: &Path) -> bool {
    let (one, two) = (files(a), files(b));
    one == two && one.iter().all(|f| same(&a.join(f), &b.join(f)))
}
/// Makes `to` equal to `from`. The start page goes last, because open displays
/// load themselves again when it changes, and old files leave after that.
fn copy_pages(from: &Path, to: &Path) -> io::Result<()> {
    let mut list = files(from);
    list.sort_by_key(|f| f.as_os_str() == "index.html");
    for file in &list {
        let (a, b) = (from.join(file), to.join(file));
        if file.as_os_str() != "index.html" && same(&a, &b) {
            continue;
        }
        fs::create_dir_all(b.parent().unwrap())?;
        let bytes = fs::read(&a)?;
        patient(|| fs::write(&b, &bytes))?;
    }
    for old in files(to).iter().filter(|f| !list.contains(f)) {
        let _ = fs::remove_file(to.join(old));
    }
    Ok(())
}
/// Keeps the files that `copy_rest` will write over.
fn set_aside(root: &Path, list: &[(&Path, &Path)], before: &Path) -> io::Result<()> {
    if before.exists() {
        fs::remove_dir_all(before)?;
    }
    for (_, file) in list.iter().filter(|(_, f)| root.join(f).exists()) {
        let to = before.join(file);
        fs::create_dir_all(to.parent().unwrap())?;
        fs::copy(root.join(file), to)?;
    }
    Ok(())
}
fn copy_rest(root: &Path, list: &[(&Path, &Path)]) -> io::Result<()> {
    for (dir, file) in list {
        fs::create_dir_all(root.join(file).parent().unwrap())?;
        swap_in(&dir.join(file), &root.join(file))?;
    }
    Ok(())
}
fn bring_back(root: &Path, list: &[(&Path, &Path)], before: &Path) -> io::Result<()> {
    for (dir, file) in list {
        let (now, old) = (root.join(file), before.join(file));
        if old.exists() {
            swap_in(&old, &now)?;
        } else if same(&dir.join(file), &now) {
            patient(|| fs::remove_file(&now))?;
        }
    }
    Ok(())
}
/// A copy of the records from before the update. The last five are kept.
fn save_records(shared: &Shared) -> io::Result<()> {
    let base = shared.root.join(r".local\before-update");
    let now = time::OffsetDateTime::now_utc();
    let to = base.join(format!("{}-{:02}{:02}{:02}", now.date(), now.hour(), now.minute(), now.second()));
    fs::create_dir_all(&to)?;
    for entry in fs::read_dir(shared.root.join(".local"))?.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "json" || e == "dpapi" || e == "txt") {
            patient(|| fs::copy(&path, to.join(entry.file_name())))?;
        }
    }
    let mut old: Vec<PathBuf> = fs::read_dir(&base)?.flatten().map(|e| e.path()).collect();
    old.sort();
    old.truncate(old.len().saturating_sub(5));
    old.iter().for_each(|dir| drop(fs::remove_dir_all(dir)));
    Ok(())
}
pub fn install(build: &Build, server: &mut Server, shared: &Shared) -> Outcome {
    // The same lock as scripts/restart.ps1: one swap at a time on this PC.
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(shared.root.join(r".local\restart.lock"));
    let Ok(_lock) = lock else { return Outcome::Busy("another restart is running".into()) };
    let root = &shared.root;
    let exe = server.exe.clone();
    let exe_before = exe.with_file_name("dogleg.previous.exe");
    let (own, own_before) = (root.join("Dogleg.exe"), beside(shared, "Dogleg.previous.exe"));
    let (dist, dist_before) = (root.join("dist"), beside(shared, "previous-dist"));
    let new_server = build.server.as_ref().filter(|p| !same(p, &exe));
    let new_app = build.app.as_ref().filter(|p| !same(p, &own));
    let new_pages = build.pages.as_ref().filter(|p| !same_pages(p, &dist));
    let rest_before = beside(shared, "previous-files");
    let new_rest: Vec<(&Path, &Path)> = build
        .rest
        .iter()
        .flat_map(|(dir, list)| list.iter().map(move |f| (dir.as_path(), f.as_path())))
        .filter(|(dir, f)| !same(&dir.join(f), &root.join(f)))
        .collect();
    let done = |failed: bool| {
        if let Some(version) = &build.version {
            keep(shared, if failed { "failed" } else { "installed" }, json!(version));
        }
    };
    // Everything that can fail without harm comes before the stop.
    let ready = save_records(shared)
        .and_then(|()| set_aside(root, &new_rest, &rest_before))
        .and_then(|()| if new_pages.is_some() { copy_pages(&dist, &dist_before) } else { Ok(()) })
        .and_then(|()| new_server.map_or(Ok(()), |p| replace(p, &exe, &exe_before)))
        .and_then(|()| new_app.map_or(Ok(()), |p| replace(p, &own, &own_before)));
    let mut why = ready.err().map(|e| format!("files could not be replaced: {e}"));
    let restart = new_server.is_some() || new_app.is_some() || build.version.is_none();
    if why.is_none() && !restart {
        why = copy_rest(root, &new_rest).and_then(|()| new_pages.map_or(Ok(()), |p| copy_pages(p, &dist))).err().map(|e| format!("pages could not be replaced: {e}"));
        if why.is_none() {
            done(false);
            catch_up(shared, server, build);
            return Outcome::Installed;
        }
    }
    let mut next = None;
    if why.is_none() {
        server.stop();
        if let Err(e) = copy_rest(root, &new_rest).and_then(|()| new_pages.map_or(Ok(()), |p| copy_pages(p, &dist))) {
            why = Some(format!("pages could not be replaced: {e}"));
        } else if new_app.is_some() {
            // The new app starts the server, and this one watches from here.
            shared.step_aside(true);
            let mut start = Command::new(&own);
            start.args(shared.args.iter()).arg("--after-update").current_dir(root);
            match start.spawn() {
                Ok(mut child) => {
                    let began = Instant::now();
                    let mut since = None;
                    while began.elapsed() < HANDOVER && matches!(child.try_wait(), Ok(None)) {
                        if server.answers() {
                            let first = *since.get_or_insert_with(Instant::now);
                            if first.elapsed() > Duration::from_secs(4) {
                                done(false);
                                catch_up(shared, server, build);
                                return Outcome::HandedOver;
                            }
                        } else {
                            since = None;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    why = Some("the new app did not bring the server up".into());
                    next = Some(child);
                }
                Err(e) => why = Some(format!("the new app did not start: {e}")),
            }
        } else if let Err(e) = server.start() {
            why = Some(format!("the new server did not start: {e}"));
        } else if server.up() {
            done(false);
            catch_up(shared, server, build);
            return Outcome::Installed;
        } else {
            why = Some("the new server did not come up".into());
        }
    }
    let why = why.unwrap_or_default();
    done(true);
    if let Some(mut child) = next {
        let _ = child.kill();
        let _ = child.wait();
    }
    // Its server ends with it. One that stayed would hold the port.
    server.stop();
    crate::server::running(&own).into_iter().filter(|id| *id != std::process::id()).for_each(end);
    shared.step_aside(false);
    let mut back = Ok(());
    if new_server.is_some_and(|p| same(p, &exe)) {
        back = put_back(&exe_before, &exe);
    }
    if new_app.is_some_and(|p| same(p, &own)) {
        back = back.and(put_back(&own_before, &own));
    }
    if new_pages.is_some() && dist_before.exists() {
        back = back.and(copy_pages(&dist_before, &dist));
    }
    back = back.and(bring_back(root, &new_rest, &rest_before));
    if let Err(e) = back.and_then(|()| server.start()) {
        return Outcome::Down(format!("{why}, and the version before it could not be put back: {e}"));
    }
    if server.up() { Outcome::RolledBack(why) } else { Outcome::Down(format!("{why}, and the version before it did not start")) }
}
/// Everything else that should be of the same version, and the build that
/// Start.ps1 would run.
fn catch_up(shared: &Shared, server: &Server, build: &Build) {
    let _ = swap_in(&server.exe, &shared.root.join(r".local\dogleg.exe"));
    let _ = fs::remove_file(shared.root.join(r".local\pending-lan.sha256"));
    #[cfg(feature = "owner")]
    if let Some(commit) = &build.version {
        crate::source::catch_up(shared, &server.job, commit);
    }
    #[cfg(not(feature = "owner"))]
    let _ = build;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_become_equal() {
        let base = std::env::temp_dir().join(format!("dogleg-app-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        for (file, text) in [("a/index.html", "new"), ("a/assets/2.js", "2"), ("a/same.js", "s"), ("b/index.html", "old"), ("b/assets/1.js", "1"), ("b/same.js", "s")] {
            let file = base.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        assert!(!same_pages(&a, &b));
        copy_pages(&a, &b).unwrap();
        assert!(same_pages(&a, &b));
        assert!(!b.join("assets/1.js").exists());
        // A program is put in place, and back.
        let (now, before) = (base.join("x.exe"), base.join("x.previous.exe"));
        fs::write(&now, "one").unwrap();
        fs::write(base.join("two"), "two").unwrap();
        replace(&base.join("two"), &now, &before).unwrap();
        assert_eq!((fs::read(&now).unwrap(), fs::read(&before).unwrap()), (b"two".to_vec(), b"one".to_vec()));
        put_back(&before, &now).unwrap();
        assert_eq!(fs::read(&now).unwrap(), b"one");
        // The other files: one changed, one new, and back.
        let (root, before) = (base.join("root"), base.join("before"));
        fs::create_dir_all(root.join("scripts")).unwrap();
        fs::write(root.join("scripts/one.ps1"), "old").unwrap();
        fs::create_dir_all(base.join("new/scripts")).unwrap();
        for f in ["scripts/one.ps1", "scripts/two.ps1"] {
            fs::write(base.join("new").join(f), "new").unwrap();
        }
        let dir = base.join("new");
        let list = [(dir.as_path(), Path::new("scripts/one.ps1")), (dir.as_path(), Path::new("scripts/two.ps1"))];
        set_aside(&root, &list, &before).unwrap();
        copy_rest(&root, &list).unwrap();
        assert_eq!(fs::read(root.join("scripts/two.ps1")).unwrap(), b"new");
        bring_back(&root, &list, &before).unwrap();
        assert_eq!(fs::read(root.join("scripts/one.ps1")).unwrap(), b"old");
        assert!(!root.join("scripts/two.ps1").exists());
        fs::remove_dir_all(base).unwrap();
    }
}
