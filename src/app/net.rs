//! The address of this PC on the home network. A router may give it another
//! one after a restart, and the server listens on one address only. So the app
//! looks whether the PC still has it, and moves the server when it does not.
use crate::{Shared, private, update};
use serde_json::{Value, json};
use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::{AF_INET, IpDadStatePreferred, SOCKADDR_IN},
};

/// How often it looks. One look takes well under a millisecond.
const LOOK: Duration = Duration::from_secs(2);
/// How long a new address has to stay before the server moves to it.
const SOON: Duration = Duration::from_secs(5);
/// The same on another adapter: after a start of Windows the usual one may
/// only be late, and another network is not to take its place for that.
const LATER: Duration = Duration::from_secs(60);
/// How long until a network that is not Private is looked at again.
const AGAIN: Duration = Duration::from_secs(10);

/// An address this PC has now.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub ip: Ipv4Addr,
    /// What Windows calls the adapter: for good, and for people.
    pub adapter: String,
    pub name: String,
    /// A network card or Wi-Fi with a router behind it. Networks of virtual
    /// machines have none.
    pub home: bool,
}
/// The private addresses in use. Those of a pulled cable are left out.
pub fn places() -> Vec<Place> {
    let mut out = vec![];
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    for _ in 0..3 {
        // Numbers of eight bytes, so that the structures in it lie right.
        let mut room = vec![0u64; size as usize / 8 + 1];
        // SAFETY: Windows is told no more than the size of the room. The list
        // and its texts lie in the room, which outlives every use of them.
        unsafe {
            let first = room.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            match GetAdaptersAddresses(AF_INET as u32, flags, null(), first, &mut size) {
                0 => {}
                // The list has grown. The size it needs is in `size`.
                111 => continue,
                _ => break,
            }
            let mut next = first;
            while let Some(card) = next.as_ref() {
                next = card.Next;
                if card.OperStatus != IfOperStatusUp {
                    continue;
                }
                let adapter = std::ffi::CStr::from_ptr(card.AdapterName.cast()).to_string_lossy().into_owned();
                let mut name = vec![];
                while !card.FriendlyName.is_null() && *card.FriendlyName.add(name.len()) != 0 {
                    name.push(*card.FriendlyName.add(name.len()));
                }
                let home = matches!(card.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211) && !card.FirstGatewayAddress.is_null();
                let mut one = card.FirstUnicastAddress;
                while let Some(at) = one.as_ref() {
                    one = at.Next;
                    // One that is still being checked for a twin cannot be used yet.
                    if at.DadState != IpDadStatePreferred || at.Address.lpSockaddr.is_null() || (*at.Address.lpSockaddr).sa_family != AF_INET {
                        continue;
                    }
                    let ip = Ipv4Addr::from(u32::from_be((*at.Address.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr));
                    if ip.is_private() {
                        out.push(Place { ip, adapter: adapter.clone(), name: String::from_utf16_lossy(&name), home });
                    }
                }
            }
        }
        break;
    }
    out
}

#[derive(Debug, PartialEq)]
enum Next {
    /// The PC still has the address.
    Stay,
    /// There is no network that could take its place.
    Wait,
    /// More than one could. A person has to say which.
    Ask,
    Move(Ipv4Addr, Duration),
}
/// What to do about the address `now`, last seen on this adapter.
fn choose(now: Ipv4Addr, adapter: Option<&str>, list: &[Place]) -> Next {
    if list.iter().any(|p| p.ip == now) {
        return Next::Stay;
    }
    let near = |p: &&Place| p.ip.octets()[..3] == now.octets()[..3];
    let same: Vec<&Place> = list.iter().filter(|p| Some(p.adapter.as_str()) == adapter).collect();
    if let Some(p) = same.iter().copied().find(near).or(same.first().copied()) {
        return Next::Move(p.ip, SOON);
    }
    let homes: Vec<&Place> = list.iter().filter(|p| p.home).collect();
    let close: Vec<&Place> = homes.iter().copied().filter(near).collect();
    match (close.as_slice(), homes.as_slice()) {
        ([p], _) | (_, [p]) => Next::Move(p.ip, LATER),
        (_, []) => Next::Wait,
        _ => Next::Ask,
    }
}

/// The settings with another address, and everything else as it was typed.
fn moved(text: &str, from: Ipv4Addr, to: Ipv4Addr) -> Option<String> {
    let mut want: Value = serde_json::from_str(text).ok()?;
    want["bind"] = json!(to.to_string());
    let (old, new) = (format!("\"{from}\""), format!("\"{to}\""));
    let edited = text.match_indices(&old).map(|(at, _)| format!("{}{new}{}", &text[..at], &text[at + old.len()..]));
    edited.into_iter().find(|t| serde_json::from_str::<Value>(t).is_ok_and(|v| v == want))
}
fn save(root: &Path, from: Ipv4Addr, to: Ipv4Addr) -> std::io::Result<()> {
    let file = root.join("config.local.json");
    let text = moved(&fs::read_to_string(&file)?, from, to).ok_or_else(|| std::io::Error::other("it does not name the address"))?;
    // Beside it first, so the settings are never half written.
    let fresh = root.join(r".local\app\config.new");
    fs::write(&fresh, text)?;
    fs::rename(fresh, file)
}

pub struct Watch {
    /// Why the server cannot be reached at its address, while that is so.
    pub gone: Option<String>,
    looked: Option<Instant>,
    /// The address that could take over, and since when it is there.
    next: Option<(Ipv4Addr, Instant)>,
    /// Not before this, after a network that would not do.
    hold: Option<Instant>,
    /// Why the last address would not do, for the menu.
    refused: Option<(String, Instant)>,
    /// Said once, not every time it is tried.
    told: bool,
}
impl Watch {
    pub fn new() -> Self {
        Self { gone: None, looked: None, next: None, hold: None, refused: None, told: false }
    }
    /// Shown for a minute: a refusal while the server runs on elsewhere.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_ref().filter(|(_, t)| t.elapsed() < LATER).map(|(why, _)| why.as_str())
    }
    /// The address to move to, once that is settled and saved.
    pub fn look(&mut self, shared: &Shared, at: SocketAddr) -> Option<SocketAddr> {
        let IpAddr::V4(now) = at.ip() else { return None };
        let picked = shared.pick.lock().unwrap().take();
        // With 127.0.0.1 only this PC opens the pages. That never changes by
        // itself, only when somebody picks a network.
        if now.is_loopback() && picked.is_none() {
            return None;
        }
        if picked.is_none() && self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return None;
        }
        self.looked = Some(Instant::now());
        let list = places();
        let known = update::state(shared)["adapter"].as_str().map(str::to_owned);
        let to = match picked {
            Some(ip) if ip == now => return None,
            Some(ip) => ip,
            None => match choose(now, known.as_deref(), &list) {
                Next::Stay => {
                    (self.gone, self.next, self.hold) = (None, None, None);
                    self.told = false;
                    if let Some(p) = list.iter().find(|p| p.ip == now && Some(&p.adapter) != known.as_ref()) {
                        update::keep(shared, "adapter", json!(p.adapter));
                    }
                    return None;
                }
                Next::Wait => {
                    (self.gone, self.next) = (Some("Waiting for the network".into()), None);
                    return None;
                }
                Next::Ask => {
                    let why = format!("{now} is gone. Pick another under Network address");
                    if self.gone.as_ref() != Some(&why) {
                        shared.tell("This PC has a new address", "Dogleg cannot tell which network to use. Click here and pick one under Network address.", false);
                    }
                    (self.gone, self.next) = (Some(why), None);
                    return None;
                }
                Next::Move(ip, patience) => {
                    if self.next.is_none_or(|(before, _)| before != ip) {
                        (self.next, self.hold) = (Some((ip, Instant::now())), None);
                    }
                    if self.hold.is_some_and(|t| t > Instant::now()) {
                        return None;
                    }
                    if self.next.is_some_and(|(_, since)| since.elapsed() < patience) {
                        self.gone = Some(format!("This PC has a new address. Moving to {ip} soon"));
                        return None;
                    }
                    ip
                }
            },
        };
        let to_at = SocketAddr::from((to, at.port()));
        let good = private(&to_at).map_err(str::to_owned);
        if let Err(why) = good.and_then(|()| save(&shared.root, now, to).map_err(|e| format!("config.local.json could not be changed: {e}"))) {
            let why = format!("{to}: {why}");
            // Windows may need a moment to know a network again, so by itself
            // only the second refusal in a row is worth a word.
            let again = self.refused.as_ref().is_some_and(|(before, _)| *before == why);
            if picked.is_some() || (again && !self.told) {
                let hint = if why.ends_with(crate::PUBLIC) { ". If this is your home network, click here, open its properties and choose Private network." } else { "" };
                shared.tell("Dogleg cannot use this address", &format!("{why}{hint}"), false);
                self.told = true;
            }
            if !now.is_loopback() && !list.iter().any(|p| p.ip == now) {
                self.gone = Some(why.clone());
            }
            self.refused = Some((why, Instant::now()));
            self.hold = Some(Instant::now() + AGAIN);
            return None;
        }
        if let Some(p) = list.iter().find(|p| p.ip == to) {
            update::keep(shared, "adapter", json!(p.adapter));
        }
        *self = Self::new();
        shared.moved(to_at);
        Some(to_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(ip: [u8; 4], adapter: &str, home: bool) -> Place {
        Place { ip: ip.into(), adapter: adapter.into(), name: adapter.into(), home }
    }
    #[test]
    fn a_new_address_is_followed_only_where_it_is_clear() {
        let now = Ipv4Addr::new(10, 0, 0, 5);
        let (card, wifi, machines) = (place([10, 0, 0, 9], "card", true), place([10, 0, 0, 7], "wifi", true), place([172, 20, 0, 1], "machines", false));
        // Still there, whatever else is.
        assert_eq!(choose(now, None, &[card.clone(), place([10, 0, 0, 5], "x", false)]), Next::Stay);
        // The router gave the same adapter another one.
        assert_eq!(choose(now, Some("card"), &[machines.clone(), wifi.clone(), card.clone()]), Next::Move(card.ip, SOON));
        // The first start after this was built knows no adapter yet.
        assert_eq!(choose(now, None, &[machines.clone(), card.clone()]), Next::Move(card.ip, LATER));
        // The usual adapter is not up: the other one has to wait for it.
        assert_eq!(choose(now, Some("card"), &[machines.clone(), wifi.clone()]), Next::Move(wifi.ip, LATER));
        // Never a network of virtual machines, and no guess between two.
        assert_eq!(choose(now, Some("card"), &[machines.clone()]), Next::Wait);
        assert_eq!(choose(now, None, &[]), Next::Wait);
        assert_eq!(choose(now, None, &[card.clone(), wifi.clone()]), Next::Ask);
        // Of two, the one in the network it was in.
        let other = place([192, 168, 1, 4], "other", true);
        assert_eq!(choose(now, None, &[other.clone(), wifi.clone()]), Next::Move(wifi.ip, LATER));
        // Two addresses on the adapter: the one in the same network.
        assert_eq!(choose(now, Some("card"), &[place([192, 168, 1, 8], "card", true), card.clone()]), Next::Move(card.ip, SOON));
    }
    #[test]
    fn only_the_address_changes_in_the_settings() {
        let (from, to) = (Ipv4Addr::new(192, 0, 2, 5), Ipv4Addr::new(192, 0, 2, 59));
        let text = "{\r\n  \"note\": \"192.0.2.5\",\r\n  \"bind\" : \"192.0.2.5\", \"port\": 4173 }\r\n";
        assert_eq!(moved(text, from, to).unwrap(), text.replace("\"bind\" : \"192.0.2.5\"", "\"bind\" : \"192.0.2.59\""));
        assert_eq!(moved("{\"bind\":\"192.0.2.6\"}", from, to), None);
        assert_eq!(moved("not json", from, to), None);
    }
    #[test]
    fn this_pc_can_be_asked() {
        assert!(places().iter().all(|p| p.ip.is_private() && !p.adapter.is_empty()));
    }
}
