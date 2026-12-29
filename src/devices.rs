use crate::{App, control::Access};
use anyhow::{Context, Result, ensure};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::Ipv4Addr,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::Arc,
};
use time::OffsetDateTime;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

const LIFETIME: i64 = 180 * 86400;
fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}
fn digest_id(cookie: &str) -> String {
    digest(&SHA256, cookie.as_bytes())
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn path(id: &str) -> PathBuf {
    PathBuf::from(".local/devices").join(format!("{id}.json"))
}

#[derive(Serialize, Deserialize)]
pub struct Device {
    name: String,
    host: String,
    control: bool,
    simulated: bool,
    created: i64,
    expires: i64,
}
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Pairing {
    Code(String),
    Device {
        code: String,
        remember: bool,
        name: String,
    },
}
/// Short number codes for a device that has to type one. Eight digits can be
/// guessed in time, so wrong ones are counted for all devices together.
pub struct Invite {
    control: String,
    display: String,
    wrong: u32,
    until: i64,
}
const GUESSES: u32 = 10;
const PAUSE: i64 = 600;
#[derive(Debug, PartialEq)]
enum Guess {
    Control,
    Display,
    Wrong,
    Paused,
}
impl Invite {
    pub fn new() -> Self {
        let number = || format!("{:08}", rand::random::<u32>() % 100_000_000);
        let control = number();
        let mut display = number();
        while display == control {
            display = number();
        }
        Self {
            control,
            display,
            wrong: 0,
            until: 0,
        }
    }
    /// The codes as the PC window prints them: control, then display.
    pub fn shown(&self) -> [String; 2] {
        [&self.control, &self.display].map(String::clone)
    }
    fn short(code: &str) -> bool {
        code.len() == 8 && code.bytes().all(|b| b.is_ascii_digit())
    }
    fn guess(&mut self, code: &str, now: i64) -> Guess {
        if now < self.until {
            return Guess::Paused;
        }
        if code == self.control {
            return Guess::Control;
        }
        if code == self.display {
            return Guess::Display;
        }
        self.wrong += 1;
        if self.wrong >= GUESSES {
            self.wrong = 0;
            self.until = now + PAUSE;
        }
        Guess::Wrong
    }
}
impl App {
    fn cookie_name(&self) -> String {
        format!(
            "dd{}{}",
            self.host.rsplit(':').next().unwrap(),
            if self.feed.simulated { "mock" } else { "live" }
        )
    }
    pub fn access(&self, h: &HeaderMap) -> Option<Access> {
        if self.pair.is_none() && self.feed.simulated {
            return Some(Access {
                session: "sim".into(),
                control: true,
                expires: 0,
            });
        }
        let prefix = format!("{}=", self.cookie_name());
        // HTTP/2 allows Cookie to be split across multiple fields. Older
        // Dogleg versions used a different cookie name on this same host.
        let raw = h
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|line| line.split(';'))
            .map(str::trim)
            .find(|s| s.starts_with(&prefix))?;
        let id = digest_id(raw);
        let mut sessions = self.sessions.lock().unwrap();
        if !sessions.contains_key(&id) && self.secure {
            let device: Device = serde_json::from_slice(&fs::read(path(&id)).ok()?).ok()?;
            if device.host != self.host
                || device.simulated != self.feed.simulated
                || device.expires <= now()
            {
                return None;
            }
            sessions.insert(id.clone(), device);
        }
        let device = sessions.get(&id)?;
        let access = Access {
            session: id,
            control: device.control,
            expires: device.expires,
        };
        access.valid().then_some(access)
    }
}
impl Access {
    /// A device with a display code, in a build that does not take every such
    /// device for one of the owner's own (the `owner` feature).
    pub fn guest(&self) -> bool {
        !self.control && !cfg!(feature = "owner")
    }
    pub fn valid(&self) -> bool {
        self.expires == 0 || (self.expires > now() && path(&self.session).is_file())
    }
}
pub async fn pair(State(app): State<Arc<App>>, Json(body): Json<Pairing>) -> Response {
    let (code, remember, name) = match body {
        Pairing::Code(c) => (c, false, String::new()),
        Pairing::Device {
            code,
            remember,
            name,
        } => (code, remember, name),
    };
    let controller = match &app.invite {
        Some(invite) if Invite::short(&code) => {
            match invite.lock().unwrap().guess(&code, now()) {
                Guess::Control => true,
                Guess::Display => false,
                Guess::Wrong => return StatusCode::UNAUTHORIZED.into_response(),
                Guess::Paused => return StatusCode::TOO_MANY_REQUESTS.into_response(),
            }
        }
        _ if app.controller == code => true,
        _ if app.pair.as_ref() == Some(&code) => false,
        _ => return StatusCode::UNAUTHORIZED.into_response(),
    };
    let cookie = format!(
        "{}={:032x}{:032x}",
        app.cookie_name(),
        rand::random::<u128>(),
        rand::random::<u128>()
    );
    let id = digest_id(&cookie);
    let remember = remember && app.secure;
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    let device = Device {
        name: if name.is_empty() {
            "Browser".into()
        } else {
            name
        },
        host: app.host.clone(),
        control: controller,
        simulated: app.feed.simulated,
        created: now(),
        expires: if remember { now() + LIFETIME } else { 0 },
    };
    let mut sessions = app.sessions.lock().unwrap();
    sessions.retain(|id, v| v.expires == 0 || (v.expires > now() && path(id).is_file()));
    if sessions.len() >= 64 {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let mut suffix = if app.secure {
        "; Secure".to_owned()
    } else {
        String::new()
    };
    if remember {
        if fs::create_dir_all(".local/devices")
            .and_then(|_| fs::write(path(&id), serde_json::to_vec(&device).unwrap()))
            .is_err()
        {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        suffix.push_str(&format!("; Max-Age={LIFETIME}"));
    }
    sessions.insert(id, device);
    (
        [(
            header::SET_COOKIE,
            format!("{cookie}; HttpOnly; SameSite=Strict; Path=/{suffix}"),
        )],
        StatusCode::NO_CONTENT.into_response(),
    )
        .into_response()
}

// DPAPI binds the server identity to this Windows account. No private key file in clear text.
pub(crate) fn protect(bytes: &mut [u8], seal: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: the input slice is live for this synchronous call. DPAPI allocates
    // the output on success. Copy it before releasing it exactly once via LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(!out.pbData.is_null(), "Empty DPAPI result");
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
#[derive(Serialize, Deserialize)]
pub struct Identity {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
    expires: i64,
}
pub fn identity(ip: Ipv4Addr) -> Result<Identity> {
    fs::create_dir_all(".local")?;
    let file = format!(".local/tls-{ip}.dpapi");
    if std::path::Path::new(&file).exists() {
        let mut sealed = fs::read(&file)?;
        let saved = protect(&mut sealed, false)
            .context("Cannot unlock TLS identity as this Windows user")
            .and_then(|plain| Ok(serde_json::from_slice::<Identity>(&plain)?));
        match saved {
            Ok(saved) if saved.expires > now() + 86400 => return Ok(saved),
            // Close to its end: the next one is made below, as always.
            Ok(_) => {}
            // Damaged, or sealed for another Windows user. No later start would
            // open it either, so it is set aside and the server goes on with a
            // new one, which every device has to be told to trust once.
            Err(why) => {
                let aside = format!("{file}.unreadable");
                fs::rename(&file, &aside)
                    .with_context(|| format!("Cannot set the unreadable {file} aside"))?;
                eprintln!(
                    "The saved security certificate could not be opened ({why:#}). It is kept as {aside}, and a new one was made. Every paired device will warn about the new certificate once: compare it with the SHA256 below before trusting it."
                );
            }
        }
    }
    let mut params = rcgen::CertificateParams::new(vec![ip.to_string()])?;
    let current = OffsetDateTime::now_utc();
    params.not_before = current - time::Duration::days(1);
    params.not_after = current + time::Duration::days(89);
    let expires = params.not_after.unix_timestamp();
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    let key = rcgen::KeyPair::generate()?;
    let cert = params.self_signed(&key)?;
    let identity = Identity {
        cert: cert.der().to_vec(),
        key: key.serialize_der(),
        expires,
    };
    let temp = format!("{file}.new");
    fs::write(&temp, protect(&mut serde_json::to_vec(&identity)?, true)?)?;
    fs::rename(temp, file)?;
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_identity_that_does_not_open_is_replaced() {
        // An address no test server binds, so no other test has this file.
        let ip = Ipv4Addr::new(127, 44, 190, 7);
        let file = format!(".local/tls-{ip}.dpapi");
        let aside = format!("{file}.unreadable");
        fs::create_dir_all(".local").unwrap();
        fs::write(&file, b"not a sealed identity").unwrap();
        let made = identity(ip).unwrap();
        assert!(made.expires > now() + 80 * 86400);
        assert_eq!(fs::read(&aside).unwrap(), b"not a sealed identity");
        // The new one opens, and is the one a second start uses.
        assert_eq!(identity(ip).unwrap().cert, made.cert);
        for left in [file, aside] {
            fs::remove_file(left).unwrap();
        }
    }
    #[test]
    fn short_codes_pause_after_ten_wrong_guesses() {
        let mut i = Invite::new();
        i.control = "12345678".into();
        i.display = "00000042".into();
        assert_eq!(i.shown(), ["12345678", "00000042"]);
        assert_eq!(i.guess("12345678", 100), Guess::Control);
        assert_eq!(i.guess("00000042", 100), Guess::Display);
        for _ in 0..GUESSES {
            assert_eq!(i.guess("99999999", 100), Guess::Wrong);
        }
        assert_eq!(i.guess("12345678", 100), Guess::Paused);
        assert_eq!(i.guess("12345678", 99 + PAUSE), Guess::Paused);
        assert_eq!(i.guess("12345678", 100 + PAUSE), Guess::Control);
        assert!(!Invite::short("1234567a") && !Invite::short("123456789"));
    }
}
