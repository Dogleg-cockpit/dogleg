//! The public version's way to a new version: a release somebody signed.
//!
//! `update.signed` has a signature on its first line and what it covers after
//! it: the version, and each file with its size and digest. Only the owner has
//! the key, and it is not on GitHub, so whoever gets into the account there
//! can offer files but none that this takes. An older version is refused too,
//! or an old release with a known hole could be brought back.
use crate::{
    Shared,
    server::Job,
    update::{Build, automatic, beside, keep, say, state, trial},
};
use flate2::read::GzDecoder;
use ring::{digest, signature};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

/// Public keys, any of which may sign, so that one can follow another. From
/// release/name.json, like the address of the releases.
const KEYS: &[&str] = &["283d238c1e0b082a878c598519234a655cf97a8c8bab4ea6dfef5bf7936556d6"];
const FROM: &str = "https://github.com/Dogleg-cockpit/dogleg/releases/latest/download/";
/// Before the signed text, so a signature for something else never fits here.
const PURPOSE: &str = "dogleg update 1\n";
const OWN: &str = env!("CARGO_PKG_VERSION");
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// More than ten times what a version has now.
const LARGEST: u64 = 500 << 20;
const SERVER: &str = ".local/dogleg.exe";
const APP: &str = "Dogleg.exe";

#[derive(Debug, PartialEq)]
struct Item {
    path: String,
    size: u64,
    sha256: String,
}
#[derive(Debug, PartialEq)]
struct Offer {
    version: String,
    file: String,
    items: Vec<Item>,
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (text.len().is_multiple_of(2) && text.is_ascii()).then(|| (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect())?
}
fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}
fn newer(version: &str, than: &str) -> bool {
    matches!((number(version), number(than)), (Some(a), Some(b)) if a > b)
}
/// A place inside the folder that a version may write to: never the records
/// or the settings.
fn fits(path: &str) -> bool {
    let plain = |part: &str| {
        !part.is_empty() && !part.ends_with(['.', ' ']) && !part.starts_with(' ') && part.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c))
    };
    path.split('/').all(plain) && {
        let low = path.to_ascii_lowercase();
        path == SERVER || !(low.starts_with(".local") || low.starts_with(".git/") || low.starts_with(".tools") || low == "config.local.json")
    }
}
/// What the signed file offers. Nothing in it is read before the signature holds.
fn read(bytes: &[u8], keys: &[&str]) -> Result<Offer, &'static str> {
    let at = bytes.iter().position(|b| *b == b'\n').ok_or("it is not signed")?;
    let (first, text) = (&bytes[..at], &bytes[at + 1..]);
    let sign = std::str::from_utf8(first).ok().and_then(|t| unhex(t.trim())).ok_or("it is not signed")?;
    let covered = [PURPOSE.as_bytes(), text].concat();
    let good = keys.iter().filter_map(|k| unhex(k)).any(|k| signature::UnparsedPublicKey::new(&signature::ED25519, k).verify(&covered, &sign).is_ok());
    if !good {
        return Err("its signature is not from the makers of Dogleg");
    }
    let offer = || -> Option<Offer> {
        let all: Value = serde_json::from_slice(text).ok()?;
        let word = |v: &Value| v.as_str().map(str::to_owned);
        let items = all["files"].as_array()?.iter().map(|f| Some(Item { path: word(&f["path"])?, size: f["size"].as_u64()?, sha256: word(&f["sha256"])? }));
        let items: Vec<Item> = items.collect::<Option<_>>()?;
        let offer = Offer { version: word(&all["version"])?, file: word(&all["file"])?, items };
        let whole = [SERVER, APP, "dist/index.html"].iter().all(|p| offer.items.iter().any(|i| i.path == *p));
        let size = offer.items.iter().try_fold(0u64, |n, i| n.checked_add(i.size))?;
        (number(&offer.version).is_some() && !offer.file.contains('/') && fits(&offer.file) && whole && size <= LARGEST && offer.items.iter().all(|i| fits(&i.path)))
            .then_some(offer)
    };
    offer().ok_or("it cannot be read")
}
/// The files one after the other, as the offer lists them.
fn unpack(packed: impl Read, offer: &Offer, to: &Path) -> Result<(), String> {
    let mut from = GzDecoder::new(packed);
    for item in &offer.items {
        let mut data = vec![];
        from.by_ref().take(item.size).read_to_end(&mut data).map_err(|e| format!("{}: {e}", item.path))?;
        if data.len() as u64 != item.size || unhex(&item.sha256).as_deref() != Some(digest::digest(&digest::SHA256, &data).as_ref()) {
            return Err(format!("{} is not what was signed", item.path));
        }
        let file = to.join(&item.path);
        fs::create_dir_all(file.parent().unwrap()).and_then(|()| fs::write(&file, data)).map_err(|e| format!("{}: {e}", item.path))?;
    }
    Ok(())
}
fn agent() -> ureq::Agent {
    // The provider the server uses too.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    ureq::Agent::config_builder()
        .https_only(FROM.starts_with("https:"))
        .timeout_connect(Some(Duration::from_secs(20)))
        // A slow line gets its time, and the game keeps the rest of it.
        .timeout_global(Some(Duration::from_secs(1800)))
        .user_agent(concat!("Dogleg/", env!("CARGO_PKG_VERSION")))
        .tls_config(ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(provider)).build())
        .build()
        .into()
}
fn fetch(file: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut answer = agent().get(format!("{FROM}{file}")).call().map_err(|e| e.to_string())?;
    answer.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
}
fn prepare(shared: &Shared, job: &Job, offer: &Offer) -> Result<Build, String> {
    let packed = fetch(&offer.file, LARGEST)?;
    let ready = beside(shared, "ready");
    if ready.exists() {
        fs::remove_dir_all(&ready).map_err(|e| e.to_string())?;
    }
    unpack(&packed[..], offer, &ready)?;
    trial(&ready, SERVER, job)?;
    let rest = offer.items.iter().map(|i| i.path.as_str()).filter(|p| *p != SERVER && *p != APP && !p.starts_with("dist/"));
    Ok(Build {
        version: Some(offer.version.clone()),
        server: Some(ready.join(SERVER)),
        app: Some(ready.join(APP)),
        pages: Some(ready.join("dist")),
        rest: Some((ready.clone(), rest.map(PathBuf::from).collect())),
    })
}
/// Looks for a newer release and gets it ready, forever.
pub fn follow(shared: Arc<Shared>, job: Arc<Job>) {
    let mut next = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let asked = shared.check.swap(false, Ordering::Relaxed);
        if !asked && (!automatic(&shared) || next > Instant::now()) {
            continue;
        }
        next = Instant::now() + EVERY;
        if KEYS.is_empty() || FROM.is_empty() {
            say(&shared, &format!("Version {OWN}. This copy has no updates yet"));
            continue;
        }
        let found = fetch("update.signed", 4 << 20);
        let offer = match found.map(|bytes| read(&bytes, KEYS)) {
            Ok(Ok(offer)) => offer,
            Ok(Err(why)) => {
                say(&shared, &format!("Version {OWN}. Update refused: {why}"));
                continue;
            }
            Err(why) => {
                next = Instant::now() + EVERY / 6;
                say(&shared, &format!("Version {OWN}. Could not look for updates: {why}"));
                continue;
            }
        };
        // Held through the download, so nothing half made is installed.
        let mut ready = shared.ready.lock().unwrap();
        if !newer(&offer.version, OWN) {
            *ready = None;
            say(&shared, &format!("Up to date ({OWN})"));
            continue;
        }
        if ready.as_ref().is_some_and(|b| b.version.as_ref() == Some(&offer.version)) {
            continue;
        }
        // One that failed is tried again only when asked.
        if state(&shared)["failed"] == offer.version.as_str() && !asked {
            say(&shared, &format!("Update {} failed. Version {OWN} is running.", offer.version));
            continue;
        }
        say(&shared, &format!("Getting update {}", offer.version));
        match prepare(&shared, &job, &offer) {
            Ok(build) => {
                say(&shared, &format!("Update {} is ready", offer.version));
                *ready = Some(build);
            }
            Err(why) => {
                // A broken line is no fault of the version, so it gets another go.
                if why.contains("did not start") {
                    keep(&shared, "failed", json!(offer.version));
                } else {
                    next = Instant::now() + EVERY / 6;
                }
                say(&shared, &format!("Update {} failed: {why}", offer.version));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::Write;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn pair(seed: u8) -> (Ed25519KeyPair, String) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let public = hex(pair.public_key().as_ref());
        (pair, public)
    }
    fn signed(pair: &Ed25519KeyPair, purpose: &str, text: &str) -> Vec<u8> {
        let sign = pair.sign(format!("{purpose}{text}").as_bytes());
        format!("{}\n{text}", hex(sign.as_ref())).into_bytes()
    }
    fn text(version: &str, more: &str) -> String {
        let one = |p: &str| json!({"path":p,"size":3,"sha256":hex(digest::digest(&digest::SHA256, b"new").as_ref())});
        let mut files = vec![one(SERVER), one(APP), one("dist/index.html")];
        if !more.is_empty() {
            files.push(one(more));
        }
        json!({"version":version,"file":"x.update","files":files}).to_string()
    }
    #[test]
    fn only_what_was_signed() {
        let ((ours, key), (other, _)) = (pair(1), pair(2));
        let good = signed(&ours, PURPOSE, &text("1.2.3", "Start.ps1"));
        assert_eq!(read(&good, &[&key]).unwrap().version, "1.2.3");
        // A key that follows another.
        assert!(read(&good, &[&pair(3).1, &key]).is_ok());
        assert!(read(&good, &[]).is_err());
        assert!(read(&signed(&other, PURPOSE, &text("1.2.3", "")), &[&key]).is_err());
        assert!(read(&signed(&ours, "something else\n", &text("1.2.3", "")), &[&key]).is_err());
        assert!(read(text("1.2.3", "").as_bytes(), &[&key]).is_err());
        // One changed letter anywhere.
        for at in [0, 200, good.len() - 5] {
            let mut bad = good.clone();
            bad[at] = if bad[at] == b'0' { b'1' } else { b'0' };
            assert!(read(&bad, &[&key]).is_err(), "{at}");
        }
    }
    #[test]
    fn only_in_its_own_folder() {
        let (ours, key) = pair(1);
        for bad in ["../x", "/x", "C:/x", "a\\b", ".local/telemetry.dpapi", ".LOCAL/x", "config.local.json", "Config.Local.json", "a//b", "a/./b", "x.", "a:b", ".git/config", ".tools/x"] {
            assert!(!fits(bad), "{bad}");
            assert!(read(&signed(&ours, PURPOSE, &text("1.2.3", bad)), &[&key]).is_err(), "{bad}");
        }
        for good in ["scripts/env.ps1", ".gitignore", "TEST ME.txt", "docs/CIG/LICENSE", SERVER] {
            assert!(fits(good), "{good}");
        }
    }
    #[test]
    fn never_backwards() {
        assert!(newer("0.1.1", "0.1.0") && newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0") && !newer("0.2", "0.1.0") && !newer("0.2.0-x", "0.1.0"));
    }
    #[test]
    fn files_have_to_match() {
        let (ours, key) = pair(1);
        let offer = read(&signed(&ours, PURPOSE, &text("1.2.3", "")), &[&key]).unwrap();
        let pack = |data: &[u8]| {
            let mut out = GzEncoder::new(vec![], Compression::default());
            out.write_all(data).unwrap();
            out.finish().unwrap()
        };
        let base = std::env::temp_dir().join(format!("dogleg-release-{}", std::process::id()));
        unpack(&pack(b"newnewnew")[..], &offer, &base).unwrap();
        assert_eq!(fs::read(base.join("dist/index.html")).unwrap(), b"new");
        assert!(unpack(&pack(b"newnewbad")[..], &offer, &base).is_err());
        assert!(unpack(&pack(b"newnew")[..], &offer, &base).is_err());
        assert!(unpack(&b"no archive"[..], &offer, &base).is_err());
        fs::remove_dir_all(base).unwrap();
    }
}
