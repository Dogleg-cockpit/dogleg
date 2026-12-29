//! Whether Windows Firewall lets other devices reach the server, and the way
//! to let them in. Windows asks about each program file once. Whoever misses
//! that question sees pages that load forever on every other device, and
//! nothing on this PC says why.
use crate::{Shared, powershell, server};
use std::{
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

/// Time for Windows' own question, before the first look.
const FIRST: Duration = Duration::from_secs(20);
/// How often it looks again while the devices are kept out.
const AGAIN: Duration = Duration::from_secs(60);

/// Reads the rules and changes them. Setup uses the same file.
const SCRIPT: &str = include_str!("firewall.ps1");

const ALL: &str = "Windows Firewall blocks all incoming connections";

fn script(call: &str, vars: &[(&str, &str)]) -> Option<String> {
    powershell(&format!("$ErrorActionPreference = 'Stop'\n{SCRIPT}\n{call}"), vars)
}
fn exe(shared: &Shared) -> String {
    shared.root.join(server::PROGRAM).to_string_lossy().into_owned()
}
/// Why other devices are kept out, if they are. Without an answer from
/// Windows nothing is claimed.
fn look(shared: &Shared, at: SocketAddr) -> Option<&'static str> {
    let (ip, port, exe) = (at.ip().to_string(), at.port().to_string(), exe(shared));
    match script("Get-DoglegWall $env:DD_EXE $env:DD_IP $env:DD_PORT", &[("DD_IP", &ip), ("DD_PORT", &port), ("DD_EXE", &exe)]).as_deref() {
        Some("block") => Some("Windows Firewall blocks this Dogleg"),
        Some("none") => Some("Windows Firewall has no rule that lets devices in"),
        Some("all") => Some(ALL),
        _ => None,
    }
}
/// Windows asks for an administrator. Only a click leads here.
pub fn open(shared: &Arc<Shared>) {
    // No rule helps against that. It is a switch of Windows' own.
    if *shared.wall.lock().unwrap() == Some(ALL) {
        return crate::open("windowsdefender://network");
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        script("Request-DoglegWall $env:DD_EXE", &[("DD_EXE", &exe(&shared))]);
        shared.look.store(true, Ordering::Relaxed);
    });
}
/// Looks after each start of the server, and until the devices can come in.
pub fn follow(shared: Arc<Shared>) {
    let mut seen: Option<(SocketAddr, Instant)> = None;
    let mut next: Option<Instant> = None;
    let mut told = false;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let at = *shared.at.lock().unwrap();
        if at.ip().is_loopback() || !shared.now.lock().unwrap().codes.is_object() {
            (seen, next) = (None, None);
            *shared.wall.lock().unwrap() = None;
            continue;
        }
        if seen.is_none_or(|(before, _)| before != at) {
            seen = Some((at, Instant::now()));
            next = Some(Instant::now() + FIRST);
        }
        if !shared.look.swap(false, Ordering::Relaxed) && next.is_none_or(|t| t > Instant::now()) {
            continue;
        }
        let why = look(&shared, at);
        *shared.wall.lock().unwrap() = why;
        crate::pair::shut(why.is_some());
        next = why.map(|_| Instant::now() + AGAIN);
        if let Some(why) = why {
            if !told {
                server::log(&shared.dir().join("app.log"), why);
                shared.tell("Other devices cannot open Dogleg", &format!("{why}.\nClick here to let them in."), true);
            }
            told = true;
        } else if told {
            server::log(&shared.dir().join("app.log"), "Windows Firewall lets devices in");
            told = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Real rules, for a program that does not exist. It needs an
    /// administrator, so only the build service runs it.
    #[test]
    fn a_block_is_seen_and_taken_away() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() || powershell("'x'", &[]).as_deref() != Some("x") {
            return;
        }
        let exe = r"C:\It's a test\dogleg.exe";
        let vars = [("DD_IP", "192.0.2.7"), ("DD_PORT", "44173"), ("DD_EXE", exe)];
        const LOOK: &str = "Get-DoglegWall $env:DD_EXE $env:DD_IP $env:DD_PORT";
        assert!(matches!(script(LOOK, &vars).as_deref(), Some("open" | "none" | "all")));
        // The build service has its firewall off, and this asks as if it was on.
        let on = "function New-Object { $real = Microsoft.PowerShell.Utility\\New-Object -ComObject HNetCfg.FwPolicy2; $w = [pscustomobject]@{ Rules = $real.Rules }; foreach ($n in 'BlockAllInboundTraffic', 'DefaultInboundAction') { $w | Add-Member ScriptMethod $n { 0 } }; $w | Add-Member ScriptMethod FirewallEnabled { $true }; $w }";
        let ask = || script(&format!("{on}\n{LOOK}"), &vars).unwrap();
        assert_eq!(ask(), "none");
        let block = "$null = New-NetFirewallRule -DisplayName 'Dogleg test' -Direction Inbound -Action Block -Program $env:DD_EXE -Protocol TCP -Profile Any";
        powershell(block, &vars).unwrap();
        assert_eq!(ask(), "block");
        script("Open-DoglegWall $env:DD_EXE", &vars).unwrap();
        assert_eq!(ask(), "open");
        // A second click leaves one rule.
        script("Request-DoglegWall $env:DD_EXE", &vars).unwrap();
        let count = "@(Get-NetFirewallRule -DisplayName 'Dogleg displays').Count; Get-NetFirewallApplicationFilter -Program $env:DD_EXE | Get-NetFirewallRule | Remove-NetFirewallRule";
        assert_eq!(powershell(count, &vars).unwrap(), "1");
        assert_eq!(ask(), "none");
    }
}
