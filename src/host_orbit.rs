//! Two bounded WebGL renderers on the host. Dropping an interrupted exchange
//! kills its process so a stale frame can never be consumed by a later request.
use axum::http::StatusCode;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::Mutex,
    time::timeout,
};
struct Worker {
    key: String,
    child: Child,
}
static HULL: Mutex<Option<Worker>> = Mutex::const_new(None);
static PILOT: Mutex<Option<Worker>> = Mutex::const_new(None);

pub async fn frame(
    file: &Path,
    parts: &str,
    camera: [f32; 2],
) -> Result<axum::body::Bytes, StatusCode> {
    if camera.iter().any(|n| !n.is_finite()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let slot = if parts.is_empty() { &HULL } else { &PILOT };
    let mut guard = timeout(Duration::from_millis(120), slot.lock())
        .await
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let stamp = file
        .metadata()
        .and_then(|m| m.modified())
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let key = format!("{file:?}/{stamp:?}/{parts}");
    let mut worker = match guard.take() {
        Some(w) if w.key == key && w.child.id().is_some() => w,
        _ => start(file, parts, &key)?,
    };
    if !matches!(worker.child.try_wait(), Ok(None)) {
        worker = start(file, parts, &key)?;
    }
    let bytes = timeout(Duration::from_secs(32), exchange(&mut worker.child, camera))
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    *guard = Some(worker);
    Ok(bytes.into())
}
fn start(file: &Path, parts: &str, key: &str) -> Result<Worker, StatusCode> {
    let mut node = Command::new(".tools/node/node.exe");
    #[cfg(windows)]
    node.creation_flags(0x08000000);
    let child = node
        .env_remove("DOGLEG_TELEMETRY_PASSPHRASE")
        .kill_on_drop(true)
        .arg("scripts/project-ship.mjs")
        .arg(file)
        .args(["0", "0", parts, "host"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Worker {
        key: key.to_owned(),
        child,
    })
}
async fn exchange(child: &mut Child, [a, b]: [f32; 2]) -> std::io::Result<Vec<u8>> {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!("[{a},{b}]\n").as_bytes())
        .await?;
    let out = child.stdout.as_mut().unwrap();
    let len = out.read_u32().await? as usize;
    if !(12..=1_000_000).contains(&len) {
        return Err(std::io::Error::other("invalid image size"));
    }
    let mut buf = vec![0; len];
    out.read_exact(&mut buf).await?;
    if &buf[8..12] != b"WEBP" {
        return Err(std::io::Error::other("invalid frame"));
    }
    Ok(buf)
}
