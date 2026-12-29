//! How much memory the game takes and how much the PC has left. It asks Windows
//! for the same counters Task Manager shows. The game's memory is never read.
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::collections::VecDeque;

const MB: u64 = 1 << 20;
/// How long the page's curve reaches back, and how far apart its points are.
const POINTS: usize = 240;
const STEP: i64 = 30_000;
/// Growth is judged over this long, so loading a place does not count as a leak.
const SPAN: i64 = 10 * 60_000;
/// Warn when the memory would be gone this soon, in minutes.
const SOON: f64 = 15.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// What the game holds in RAM and in all, in MB. Nothing when it is closed
    /// or Windows does not say.
    pub ram: Option<u64>,
    pub all: Option<u64>,
    pub running: bool,
    pub free: u64,
    pub total: u64,
    /// What Windows can still promise to programs, RAM and page file together.
    pub spare: u64,
}
#[derive(Default)]
struct Inner {
    now: Option<Look>,
    past: VecDeque<(i64, u64, u64)>,
    level: u8,
}
#[derive(Default)]
pub struct Memory {
    inner: Mutex<Inner>,
}
/// Minutes until the RAM is gone, at the pace the free part shrank.
fn left(past: &VecDeque<(i64, u64, u64)>, at: i64, free: u64) -> Option<f64> {
    let old = past.iter().find(|p| at - p.0 <= SPAN)?;
    let minutes = (at - old.0) as f64 / 60_000.;
    let lost = old.2 as f64 - free as f64;
    (minutes >= 8. && lost > 100. * minutes).then(|| free as f64 / (lost / minutes))
}
/// 0 is fine, 1 a warning, 2 urgent. `was` keeps a warning from flickering.
fn level(l: &Look, left: Option<f64>, was: u8) -> u8 {
    if !l.running || l.total == 0 {
        return 0;
    }
    let ease = |n: u8| if was >= n { 1.25 } else { 1. };
    let share = l.free as f64 / l.total as f64;
    let spare = l.spare as f64;
    if share < 0.05 * ease(2) || spare < 3072. * ease(2) {
        2
    } else if share < 0.1 * ease(1)
        || spare < 6144. * ease(1)
        || share < 0.3 && left.is_some_and(|m| m < SOON * ease(1))
    {
        1
    } else {
        0
    }
}
impl Memory {
    pub fn note(&self, l: Look, at: i64) {
        let inner = &mut *self.inner.lock().unwrap();
        if !l.running {
            inner.past.clear();
        } else if inner.past.back().is_none_or(|p| at - p.0 >= STEP) {
            inner.past.push_back((at, l.ram.unwrap_or(0), l.free));
            if inner.past.len() > POINTS {
                inner.past.pop_front();
            }
        }
        inner.level = level(&l, left(&inner.past, at, l.free), inner.level);
        inner.now = Some(l);
    }
    /// The game's use and the free RAM, for a crash that may follow.
    pub fn brief(&self) -> Option<(Option<u64>, u64)> {
        let l = self.inner.lock().unwrap().now?;
        l.running.then_some((l.ram, l.free))
    }
    /// What every display gets: a warning, or nothing.
    pub fn warning(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        match (inner.level, inner.now) {
            (1.., Some(l)) => json!({"level":inner.level,"free":l.free,"total":l.total,
                "game":l.ram,"used":100 - l.free * 100 / l.total.max(1)}),
            _ => Value::Null,
        }
    }
    pub fn view(&self, at: i64) -> Value {
        let inner = self.inner.lock().unwrap();
        let Some(l) = inner.now else {
            return Value::Null;
        };
        json!({"running":l.running,"game":l.ram,"all":l.all,"free":l.free,"total":l.total,
            "spare":l.spare,"level":inner.level,
            "left":left(&inner.past, at, l.free).map(f64::round),
            "past":inner.past.iter().map(|p| json!([p.0, p.1, p.2])).collect::<Vec<_>>()})
    }
    pub fn sample(at: i64) -> Self {
        let memory = Self::default();
        for n in 0..60 {
            let ram = 17_000 + n * 180;
            memory.note(
                Look {
                    ram: Some(ram),
                    all: Some(ram + 11_000),
                    running: true,
                    free: 42_000 - n * 180,
                    total: 65_457,
                    spare: 137_775,
                },
                at - (60 - n as i64) * STEP,
            );
        }
        memory
    }
}
/// The process id of the running game.
pub fn game() -> Option<u32> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::*,
    };
    // SAFETY: a snapshot handle that is closed again, and one entry whose size
    // field is set as Windows asks.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more && found.is_none() {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&entry.szExeFile[..end])
                .eq_ignore_ascii_case("StarCitizen.exe")
            {
                found = Some(entry.th32ProcessID);
            }
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
        found
    }
}
pub fn look() -> Look {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };
    let mut out = Look::default();
    // SAFETY: structures with their size set, and a handle that may only ask
    // for counters and is closed again.
    unsafe {
        let mut s: MEMORYSTATUSEX = std::mem::zeroed();
        s.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut s) != 0 {
            out.free = s.ullAvailPhys / MB;
            out.total = s.ullTotalPhys / MB;
            out.spare = s.ullAvailPageFile / MB;
        }
        let Some(id) = game() else { return out };
        out.running = true;
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return out;
        }
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(process, &mut c, c.cb) != 0 {
            out.ram = Some(c.WorkingSetSize as u64 / MB);
            out.all = Some(c.PagefileUsage as u64 / MB);
        }
        CloseHandle(process);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(free: u64) -> Look {
        Look {
            ram: Some(28_000),
            all: Some(40_000),
            running: true,
            free,
            total: 65_457,
            spare: 137_775,
        }
    }
    #[test]
    fn warns_before_it_runs_out() {
        // The figures of the crash on 23 Dec 2026: memory was not the cause.
        assert_eq!(level(&at(19_032), None, 0), 0);
        assert_eq!(level(&at(6_000), None, 0), 1);
        assert_eq!(level(&at(3_000), None, 0), 2);
        // It eases off only once there is room again.
        assert_eq!(level(&at(7_000), None, 0), 0);
        assert_eq!(level(&at(7_000), None, 1), 1);
        assert_eq!(
            level(
                &Look {
                    spare: 5_000,
                    ..at(30_000)
                },
                None,
                0
            ),
            1
        );
        assert_eq!(
            level(
                &Look {
                    running: false,
                    ..at(3_000)
                },
                None,
                0
            ),
            0
        );
    }
    #[test]
    fn sees_a_leak() {
        let m = Memory::default();
        // Two gigabytes gone each minute, from 30.
        for n in 0..=20 {
            m.note(at(30_000 - n * 1000), n as i64 * STEP);
            assert_eq!(m.warning().is_null(), n < 16, "{n}");
        }
        assert_eq!(m.view(20 * STEP)["left"], 5.);
        m.note(
            Look {
                running: false,
                ..at(10_000)
            },
            21 * STEP,
        );
        assert!(m.warning().is_null() && m.view(0)["past"] == json!([]));
    }
    #[test]
    fn asks_windows() {
        let l = look();
        assert!(l.total > 0 && l.free > 0 && l.free <= l.total && l.spare > 0);
    }
}
