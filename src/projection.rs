use crate::App;
use axum::{
    extract::{Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{process::Command, sync::Mutex, time::timeout};

#[derive(Deserialize, Clone)]
pub struct View {
    #[serde(skip)]
    fit: Option<String>,
    #[serde(default)]
    spin: bool,
    #[serde(default)]
    az: f32,
    #[serde(default)]
    el: f32,
    class: String,
    yaw: i8,
    pitch: i8,
}

#[cfg(test)]
use crate::ship_models::resolve;
use crate::ship_models::{is_base, select};
type Entry = (
    (PathBuf, String, std::time::SystemTime, i8, i8),
    axum::body::Bytes,
);
static CACHE: Mutex<VecDeque<Entry>> = Mutex::const_new(VecDeque::new());

pub async fn get(
    State(app): State<Arc<App>>,
    Query(mut v): Query<View>,
) -> Result<impl IntoResponse, StatusCode> {
    if !app.feed.simulated {
        let f = app.feed.display.borrow();
        let d = &f["data"];
        if f["status"] == "Connected" && d["vehicleClass"] == v.class && d["role"] == 1 {
            if let Ok(names) = serde_json::from_value::<Vec<String>>(d["pilotWeapons"].clone()) {
                v.fit = app.generator.fitted(&v.class, &names);
            }
        }
    }
    let pending =
        app.generator.pending(&v.class) || v.fit.as_ref().is_some_and(|f| app.generator.pending(f));
    let mut result = render(&app.feed, v).await?.into_response();
    if pending {
        result
            .headers_mut()
            .insert("x-model-pending", header::HeaderValue::from_static("1"));
    }
    Ok(result)
}

pub async fn warm(feed: &crate::feed::Feed, class: String) {
    let _ = render(
        feed,
        View {
            class,
            yaw: 0,
            pitch: 0,
            fit: None,
            spin: false,
            az: 0.,
            el: 0.,
        },
    )
    .await;
}
#[derive(Deserialize)]
pub struct Preview {
    #[serde(default)]
    spin: bool,
    #[serde(default)]
    az: f32,
    #[serde(default)]
    el: f32,
    id: String,
    yaw: i8,
    pitch: i8,
}
pub async fn preview(
    State(app): State<Arc<App>>,
    axum::Extension(access): axum::Extension<crate::control::Access>,
    Query(q): Query<Preview>,
) -> Result<impl IntoResponse, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let (class, name) = app
        .hangar
        .preview_model(&q.id)
        .ok_or(StatusCode::NOT_FOUND)?;
    let variant = name.to_ascii_lowercase().contains("wikelo")
        && !class.to_ascii_lowercase().contains("wikelo");
    let live_names = {
        let frame = app.feed.display.borrow();
        let data = &frame["data"];
        if frame["status"] == "Connected"
            && data["role"] == 1
            && data["vehicleClass"] == class
            && app.hangar.unique_class(&class)
        {
            serde_json::from_value::<Vec<String>>(data["pilotWeapons"].clone()).ok()
        } else {
            None
        }
    };
    let current = live_names.is_some();
    let fit = live_names
        .or_else(|| app.hangar.saved_guns(&q.id))
        .and_then(|names| app.generator.fitted(&class, &names));
    let pending = fit.as_ref().is_some_and(|key| app.generator.pending(key));
    let mut res = project(
        View {
            class,
            fit,
            spin: q.spin,
            az: q.az,
            el: q.el,
            yaw: q.yaw,
            pitch: q.pitch,
        },
        variant,
        !app.feed.simulated,
    )
    .await?;
    if current
        && res
            .headers()
            .get("x-ship-match")
            .is_some_and(|v| v == "fitted")
    {
        res.headers_mut()
            .insert("x-live-guns", header::HeaderValue::from_static("1"));
    }
    if pending {
        res.headers_mut()
            .insert("x-model-pending", header::HeaderValue::from_static("1"));
    }
    Ok(res)
}
async fn render(feed: &crate::feed::Feed, v: View) -> Result<impl IntoResponse, StatusCode> {
    if !(0..24).contains(&v.yaw) || !(-7..=5).contains(&v.pitch) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let missing = StatusCode::NOT_FOUND;
    let base_variant = {
        let frame = feed.display.borrow();
        let data = &frame["data"];
        if data["vehicleClass"].as_str() != Some(v.class.as_str()) {
            return Err(missing);
        }
        data["ship"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("wikelo")
            && !v.class.to_ascii_lowercase().contains("wikelo")
    };
    project(v, base_variant, !feed.simulated).await
}

async fn project(
    v: View,
    base_variant: bool,
    live: bool,
) -> Result<axum::response::Response, StatusCode> {
    if !(0..24).contains(&v.yaw) || !(-7..=5).contains(&v.pitch) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let missing = StatusCode::NOT_FOUND;
    let class = v.class.clone();
    let fit = v.fit.clone();
    let (file, fallback, generated) = tokio::task::spawn_blocking(move || {
        let mut roots = Vec::new();
        if let Ok(local) = Path::new(".local/models").canonicalize() {
            roots.push(local)
        }
        if live && crate::ship_models::valid(&class) {
            let name = format!("{}.glb", class.to_ascii_lowercase());
            if let Some(dir) = roots.first()
                && crate::ship_models::safe(dir, &dir.join(&name))
            {
                return Some((dir.join(name), false, false));
            }
            if let Some(key) = fit
                && let Ok(dir) = Path::new(crate::generation::DIR).canonicalize()
            {
                let path = dir.join(format!("{key}.glb"));
                if crate::ship_models::safe(&dir, &path) {
                    return Some((path, false, true));
                }
            }
            if let Ok(dir) = Path::new(crate::generation::DIR).canonicalize()
                && crate::ship_models::safe(&dir, &dir.join(&name))
            {
                return Some((dir.join(name), false, true));
            }
        }
        if let Ok(text) = fs::read_to_string(".local/ship-models.txt")
            && let Ok(dir) = Path::new(text.trim().trim_start_matches('\u{feff}')).canonicalize()
        {
            roots.push(dir)
        }
        select(&roots, &class).map(|(p, f)| (p, f, false))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(missing)?;
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(missing)?
        .to_ascii_lowercase();
    let sibling = fallback && !is_base(&v.class, &stem);
    let fitted = generated && v.fit.as_ref() == Some(&stem);

    let stem = if fitted {
        v.class.to_ascii_lowercase()
    } else {
        stem
    };
    let mut response = image(file, String::new(), v, fallback || base_variant, generated)
        .await?
        .into_response();
    if generated {
        response.headers_mut().insert(
            "x-ship-match",
            header::HeaderValue::from_static(if fitted { "fitted" } else { "stock" }),
        );
    }
    if sibling {
        response
            .headers_mut()
            .insert("x-ship-match", header::HeaderValue::from_static("family"));
    }
    response.headers_mut().insert(
        "x-ship-model",
        header::HeaderValue::from_str(&stem).map_err(|_| missing)?,
    );
    Ok(response)
}
pub async fn suit(
    State(app): State<Arc<App>>,
    axum::Extension(access): axum::Extension<crate::control::Access>,
    Query(v): Query<View>,
) -> Result<impl IntoResponse, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if app.feed.simulated || !(0..24).contains(&v.yaw) || !(-7..=5).contains(&v.pitch) {
        return Err(StatusCode::NOT_FOUND);
    }
    let (file, parts) =
        tokio::task::spawn_blocking(|| crate::gear::models(&crate::gear::current()?))
            .await
            .ok()
            .flatten()
            .ok_or(StatusCode::NOT_FOUND)?;
    image(
        file,
        serde_json::to_string(&parts).unwrap(),
        v,
        false,
        false,
    )
    .await
}
async fn image(
    file: PathBuf,
    parts: String,
    v: View,
    base: bool,
    generated: bool,
) -> Result<impl IntoResponse, StatusCode> {
    let missing = StatusCode::NOT_FOUND;
    let modified = file
        .metadata()
        .and_then(|m| m.modified())
        .map_err(|_| missing)?;
    if v.spin && !generated {
        let bytes = crate::host_orbit::frame(&file, &parts, [v.az, v.el]).await?;
        return Ok((
            [
                (header::CONTENT_TYPE, "image/webp"),
                (header::HeaderName::from_static("x-ship-match"), "exact"),
            ],
            bytes,
        ));
    }
    if v.spin {
        static SPIN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _permit = SPIN
            .try_acquire()
            .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        let mut node = Command::new(".tools/node/node.exe");
        #[cfg(windows)]
        node.creation_flags(0x08004000);

        let output = timeout(
            Duration::from_secs(45),
            node.env_remove("DOGLEG_TELEMETRY_PASSPHRASE")
                .kill_on_drop(true)
                .arg("scripts/project-ship.mjs")
                .arg(&file)
                .args(["0", "0", &parts, "spin"])
                .output(),
        )
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| missing)?;
        if !output.status.success() || output.stdout.is_empty() {
            return Err(missing);
        }
        return Ok((
            [
                (header::CONTENT_TYPE, "application/octet-stream"),
                (header::HeaderName::from_static("x-ship-match"), "exact"),
            ],
            axum::body::Bytes::from(output.stdout),
        ));
    }
    let key = (file, parts, modified, v.yaw, v.pitch);
    // Serialize expensive renders and bound the number of waiting requests.
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _permit = LIMIT
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let mut cache = CACHE.lock().await;
    let bytes = if let Some((_, bytes)) = cache.iter().find(|(id, _)| id == &key) {
        bytes.clone()
    } else {
        let mut node = Command::new(".tools/node/node.exe");
        #[cfg(windows)]
        node.creation_flags(0x08000000);
        let output = timeout(
            Duration::from_secs(15),
            node.env_remove("DOGLEG_TELEMETRY_PASSPHRASE")
                .kill_on_drop(true)
                .arg("scripts/project-ship.mjs")
                .arg(&key.0)
                .arg(v.yaw.to_string())
                .arg(v.pitch.to_string())
                .arg(&key.1)
                .output(),
        )
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| missing)?;
        if !output.status.success() || !output.stdout.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        let bytes = axum::body::Bytes::from(output.stdout);
        if cache.len() >= 24 {
            cache.pop_front();
        }
        cache.push_back((key, bytes.clone()));
        bytes
    };
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (
                header::HeaderName::from_static("x-ship-match"),
                if base { "base" } else { "exact" },
            ),
        ],
        bytes,
    ))
}

#[test]
fn matches_only_whole_class_tokens() {
    let tmp = std::env::temp_dir().join(format!("dogleg-{}", rand::random::<u64>()));
    fs::create_dir(&tmp).unwrap();
    let dir = tmp.canonicalize().unwrap();
    for stem in [
        "drak_clipper",
        "drak_clipper_collector",
        "drak_cutlass_black",
    ] {
        fs::write(dir.join(format!("{stem}.glb")), []).unwrap();
    }
    assert!(!resolve(&dir, "DRAK_Clipper").unwrap().1);
    let (file, base) = resolve(&dir, "DRAK_Clipper_Collector_Military").unwrap();
    assert!(base && file.ends_with("drak_clipper_collector.glb"));
    for bad in [
        "DRAK_Clippers",
        "DRAK_CutlassX",
        "../drak_clipper",
        "drak_clipper/other",
    ] {
        assert!(resolve(&dir, bad).is_none())
    }
    let titan = "AEGS_Avenger_Titan";
    assert!(resolve(&dir, titan).is_none());
    fs::write(dir.join("aegs_avenger_stalker.glb"), []).unwrap();
    assert!(
        resolve(&dir, titan)
            .unwrap()
            .0
            .ends_with("aegs_avenger_stalker.glb")
    );
    assert!(resolve(&dir, "AEGS_AvengerX_Titan").is_none());
    fs::write(dir.join("aegs_avenger.glb"), []).unwrap();
    assert!(
        resolve(&dir, titan)
            .unwrap()
            .0
            .ends_with("aegs_avenger.glb")
    );
    fs::write(dir.join("aegs_avenger_titan.glb"), []).unwrap();
    assert!(!resolve(&dir, titan).unwrap().1);
    let extra = dir.join("external");
    fs::create_dir(&extra).unwrap();
    fs::write(extra.join("aegs_avenger_stalker.glb"), []).unwrap();
    let roots = [extra.clone(), dir.clone()];
    assert_eq!(
        select(&roots, titan).unwrap().0,
        dir.join("aegs_avenger_titan.glb")
    );
    fs::write(extra.join("aegs_avenger_titan.glb"), []).unwrap();
    assert_eq!(
        select(&roots, titan).unwrap().0,
        extra.join("aegs_avenger_titan.glb")
    );
    for entry in fs::read_dir(&extra).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::remove_dir(extra).unwrap();
    for entry in fs::read_dir(&dir).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
#[tokio::test]
#[ignore = "requires a local model directory configured with a Clipper and Andromeda"]
async fn configured_hulls() {
    let feed = crate::feed::Feed::new(true);
    let request = |name: &str| View {
        class: name.to_owned(),
        yaw: 0,
        pitch: 0,
        fit: None,
        spin: false,
        az: 0.,
        el: 0.,
    };
    for (name, expected) in [
        ("DRAK_Clipper_Collector_Military", "base"),
        ("RSI_Constellation_Andromeda", "exact"),
    ] {
        feed.display
            .send_replace(serde_json::json!({"data":{"vehicleClass":name}}));
        assert!(matches!(
            render(&feed, request("DRAK_Corsair")).await,
            Err(StatusCode::NOT_FOUND)
        ));
        warm(&feed, name.into()).await;
        let before = CACHE.lock().await.len();
        assert!(before > 0);
        let response = render(&feed, request(name)).await.unwrap().into_response();
        assert_eq!(response.headers()["x-ship-match"], expected);
        if expected == "base" && std::env::var_os("DOGLEG_PREVIEW_SUIT").is_some() {
            for (a, file) in [
                (0.0, ".tools/clipper-start.webp"),
                (0.65, ".tools/clipper-spin.webp"),
            ] {
                let preview = render(
                    &feed,
                    View {
                        spin: true,
                        az: a,
                        ..request(name)
                    },
                )
                .await
                .unwrap()
                .into_response();
                assert_eq!(preview.headers()["content-type"], "image/webp");
                let bytes = axum::body::to_bytes(preview.into_body(), 1000000)
                    .await
                    .unwrap();
                fs::write(file, bytes).unwrap();
            }
            assert_ne!(
                fs::read(".tools/clipper-start.webp").unwrap(),
                fs::read(".tools/clipper-spin.webp").unwrap()
            );
        }
        assert_eq!(response.headers()["content-type"], "image/png");
        let bytes = axum::body::to_bytes(response.into_body(), 2000000)
            .await
            .unwrap();
        assert!(bytes.len() > 10000);
        let again = render(&feed, request(name)).await.unwrap().into_response();
        let cached = axum::body::to_bytes(again.into_body(), 2000000)
            .await
            .unwrap();
        assert_eq!(bytes.as_ptr(), cached.as_ptr());
    }
}

#[tokio::test]
#[ignore = "local Avenger Stalker fallback without a Titan GLB"]
async fn configured_titan() {
    let _guard = LIBRARY_TEST.lock().await;
    let feed = crate::feed::Feed::new(true);
    let name = "AEGS_Avenger_Titan";
    feed.display.send_replace(
        serde_json::json!({"data":{"vehicleClass":name,"ship":"Aegis Avenger Titan"}}),
    );
    let response = render(
        &feed,
        View {
            class: name.into(),
            yaw: 0,
            pitch: 0,
            fit: None,
            spin: false,
            az: 0.,
            el: 0.,
        },
    )
    .await
    .unwrap()
    .into_response();
    assert_eq!(response.headers()["x-ship-match"], "family");
    assert_eq!(response.headers()["x-ship-model"], "aegs_avenger_stalker");
    let png = axum::body::to_bytes(response.into_body(), 2000000)
        .await
        .unwrap();
    assert!(png.len() > 10000);
    assert_eq!(feed.display.borrow()["data"]["vehicleClass"], name);
}

#[tokio::test]
#[ignore = "local last-reported equipment, optional private render preview"]
async fn configured_suit() {
    let data = crate::gear::current().expect("No local gear");
    let (file, parts) = crate::gear::models(&data).unwrap();
    eprintln!(
        "{} models for {} slots",
        parts.len(),
        data["slots"].as_object().unwrap().len()
    );
    assert!(!parts.is_empty());
    let view = View {
        class: String::new(),
        yaw: 0,
        pitch: 0,
        fit: None,
        spin: false,
        az: 0.,
        el: 0.,
    };
    if std::env::var_os("DOGLEG_PREVIEW_SUIT").is_some() {
        let parts = serde_json::to_string(&parts).unwrap();
        let a = crate::host_orbit::frame(&file, &parts, [0., 0.])
            .await
            .unwrap();
        let b = crate::host_orbit::frame(&file, &parts, [0.7, 0.1])
            .await
            .unwrap();
        assert_ne!(a, b);
        fs::write(".tools/gear-start.webp", a).unwrap();
        fs::write(".tools/gear-spin.webp", b).unwrap();
    }
    let response = image(
        file,
        serde_json::to_string(&parts).unwrap(),
        view,
        false,
        false,
    )
    .await
    .unwrap()
    .into_response();
    let png = axum::body::to_bytes(response.into_body(), 2000000)
        .await
        .unwrap();
    assert!(png.len() > 10000);
    if std::env::var_os("DOGLEG_PREVIEW_SUIT").is_some() {
        fs::write(".tools/gear-preview.png", png).unwrap();
        fs::write(
            ".tools/gear-preview.json",
            serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
    }
}

#[tokio::test]
#[ignore = "local generated Titan with configured Stalker fallback"]
async fn generated_stock_titan() {
    let request = || View {
        class: "AEGS_Avenger_Titan".into(),
        yaw: 0,
        pitch: 0,
        fit: None,
        spin: false,
        az: 0.,
        el: 0.,
    };
    let result = project(request(), false, true).await.unwrap();
    assert_eq!(result.headers()["x-ship-match"], "stock");
    assert_eq!(result.headers()["x-ship-model"], "aegs_avenger_titan");
    let bytes = axum::body::to_bytes(result.into_body(), 2000000)
        .await
        .unwrap();
    assert!(bytes.len() > 10000);
    let mock = project(request(), false, false).await.unwrap();
    assert_eq!(mock.headers()["x-ship-model"], "aegs_avenger_stalker");
}

#[cfg(feature = "archive")]
#[tokio::test]
#[ignore = "Requires installed worker and LIVE Ursa geometry"]
async fn configured_ursa() {
    if std::env::var_os("DOGLEG_TEST_URSA").is_none() {
        return;
    }
    let class = "rsi_ursa_medivac";
    crate::generation::generate(class, class, "").await.unwrap();
    let res = project(
        View {
            class: class.into(),
            yaw: 0,
            pitch: 0,
            fit: None,
            spin: false,
            az: 0.,
            el: 0.,
        },
        false,
        true,
    )
    .await
    .unwrap();
    assert_eq!(res.headers()["x-ship-match"], "stock");
    let bytes = axum::body::to_bytes(res.into_body(), 2000000)
        .await
        .unwrap();
    fs::write(".tools/ursa-verified.png", bytes).unwrap();
}

// Keep concurrent integration fixtures within the four-request render limit.
#[cfg(test)]
static LIBRARY_TEST: Mutex<()> = Mutex::const_new(());
