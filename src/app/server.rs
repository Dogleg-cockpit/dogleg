//! The server as a child without a window. It ends with the tray app, even
//! when that is killed, so it never holds the port on its own.
use crate::Shared;
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
};

pub const HIDDEN: u32 = 0x0800_0000;
/// The server, from the folder of Dogleg. The owner's lies where a firewall
/// rule names it.
pub const PROGRAM: &str = if cfg!(feature = "owner") { r".tools\verified\debug\dogleg.exe" } else { r".local\dogleg.exe" };
const MARK: &str = "@dogleg ";

/// Everything put in here ends when this program does.
pub struct Job(HANDLE);
// SAFETY: a job handle may be used from any thread. It is never closed by hand.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Job {
    pub fn new() -> Self {
        // SAFETY: a plain structure of the size Windows is told.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            Self(job)
        }
    }
    pub fn hold(&self, child: &Child) {
        // SAFETY: both handles are open.
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) };
    }
}
/// Adds to a log that keeps one older part of a megabyte.
pub fn log(file: &Path, line: &str) {
    if fs::metadata(file).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = fs::rename(file, file.with_extension("old.log"));
    }
    let now = time::OffsetDateTime::now_utc();
    if let Ok(mut out) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(out, "{} {:02}:{:02}:{:02}Z {line}", now.date(), now.hour(), now.minute(), now.second());
    }
}
/// Ids of the programs that run from this file.
pub fn running(exe: &Path) -> Vec<u32> {
    let mut out = vec![];
    // SAFETY: a snapshot and process handles that are closed again, and
    // buffers of the size Windows is told.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
            if !process.is_null() {
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0
                    && String::from_utf16_lossy(&path[..len as usize]).eq_ignore_ascii_case(&exe.to_string_lossy())
                {
                    out.push(entry.th32ProcessID);
                }
                CloseHandle(process);
            }
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
    }
    out
}
pub fn end(id: u32) {
    // SAFETY: a handle that may only end the process and wait for it.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, id);
        if !process.is_null() {
            TerminateProcess(process, 1);
            WaitForSingleObject(process, 30_000);
            CloseHandle(process);
        }
    }
}
pub struct Server {
    pub exe: PathBuf,
    pub at: SocketAddr,
    pub job: Arc<Job>,
    child: Option<Child>,
    shared: Arc<Shared>,
}
impl Server {
    pub fn new(shared: Arc<Shared>, at: SocketAddr, job: Arc<Job>) -> Self {
        let exe = shared.root.join(PROGRAM);
        Self { exe, at, job, child: None, shared }
    }
    pub fn start(&mut self) -> std::io::Result<()> {
        self.stop();
        let mut start = Command::new(&self.exe);
        // Diagnostics for the owner. Others have not asked for them.
        if cfg!(feature = "owner") {
            start.env("DOGLEG_CHECK", "1");
        }
        let mut child = start
            // Never without a mode of its own: the other mode has other pairings.
            .arg(if self.shared.simulator { "--mock" } else { "--live" })
            .current_dir(&self.shared.root)
            .env("DOGLEG_APP", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(HIDDEN)
            .spawn()?;
        self.job.hold(&child);
        let file = self.shared.dir().join("server.log");
        log(&file, "--- started");
        follow(child.stdout.take().unwrap(), self.shared.clone(), file.clone());
        follow(child.stderr.take().unwrap(), self.shared.clone(), file);
        self.child = Some(child);
        Ok(())
    }
    /// Also ends one that a console window started.
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        running(&self.exe).into_iter().for_each(end);
        let mut now = self.shared.now.lock().unwrap();
        now.codes = Value::Null;
        now.moment = None;
    }
    pub fn alive(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
    pub fn answers(&self) -> bool {
        TcpStream::connect_timeout(&self.at, Duration::from_millis(500)).is_ok()
    }
    /// Waits until it answers, and a little longer, for one that falls over at once.
    pub fn up(&mut self) -> bool {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(45) {
            if !self.alive() {
                return false;
            }
            if self.answers() {
                std::thread::sleep(Duration::from_secs(3));
                return self.alive() && self.answers();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}
fn follow(pipe: impl Read + Send + 'static, shared: Arc<Shared>, file: PathBuf) {
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end();
            let Some(message) = line.strip_prefix(MARK) else {
                log(&file, line);
                continue;
            };
            let Ok(mut message) = serde_json::from_str::<Value>(message) else { continue };
            let mut now = shared.now.lock().unwrap();
            if message["codes"].is_object() {
                now.codes = message["codes"].take();
                crate::pair::renew(crate::pair::Codes::new(&shared.url(), &now.codes, false));
            }
            if message["moment"].is_object() {
                now.moment = Some((Instant::now(), message["moment"].take()));
            }
        }
    });
}
