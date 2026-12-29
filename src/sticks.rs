//! Which sticks this PC has and what is pressed on them, for the Bindings view.
//! Only game controllers are opened, for reading, beside the game. The reader
//! starts when the view asks and stops a few seconds after it stops asking.
//! Keyboards and mice are never read here.
use crate::{App, control::Access};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::keep::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};

/// The reader ends when nobody has asked for this long.
const IDLE: Duration = Duration::from_secs(6);
/// An axis counts as moved after this share of its travel.
const TRAVEL: f32 = 0.35;

#[derive(Clone, Serialize)]
struct Stick {
    /// "vendor:product", as in the game's own device entry.
    hid: String,
    name: String,
}
#[derive(Clone, Serialize)]
struct Press {
    seq: u64,
    hid: String,
    input: String,
}
#[derive(Default)]
struct Shared {
    running: bool,
    asked: Option<Instant>,
    seq: u64,
    sticks: Vec<Stick>,
    down: BTreeMap<String, BTreeSet<String>>,
    presses: Vec<Press>,
}
#[derive(Clone, Default)]
pub struct Sticks(Arc<Mutex<Shared>>);

/// What one stick reported last, to tell a new press from a held button.
#[derive(Default)]
struct Watch {
    /// Buttons and hats per report, as a stick may split them over several.
    held: BTreeMap<u8, BTreeSet<String>>,
    rest: BTreeMap<String, f32>,
}
impl Watch {
    /// The inputs this report newly pressed or moved.
    fn update(
        &mut self,
        report: u8,
        held: Option<BTreeSet<String>>,
        axes: Vec<(String, f32)>,
    ) -> Vec<String> {
        let mut new = vec![];
        if let Some(now) = held {
            // A button held before the reader started is no press.
            if let Some(before) = self.held.get(&report) {
                new.extend(now.difference(before).cloned());
            }
            self.held.insert(report, now);
        }
        for (name, at) in axes {
            match self.rest.get_mut(&name) {
                Some(rest) if (at - *rest).abs() >= TRAVEL => {
                    *rest = at;
                    new.push(name);
                }
                Some(_) => {}
                None => {
                    self.rest.insert(name, at);
                }
            }
        }
        new
    }
    fn down(&self) -> BTreeSet<String> {
        self.held.values().flatten().cloned().collect()
    }
}
/// Where a hat points, in the game's words. A diagonal has no name there.
fn hat(value: i64, min: i64, max: i64) -> Option<&'static str> {
    let step = value.checked_sub(min).filter(|v| *v >= 0 && value <= max)?;
    let eight = if max - min == 3 { step * 2 } else { step };
    match eight {
        0 => Some("up"),
        2 => Some("right"),
        4 => Some("down"),
        6 => Some("left"),
        _ => None,
    }
}
/// Bring a raw field to its signed value and give its limits.
fn scaled(raw: u32, bits: u16, min: i32, max: i32) -> (i64, i64, i64) {
    let bits = u32::from(bits.clamp(1, 32));
    let full = (1i64 << bits) - 1;
    // Some sticks declare 0 to 65535 in 16 bits, which reads as a maximum of -1.
    let (low, high) = if max <= min { (0, full) } else { (min.into(), max.into()) };
    let mut value = i64::from(raw) & full;
    if low < 0 && value > full / 2 {
        value -= full + 1;
    }
    (value, low, high)
}
fn axis(usage: u16) -> Option<&'static str> {
    Some(match usage {
        0x30 => "x",
        0x31 => "y",
        0x32 => "z",
        0x33 => "rotx",
        0x34 => "roty",
        0x35 => "rotz",
        0x36 => "slider1",
        0x37 => "slider2",
        _ => return None,
    })
}

#[derive(Deserialize)]
pub struct Ask {
    #[serde(default)]
    after: u64,
}
pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(ask): Query<Ask>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if app.feed.simulated {
        return Ok(Json(json!({
            "seq":0,"sticks":[{"hid":"231d:3201","name":"Sample stick"}],"down":{},"presses":[]
        })));
    }
    let sticks = app.sticks.clone();
    let mut state = sticks.0.lock().unwrap();
    state.asked = Some(Instant::now());
    if !state.running {
        state.running = true;
        let shared = sticks.clone();
        std::thread::spawn(move || {
            // Clears the flag even if the reader fails, so the next ask restarts it.
            struct Done(Sticks);
            impl Drop for Done {
                fn drop(&mut self) {
                    let mut s = self.0.0.lock().unwrap();
                    s.running = false;
                    s.sticks.clear();
                    s.down.clear();
                }
            }
            let done = Done(shared);
            #[cfg(windows)]
            windows::run(&done.0);
        });
    }
    let presses: Vec<_> = state.presses.iter().filter(|p| p.seq > ask.after).collect();
    Ok(Json(json!({
        "seq":state.seq,"sticks":state.sticks,"down":state.down,"presses":presses
    })))
}
impl Sticks {
    fn wanted(&self) -> bool {
        self.0.lock().unwrap().asked.is_some_and(|t| t.elapsed() < IDLE)
    }
    fn record(&self, hid: &str, new: Vec<String>, down: BTreeSet<String>) {
        let mut s = self.0.lock().unwrap();
        for input in new {
            s.seq += 1;
            let seq = s.seq;
            s.presses.push(Press {
                seq,
                hid: hid.into(),
                input,
            });
        }
        let extra = s.presses.len().saturating_sub(40);
        s.presses.drain(..extra);
        s.down.insert(hid.into(), down);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
                CM_Get_Device_Interface_ListW, CR_SUCCESS,
            },
            HumanInterfaceDevice::*,
        },
        Foundation::{
            CloseHandle, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, GENERIC_READ, GetLastError, HANDLE,
            INVALID_HANDLE_VALUE,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            ReadFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::CreateEventW,
        },
    };

    /// The paths of every present HID device.
    fn paths() -> Vec<Vec<u16>> {
        unsafe {
            let mut class = std::mem::zeroed();
            HidD_GetHidGuid(&mut class);
            let mut len = 0u32;
            let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
            if CM_Get_Device_Interface_List_SizeW(&mut len, &class, null(), flags) != CR_SUCCESS {
                return vec![];
            }
            let mut list = vec![0u16; len as usize];
            if CM_Get_Device_Interface_ListW(&class, null(), list.as_mut_ptr(), len, flags)
                != CR_SUCCESS
            {
                return vec![];
            }
            list.split(|c| *c == 0)
                .filter(|p| !p.is_empty())
                .map(|p| p.iter().copied().chain([0]).collect())
                .collect()
        }
    }
    struct Field {
        usage: u16,
        link: u16,
        bits: u16,
        min: i32,
        max: i32,
        /// Counts from 1 for hats.
        hat: u8,
    }
    struct Device {
        path: Vec<u16>,
        file: HANDLE,
        event: HANDLE,
        data: PHIDP_PREPARSED_DATA,
        fields: Vec<Field>,
        hid: String,
        name: String,
        // Both are written by Windows while a read is pending, so they stay
        // boxed and are freed only after the read has ended.
        pending: bool,
        over: Box<OVERLAPPED>,
        report: Box<[u8]>,
        watch: Watch,
    }
    impl Device {
        /// None for anything that is not a stick. Opened without any access
        /// first, so other devices are never opened for reading.
        fn open(path: Vec<u16>) -> Option<Self> {
            unsafe {
                let open = |access, flags| {
                    CreateFileW(
                        path.as_ptr(),
                        access,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        null(),
                        OPEN_EXISTING,
                        flags,
                        null_mut(),
                    )
                };
                let peek = open(0, 0);
                if peek == INVALID_HANDLE_VALUE {
                    return None;
                }
                let mut data: PHIDP_PREPARSED_DATA = 0;
                let mut ids = HIDD_ATTRIBUTES {
                    Size: size_of::<HIDD_ATTRIBUTES>() as u32,
                    ..Default::default()
                };
                let mut caps: HIDP_CAPS = std::mem::zeroed();
                let mut name = [0u16; 126];
                let known = HidD_GetAttributes(peek, &mut ids)
                    && HidD_GetPreparsedData(peek, &mut data)
                    && HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
                HidD_GetProductString(peek, name.as_mut_ptr().cast(), size_of_val(&name) as u32);
                CloseHandle(peek);
                let drop_data = || {
                    if data != 0 {
                        HidD_FreePreparsedData(data);
                    }
                };
                // Generic desktop page, joystick only. A gamepad has its own column.
                if !known || caps.UsagePage != 1 || caps.Usage != 4 {
                    drop_data();
                    return None;
                }
                let mut count = caps.NumberInputValueCaps;
                let mut values = vec![HIDP_VALUE_CAPS::default(); count as usize];
                if count > 0
                    && HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut count, data)
                        != HIDP_STATUS_SUCCESS
                {
                    count = 0;
                }
                values.truncate(count as usize);
                let (mut fields, mut hats) = (vec![], 0u8);
                for v in values.iter().filter(|v| v.UsagePage == 1) {
                    let (first, last) = if v.IsRange {
                        (v.Anonymous.Range.UsageMin, v.Anonymous.Range.UsageMax)
                    } else {
                        (v.Anonymous.NotRange.Usage, v.Anonymous.NotRange.Usage)
                    };
                    for usage in first..=last.min(first.saturating_add(16)) {
                        if usage == 0x39 {
                            hats += 1;
                        } else if axis(usage).is_none() {
                            continue;
                        }
                        fields.push(Field {
                            usage,
                            link: v.LinkCollection,
                            bits: v.BitSize,
                            min: v.LogicalMin,
                            max: v.LogicalMax,
                            hat: if usage == 0x39 { hats } else { 0 },
                        });
                    }
                }
                let file = open(GENERIC_READ, FILE_FLAG_OVERLAPPED);
                if file == INVALID_HANDLE_VALUE {
                    drop_data();
                    return None;
                }
                let event = CreateEventW(null(), 1, 0, null());
                if event.is_null() {
                    CloseHandle(file);
                    drop_data();
                    return None;
                }
                let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                let name = String::from_utf16_lossy(&name[..end]).trim().to_owned();
                Some(Self {
                    file,
                    event,
                    data,
                    fields,
                    hid: format!("{:04x}:{:04x}", ids.VendorID, ids.ProductID),
                    name: if name.is_empty() { "Joystick".into() } else { name },
                    pending: false,
                    over: Box::new(std::mem::zeroed()),
                    report: vec![0; caps.InputReportByteLength.max(1) as usize].into(),
                    watch: Watch::default(),
                    path,
                })
            }
        }
        /// Take the reports that have arrived. False once the stick is gone.
        fn drain(&mut self, sticks: &Sticks) -> bool {
            for _ in 0..64 {
                unsafe {
                    if !self.pending {
                        *self.over = std::mem::zeroed();
                        self.over.hEvent = self.event;
                        let started = ReadFile(
                            self.file,
                            self.report.as_mut_ptr(),
                            self.report.len() as u32,
                            null_mut(),
                            &mut *self.over,
                        );
                        if started == 0 && GetLastError() != ERROR_IO_PENDING {
                            return false;
                        }
                        self.pending = true;
                    }
                    let mut got = 0u32;
                    if GetOverlappedResult(self.file, &*self.over, &mut got, 0) == 0 {
                        if GetLastError() == ERROR_IO_INCOMPLETE {
                            return true;
                        }
                        self.pending = false;
                        return false;
                    }
                    self.pending = false;
                    if got > 0 {
                        self.decode(sticks);
                    }
                }
            }
            true
        }
        fn decode(&mut self, sticks: &Sticks) {
            let len = self.report.len() as u32;
            let mut list = [0u16; 160];
            let mut count = list.len() as u32;
            let buttons = unsafe {
                HidP_GetUsages(
                    HidP_Input,
                    9,
                    0,
                    list.as_mut_ptr(),
                    &mut count,
                    self.data,
                    self.report.as_mut_ptr(),
                    len,
                )
            } == HIDP_STATUS_SUCCESS;
            let mut held = BTreeSet::new();
            if buttons {
                held.extend(list[..count as usize].iter().map(|n| format!("button{n}")));
            }
            let (mut axes, mut hats) = (vec![], false);
            for f in &self.fields {
                let mut raw = 0u32;
                let ok = unsafe {
                    HidP_GetUsageValue(
                        HidP_Input,
                        1,
                        f.link,
                        f.usage,
                        &mut raw,
                        self.data,
                        self.report.as_ptr(),
                        len,
                    )
                } == HIDP_STATUS_SUCCESS;
                if !ok {
                    continue;
                }
                let (value, low, high) = scaled(raw, f.bits, f.min, f.max);
                if f.hat > 0 {
                    hats = true;
                    if let Some(way) = hat(value, low, high) {
                        held.insert(format!("hat{}_{way}", f.hat));
                    }
                } else if let Some(name) = axis(f.usage) {
                    axes.push((name.into(), (value - low) as f32 / (high - low).max(1) as f32));
                }
            }
            let held = (buttons || hats).then_some(held);
            let new = self.watch.update(self.report[0], held, axes);
            sticks.record(&self.hid, new, self.watch.down());
        }
    }
    impl Drop for Device {
        fn drop(&mut self) {
            unsafe {
                if self.pending {
                    let mut got = 0;
                    CancelIoEx(self.file, &*self.over);
                    GetOverlappedResult(self.file, &*self.over, &mut got, 1);
                }
                CloseHandle(self.file);
                CloseHandle(self.event);
                HidD_FreePreparsedData(self.data);
            }
        }
    }
    pub fn run(sticks: &Sticks) {
        let mut devices: Vec<Device> = vec![];
        let mut others: BTreeSet<Vec<u16>> = BTreeSet::new();
        let mut scanned: Option<Instant> = None;
        while sticks.wanted() {
            if scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                scanned = Some(Instant::now());
                let present = paths();
                devices.retain(|d| present.contains(&d.path));
                others.retain(|p| present.contains(p));
                for path in present {
                    if others.contains(&path) || devices.iter().any(|d| d.path == path) {
                        continue;
                    }
                    match Device::open(path.clone()) {
                        Some(device) => devices.push(device),
                        None => {
                            others.insert(path);
                        }
                    }
                }
                let list = devices
                    .iter()
                    .map(|d| Stick {
                        hid: d.hid.clone(),
                        name: d.name.clone(),
                    })
                    .collect();
                let mut s = sticks.0.lock().unwrap();
                s.sticks = list;
                s.down.retain(|hid, _| devices.iter().any(|d| d.hid == *hid));
            }
            devices.retain_mut(|d| d.drain(sticks));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    /// `cargo test -- --ignored sticks_here --nocapture` lists this PC's sticks.
    #[test]
    #[ignore = "Lists the sticks on this PC"]
    fn sticks_here() {
        let sticks = Sticks::default();
        for mut d in paths().into_iter().filter_map(Device::open) {
            let until = Instant::now() + Duration::from_millis(400);
            while Instant::now() < until && d.drain(&sticks) {
                std::thread::sleep(Duration::from_millis(8));
            }
            let hats = d.fields.iter().filter(|f| f.hat > 0).count();
            println!(
                "{} {} · {} axes · {hats} hats · resting {:?} · held {:?}",
                d.hid,
                d.name,
                d.fields.len() - hats,
                d.watch.rest,
                d.watch.down()
            );
        }
    }
}

#[test]
fn presses_and_axes() {
    let set = |v: &[&str]| Some(v.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>());
    let mut w = Watch::default();
    // A switch that rests in the on position is no press.
    assert!(w.update(1, set(&["button9"]), vec![("x".into(), 0.5)]).is_empty());
    assert_eq!(w.update(1, set(&["button9", "button3"]), vec![]), ["button3"]);
    assert!(w.update(1, set(&["button3"]), vec![("x".into(), 0.6)]).is_empty());
    assert_eq!(w.update(1, None, vec![("x".into(), 0.95)]), ["x"]);
    // A second report without buttons leaves the held ones alone.
    assert_eq!(w.down().len(), 1);
}
#[test]
fn raw_values() {
    assert_eq!(hat(0, 0, 7), Some("up"));
    assert_eq!(hat(3, 1, 8), Some("right"));
    assert_eq!(hat(3, 0, 3), Some("left"));
    assert_eq!(hat(1, 0, 7), None);
    assert_eq!(hat(8, 0, 7), None);
    assert_eq!(hat(0, 1, 8), None);
    assert_eq!(scaled(65535, 16, 0, -1), (65535, 0, 65535));
    assert_eq!(scaled(0xff, 8, -127, 127), (-1, -127, 127));
}
