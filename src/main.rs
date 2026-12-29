#![recursion_limit = "256"]
// A build without some of the parts has code that only they call.
#![cfg_attr(
    not(all(feature = "keys", feature = "screen", feature = "tables", feature = "archive")),
    allow(dead_code)
)]
mod backup;
mod bindings;
mod bridge;
mod blueprints;
#[cfg_attr(not(feature = "screen"), path = "without/cargo.rs")]
mod cargo;
mod crafting;
mod handins;
mod links;
mod load;
mod contracts;
mod mining;
mod moment;
mod control;
mod details;
mod devices;
mod door;
#[cfg(feature = "screen")]
mod digits;
#[cfg(feature = "screen")]
mod looks;
mod drivers;
mod earnings;
mod jobs;
mod keep;
mod feed;
mod fleet;
mod flight_totals;
mod frame;
mod fitted;
mod fixed;
mod game;
mod gear;
#[cfg_attr(not(feature = "archive"), path = "without/generation.rs")]
mod generation;
mod goal;
mod hangar;
mod host_orbit;
mod incidents;
mod inventory;
mod supplies;
#[cfg_attr(not(feature = "screen"), path = "without/scan.rs")]
mod scan;
mod layouts;
mod memory;
mod names;
mod outfit;
mod past;
mod overlay;
mod parts;
mod preflight;
#[cfg_attr(not(feature = "keys"), path = "without/press.rs")]
mod press;
#[cfg_attr(not(feature = "archive"), path = "without/pictures.rs")]
mod pictures;
mod prices;
#[cfg_attr(not(feature = "archive"), path = "without/profile.rs")]
mod profile;
mod projection;
mod range;
mod rates;
mod spots;
mod recap;
mod recorder;
#[cfg_attr(not(feature = "screen"), path = "without/crowd.rs")]
mod crowd;
#[cfg_attr(not(feature = "screen"), path = "without/refinery.rs")]
mod refinery;
mod pickup;
mod ranks;
mod runs;
mod atlas;
mod fights;
mod career;
mod service;
mod shops;
mod ship_models;
mod safety;
#[cfg_attr(not(feature = "screen"), path = "without/sight.rs")]
mod sight;
mod sticks;
mod store;
mod tables;
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response, Sse, sse::Event},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    convert::Infallible,
    fs,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio_stream::{StreamExt, wrappers::WatchStream};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer as Headers};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    bind: Ipv4Addr,
    port: u16,
    manifest: String,
    #[serde(default)]
    tls: bool,
    #[serde(default)]
    recorder: recorder::Limits,
    #[serde(default)]
    bridge: Keys,
    #[serde(default)]
    backup: Copies,
    #[serde(default)]
    prices: Prices,
}
/// Market prices from the web. On unless the configuration turns them off.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prices {
    #[serde(default = "yes")]
    enabled: bool,
}
impl Default for Prices {
    fn default() -> Self {
        Self { enabled: true }
    }
}
/// Where the daily copies go, when not to the Windows user's own folder.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Copies {
    #[serde(default)]
    folder: Option<String>,
}
/// The keyboard bridge. On unless the configuration turns it off.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    #[serde(default = "yes")]
    enabled: bool,
    /// Another actionmaps.xml than LIVE client 0's default profile.
    #[serde(default)]
    profile: Option<String>,
}
fn yes() -> bool {
    true
}
impl Default for Keys {
    fn default() -> Self {
        Self {
            enabled: true,
            profile: None,
        }
    }
}
struct App {
    hangar: Arc<hangar::Hangar>,
    generator: generation::Generator,
    layouts: layouts::Layouts,
    feed: feed::Feed,
    host: String,
    pair: Option<String>,
    invite: Option<crate::keep::Mutex<devices::Invite>>,
    controller: String,
    sessions: crate::keep::Mutex<std::collections::HashMap<String, devices::Device>>,
    secure: bool,
    contracts: contracts::Desk,
    mining: mining::Orders,
    blueprints: blueprints::Library,
    inventory: inventory::Stock,
    scan: scan::Scan,
    overlay: overlay::Overlay,
    sticks: sticks::Sticks,
    backup: backup::Backup,
    safety: safety::Safety,
    goal: goal::Goal,
    prices: prices::Market,
    shops: shops::Shops,
    bench: crafting::Bench,
    handins: handins::Handins,
    runs: runs::Runs,
    links: links::Links,
    outfit: outfit::Outfit,
    fitted: fitted::Fitted,
    load: load::Load,
    career: career::Career,
    atlas: atlas::Atlas,
    fights: fights::Fights,
}

async fn guard(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Response {
    if let Some(axum::extract::ConnectInfo(peer)) = req
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
    {
        if !matches!(peer.ip(), std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_loopback()) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let h = req.headers();
    if h.get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()))
        != Some(app.host.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(origin) = h.get(header::ORIGIN) {
        let scheme = if app.secure { "https" } else { "http" };
        if origin.to_str().ok() != Some(format!("{scheme}://{}", app.host).as_str()) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    if req.uri().path().starts_with("/api/") {
        let Some(access) = app.access(h) else {
            // The simulator keeps its own pairings, so its page can say why it asks.
            let body = Json(serde_json::json!({"mock":app.feed.simulated}));
            return (StatusCode::UNAUTHORIZED, body).into_response();
        };
        if access.guest() && !parts::guest_may(req.uri().path()) {
            return StatusCode::FORBIDDEN.into_response();
        }
        req.extensions_mut().insert(access);
        return next.run(req).await;
    }
    // Safari too old for the full version goes to the light one before it asks
    // for anything of the full one. Left to public/version.js it starts on some
    // 35 files and drops them all.
    if req.uri().path() == "/"
        && req.headers().get(header::USER_AGENT).and_then(|v| v.to_str().ok()).is_some_and(old_safari)
    {
        return axum::response::Redirect::temporary("/ipad.html").into_response();
    }
    // The start page of either version carries the mark of the build and is
    // never kept by a browser.
    if req.method() == axum::http::Method::GET
        && let Some(page) = layouts::start_page(req.uri().path()).and_then(layouts::start)
    {
        return page;
    }
    // A file of the page. Its date alone would leave a newer file in the
    // browser after a step back to an older build, so only the mark counts.
    let built = req.uri().path().starts_with("/assets/");
    let seen = req.headers().get(header::IF_NONE_MATCH).cloned();
    req.headers_mut().remove(header::IF_MODIFIED_SINCE);
    kept(next.run(req).await, built, seen.as_ref())
}
/// Whether a browser says it is Safari, or another browser on an iPad or
/// iPhone, from before version 16. None of them can draw the full version.
/// Every other browser is asked what it can do, by `able` in public/version.js.
fn old_safari(agent: &str) -> bool {
    let number = |mark: &str| -> Option<u32> {
        let rest = agent.split_once(mark)?.1;
        rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    };
    // "CPU OS 9_3_5 like Mac OS X", and "CPU iPhone OS 9_3_5 like ...".
    if agent.contains(" like Mac OS X") {
        return number(" OS ").is_some_and(|v| v < 16);
    }
    // An iPad from iOS 13 on can call itself a Mac.
    agent.contains("Macintosh") && agent.contains("Safari/") && number("Version/").is_some_and(|v| v < 16)
}
/// A file of the page may stay in the browser. One that the build named after
/// its own content stays for good. For any other the browser asks each time
/// whether its copy still holds, and gets the file only when it does not.
fn kept(mut res: Response, built: bool, seen: Option<&HeaderValue>) -> Response {
    let h = res.headers();
    let (Some(when), Some(size)) = (h.get(header::LAST_MODIFIED), h.get(header::CONTENT_LENGTH))
    else {
        return res;
    };
    if res.status() != StatusCode::OK {
        return res;
    }
    if built {
        let long = HeaderValue::from_static("max-age=31536000, immutable");
        res.headers_mut().insert(header::CACHE_CONTROL, long);
        return res;
    }
    let text = |v: &HeaderValue| -> String {
        v.as_bytes().iter().filter(|b| b.is_ascii_alphanumeric()).map(|&b| b as char).collect()
    };
    let Ok(mark) = HeaderValue::from_str(&format!("\"{}-{}\"", text(size), text(when))) else {
        return res;
    };
    let ask = HeaderValue::from_static("no-cache");
    if seen == Some(&mark) {
        let same = [(header::ETAG, mark), (header::CACHE_CONTROL, ask)];
        return (StatusCode::NOT_MODIFIED, same).into_response();
    }
    res.headers_mut().insert(header::ETAG, mark);
    res.headers_mut().insert(header::CACHE_CONTROL, ask);
    res
}
async fn stream(
    State(app): State<Arc<App>>,
    axum::Extension(access): axum::Extension<control::Access>,
) -> impl IntoResponse {
    let (control, guest) = (access.control, access.guest());
    // Twenty frames a second need no look at the pairing's file for each one.
    // A forgotten device loses its stream within a second.
    let mut checked = std::time::Instant::now();
    // A stream says "no-cache" of itself. It is an answer of the API like the
    // others and says what they say.
    let never = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    let frames = Sse::new(
        WatchStream::new(app.feed.display.subscribe())
            .take_while(move |_| {
                if checked.elapsed() < Duration::from_secs(1) {
                    return true;
                }
                checked = std::time::Instant::now();
                access.valid()
            })
            .map(move |mut v| {
                app.feed.incidents.attach(&mut v, control);
                if guest {
                    parts::for_guest(&mut v);
                }
                if v.is_object() {
                    v["ui"] = serde_json::json!(layouts::ui_stamp());
                }
                let text = serde_json::to_string(&v).unwrap_or_default();
                Ok::<_, Infallible>(Event::default().data(text))
            }),
    )
    .keep_alive(Default::default());
    (never, frames)
}
async fn gear(
    State(app): State<Arc<App>>,
    axum::Extension(access): axum::Extension<control::Access>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    if app.feed.simulated {
        return Ok(Json(
            serde_json::json!({"at":null,"slots":{"Armor_Helmet":"demo_heavy_helmet","Armor_Torso":"demo_medium_torso","Armor_Arms":"demo_light_arms","Armor_Legs":"demo_medium_legs","wep_stocked_2":"demo_rifle","weapon_attach_hand_right":"demo_smg"}}),
        ));
    }
    if let Ok(Some(snapshot)) = tokio::task::spawn_blocking(gear::current).await {
        return Ok(Json(snapshot));
    }
    let mut file = fs::read(".local/gear.dpapi").map_err(|_| StatusCode::NOT_FOUND)?;
    let bytes =
        devices::protect(&mut file, false).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    serde_json::from_slice(&bytes)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
fn routes(app: Arc<App>) -> Router {
    Router::new().route("/pair",post(devices::pair)).route("/api/events",get(stream))
 .route("/build.js",get(parts::script))
 .route("/api/gear",get(gear))
 .route("/api/suit-view",get(projection::suit))
 .route("/api/ship-view",get(projection::get))
 .route("/api/hangar-models",get(generation::status).post(generation::retry))
 .route("/api/hangar-view",get(projection::preview))
 .route("/api/fleet",get(fleet::get))
 .route("/api/hangar",get(hangar::get).post(hangar::save))
 .route("/api/item-names",post(names::lookup))
 .route("/api/names",get(names::all))
 .route("/api/recorder",post(recorder::api))
 .route("/api/tablet",get(layouts::get).post(layouts::post))
 .route("/api/deck",get(control::deck))
 .route("/api/command",post(control::command))
 .route("/api/bindings",get(bridge::view).post(bridge::switch))
 .route("/api/sticks",get(sticks::get))
 .route("/api/contracts",get(contracts::get).post(contracts::post))
 .route("/api/earnings",get(earnings::get).post(earnings::post))
 .route("/api/jobs",axum::routing::post(earnings::job))
 .route("/api/spending",get(earnings::asked).post(earnings::spending))
 .route("/api/recap",get(recap::get))
 .route("/api/goal",get(goal::get).post(goal::post))
 .route("/api/incidents",get(incidents::get).post(incidents::post))
 .route("/api/rates",get(rates::get))
 .route("/api/backup",get(backup::get).post(backup::post))
 .route("/api/safety",get(safety::get).post(safety::post))
 .route("/api/overlay",get(overlay::get).post(overlay::post))
 .route("/api/mining",get(mining::get).post(mining::post))
 .route("/api/mining/table",get(mining::table))
 .route("/api/exit",get(spots::get).post(spots::post))
 .route("/api/exit/table",get(spots::table))
 .route("/api/blueprints",get(blueprints::get).post(blueprints::post))
 .route("/api/blueprints/table",get(blueprints::table))
 .route("/api/crafting",get(crafting::get).post(crafting::post))
 .route("/api/crafting/table",get(crafting::table))
 .route("/api/fitted",get(fitted::get).post(fitted::change))
 .route("/api/fitted/decline",axum::routing::post(fitted::decline))
 .route("/api/fitted/choices",get(fitted::choices))
 .route("/api/details",get(details::get))
 .route("/api/details/table",get(details::table))
 .route("/api/details/parts",get(details::parts))
 .route("/api/details/picture",get(pictures::get))
 .route("/api/handins",get(handins::get).post(handins::post))
 .route("/api/handins/table",get(handins::table))
 .route("/api/ranks",get(ranks::get).post(ranks::post))
 .route("/api/runs",get(runs::get).post(runs::post))
 .route("/api/past",get(past::get))
 .route("/api/career",get(career::get))
 .route("/api/atlas",get(atlas::get))
 .route("/api/fights",get(fights::get))
 .route("/api/inventory/box",axum::routing::post(inventory::call))
 .route("/api/inventory/cargo",axum::routing::post(inventory::load))
 .route("/api/inventory/patch",axum::routing::post(inventory::patch))
 .route("/api/inventory/scan",get(scan::get).post(scan::post))
 .route("/api/prices",get(prices::get))
 .route("/api/shops",get(shops::get))
 .route("/api/load",get(load::get).post(load::post))
 .route("/api/outfit",get(outfit::get).post(outfit::post))
 .route("/api/inventory",get(inventory::get).post(inventory::post))
 .route("/api/frame",get(layouts::snapshot))
 .route("/api/alert-test",post(layouts::preview))
 .route("/api/actions",get(|State(s):State<Arc<App>>|async move{Json(s.feed.actions.borrow().clone())}))
 .fallback_service(ServeDir::new("dist"))
 .layer(middleware::from_fn_with_state(app.clone(),guard))
 .layer(middleware::from_fn(door::trace))
 // What does not say otherwise is never kept: every answer of the API but
 // the tables, and every refusal.
 .layer(Headers::if_not_present(header::CACHE_CONTROL,HeaderValue::from_static("no-store")))
 // An old browser that knows neither frame-ancestors nor SameSite still
 // refuses to show these pages inside another site's frame.
 .layer(Headers::overriding(header::X_FRAME_OPTIONS,HeaderValue::from_static("DENY")))
 .layer(Headers::overriding(header::X_CONTENT_TYPE_OPTIONS,HeaderValue::from_static("nosniff")))
 .layer(Headers::overriding(header::REFERRER_POLICY,HeaderValue::from_static("no-referrer")))
 .layer(Headers::overriding(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; media-src 'self' data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'")))
 .with_state(app)
}
fn check_build(path: &str) -> Result<String> {
    let manifest: Value = serde_json::from_slice(&fs::read(path).with_context(|| {
        format!("No game found at {path}. Check \"manifest\" in config.local.json")
    })?)?;
    ensure!(
        manifest["Data"]["Branch"] == "sc-alpha-5.0.0",
        "Unsupported LIVE branch. Review SDK compatibility before connecting."
    );
    Ok(format!(
        "sc-alpha-5.0.0 · {}",
        manifest["Data"]["BuildId"].as_str().unwrap_or("unknown")
    ))
}
/// The passphrase saved by Set-Passphrase.ps1, which only this Windows user can read.
fn saved() -> Result<String> {
    let bytes = devices::protect(&mut fs::read(".local/telemetry.dpapi")?, false)?;
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    Ok(String::from_utf16(&wide)?)
}
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().json().init();
    keep::report();
    let cfg: Config = serde_json::from_slice(&fs::read(
        if std::path::Path::new("config.local.json").exists() {
            "config.local.json"
        } else {
            "config.example.json"
        },
    )?)?;
    ensure!(
        cfg.bind == Ipv4Addr::LOCALHOST || cfg.bind.is_private(),
        "Use 127.0.0.1 or one private LAN IPv4 address"
    );
    ensure!(
        cfg.port > 1024 && cfg.port != 2942,
        "Choose an unprivileged dashboard port other than 2942"
    );
    ensure!(
        std::path::Path::new("dist/index.html").exists(),
        "Build the web UI first"
    );
    game::set(&cfg.manifest);
    let addr = SocketAddr::from((cfg.bind, cfg.port));
    let secure = cfg.bind.is_private() || cfg.tls;
    let simulated = match std::env::args().nth(1).as_deref() {
        None | Some("--mock") => true,
        Some("--live") => false,
        _ => anyhow::bail!("Use --mock or --live"),
    };
    let mock = if simulated {
        Some(
            sc_telemetry_mock::MockServer::builder()
                .frames((1..=3600).map(frame::demo))
                .interval(Duration::from_millis(50))
                .end_stream()
                .actions(
                    control::DECK["catalog"]
                        .as_object()
                        .unwrap()
                        .iter()
                        // Bridge controls are never SDK actions, in the simulator either.
                        .filter(|(_, spec)| spec["bridge"].is_null())
                        .map(|(id, _)| (id.as_str(), "demo")),
                )
                .passphrase("simulation")
                .start()
                .await,
        )
    } else {
        None
    };
    let build = if simulated {
        "Official mock".to_owned()
    } else {
        // A game update can stop this build from starting. The bindings it
        // may have reset are copied before that is looked at.
        let book = bindings::Book::live(&cfg.manifest, cfg.bridge.profile.as_deref());
        safety::Safety::open(false, &cfg.manifest, cfg.backup.folder.clone()).check(&book, false);
        check_build(&cfg.manifest)?
    };
    let listener = std::net::TcpListener::bind(addr).with_context(|| {
        format!("Another program, maybe a second Dogleg, already uses {addr}. Choose another \"port\" in config.local.json")
    })?;
    listener.set_nonblocking(true)?;
    let mut feed = feed::Feed::new(simulated);
    feed.bridge = Arc::new(if simulated {
        // The simulator reads the sample files and presses nothing.
        bridge::Bridge::simulated(bindings::Book::files(
            Some("examples/bindings/actionmaps.xml".into()),
            // A build that leaves the game's own list out shows that here too.
            cfg!(feature = "archive").then(|| "examples/bindings/defaultProfile.xml".into()),
        ))
    } else {
        let book = bindings::Book::live(&cfg.manifest, cfg.bridge.profile.as_deref());
        tokio::spawn(async {
            match profile::refresh().await {
                Ok(true) => eprintln!("Read the game's default key bindings."),
                Ok(false) => {}
                Err(why) => eprintln!("Default key bindings unavailable: {why}."),
            }
        });
        if cfg!(feature = "keys") && cfg.bridge.enabled {
            eprintln!("Keyboard bridge on: deck taps press your own key bindings.");
            bridge::Bridge::live(book)
        } else {
            bridge::Bridge::off(book)
        }
    });
    let hangar = Arc::new(hangar::Hangar::open(simulated));
    if fs::create_dir_all(".local").is_ok() {
        let path = if simulated {
            ".local/recorder-mock.sqlite3"
        } else {
            ".local/recorder-live.sqlite3"
        };
        feed.recorder = recorder::Recorder::start(path, cfg.recorder, build, Some(hangar.clone()))
            .map_err(|e| tracing::warn!(error=%e,"Recording unavailable"))
            .ok();
    }
    if !simulated {
        feed.earnings = Arc::new(earnings::Ledger::open(false));
        feed.check = Arc::new(preflight::Check::open(false));
        feed.range = Arc::new(range::Range::open(false));
        feed.exit = Arc::new(spots::Exit::open(false));
        feed.incidents = Arc::new(incidents::Incidents::open(false));
        feed.rates = Arc::new(rates::Rates::open(".local/fps-live.jsonl", &cfg.manifest));
        feed.display.send_replace(
            serde_json::json!({"status":"Enter telemetry passphrase on gaming PC","mock":false}),
        );
    }
    let code = (secure || !simulated).then(|| format!("{:032x}", rand::random::<u128>()));
    let controller = format!("{:032x}", rand::random::<u128>());
    let invite = code.is_some().then(devices::Invite::new);
    let short = invite.as_ref().map(devices::Invite::shown);
    let state = Arc::new(App {
        hangar,
        generator: generation::Generator::start(!simulated),
        layouts: layouts::Layouts::open(simulated)?,
        controller: controller.clone(),
        feed: feed.clone(),
        host: addr.to_string(),
        pair: code.clone(),
        invite: invite.map(crate::keep::Mutex::new),
        sessions: Default::default(),
        secure,
        contracts: contracts::Desk::open(simulated),
        mining: mining::Orders::open(simulated),
        blueprints: blueprints::Library::open(simulated),
        inventory: inventory::Stock::open(simulated),
        scan: scan::Scan::open(simulated),
        overlay: overlay::Overlay::open(simulated),
        sticks: Default::default(),
        safety: safety::Safety::open(simulated, &cfg.manifest, cfg.backup.folder.clone()),
        backup: backup::Backup::open(simulated, cfg.backup.folder),
        goal: goal::Goal::open(simulated),
        prices: prices::Market::open(simulated, cfg.prices.enabled),
        shops: shops::Shops::open(simulated, cfg.prices.enabled),
        bench: crafting::Bench::open(simulated),
        handins: handins::Handins::open(simulated),
        runs: runs::Runs::open(simulated),
        links: links::Links::open(simulated),
        outfit: outfit::Outfit::open(simulated),
        fitted: fitted::Fitted::open(simulated),
        load: load::Load::open(simulated),
        career: career::Career::open(simulated),
        atlas: atlas::Atlas::open(simulated),
        fights: fights::Fights::open(simulated),
    });
    backup::start(state.clone());
    safety::start(state.clone());
    hangar::monitor(state.clone());
    drivers::start(state.clone());
    contracts::start(state.clone());
    earnings::start(state.clone());
    blueprints::start(state.clone());
    inventory::start(state.clone());
    scan::start(state.clone());
    sight::start(state.clone());
    refinery::start(state.clone());
    crowd::start(state.clone());
    crafting::start(state.clone());
    overlay::start(state.clone());
    incidents::start(state.clone());
    rates::start(state.clone());
    runs::start(state.clone());
    outfit::start(state.clone());
    fitted::start(state.clone());
    career::start(state.clone());
    atlas::start(state.clone());
    fights::start(state.clone());
    moment::start(state.clone());
    let router = routes(state);
    let scheme = if secure { "https" } else { "http" };
    eprintln!("Dogleg at {scheme}://{addr}");
    if let (true, Some(code), Some([control, display])) = (moment::app(), &code, &short) {
        // The tray app shows them when asked. They stay out of its log.
        moment::tell(serde_json::json!({"codes":{"control":controller,"display":code,"shortControl":control,"shortDisplay":display}}));
    } else if let Some(code) = code {
        eprintln!("Private display pairing code: {code}");
        eprintln!("CONTROL pairing code: {controller}");
        if let Some([control, display]) = short {
            eprintln!("Short codes to type on an iPad: CONTROL {control} | display only {display}")
        }
    }
    let start_feed = move || {
        tokio::spawn(async move {
            if let Some(mock) = mock {
                feed.watch(mock.uri(), "simulation".to_owned()).await;
                return;
            }
            let prompt = tokio::task::spawn_blocking(|| {
                match std::env::var("DOGLEG_TELEMETRY_PASSPHRASE") {
                    Ok(key) if !key.trim().is_empty() => {
                        eprintln!("Using telemetry passphrase supplied by the launcher.");
                        Ok(key)
                    }
                    // The tray app has no window to type into.
                    _ if moment::app() => saved().map_err(std::io::Error::other),
                    _ => rpassword::prompt_password(
                        "Game telemetry passphrase (hidden, press Enter): ",
                    ),
                }
            })
            .await;
            match prompt {
                Ok(Ok(key)) if !key.trim().is_empty() => {
                    eprintln!("Connecting to the local game...");
                    feed.watch("http://127.0.0.1:2942".to_owned(), key).await;
                }
                _ => {
                    eprintln!("No passphrase received. Save it with Set-Passphrase.ps1, then restart Dogleg.");
                    feed.display.send_replace(
                        serde_json::json!({"status":"Restart LIVE on gaming PC","mock":false}),
                    );
                }
            }
        });
    };
    if secure {
        // Keep the portable GNU build free of a CMake dependency. Local TLS uses ring.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        provider
            .install_default()
            .map_err(|_| anyhow::anyhow!("TLS provider setup failed"))?;
        let identity = devices::identity(cfg.bind)?;
        let fp = ring::digest::digest(&ring::digest::SHA256, &identity.cert);
        eprintln!("Verify server certificate SHA256: {fp:?}");
        let door = door::Door::new(identity.cert, identity.key, addr.to_string())?;
        start_feed();
        if !cfg.bind.is_loopback() {
            tokio::spawn(door::short(addr));
        }
        let mut server = axum_server::from_tcp(listener)?.acceptor(door);
        // A browser that leaves the full version for the light one drops all
        // its files at once. From 20 on that counts as an attack, and the
        // connection is closed under the page it goes to.
        server.http_builder().http2().max_pending_accept_reset_streams(Some(200));
        server
            .serve(router.into_make_service_with_connect_info::<SocketAddr>())
            .await?;
    } else {
        start_feed();
        axum::serve(tokio::net::TcpListener::from_std(listener)?, router).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::old_safari;
    #[test]
    fn an_old_ipad_is_known_by_its_safari() {
        let ios = |v: &str| format!("Mozilla/5.0 (iPad; CPU OS {v} like Mac OS X) AppleWebKit/601.1.46 (KHTML, like Gecko) Version/9.0 Mobile/13G36 Safari/601.1");
        let mac = |v: &str| format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) {v} Safari/605.1.15");
        for old in [ios("9_3_5"), ios("15_8"), mac("Version/13.1"), mac("Version/15.6")] {
            assert!(old_safari(&old), "{old}");
        }
        for other in [
            ios("16_0"),
            ios("26_1"),
            mac("Version/18.2"),
            mac("Chrome/143.0.0.0"),
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36".into(),
            "Mozilla/5.0 (Linux; Android 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/60.0 Safari/537.36".into(),
            String::new(),
        ] {
            assert!(!old_safari(&other), "{other}");
        }
    }
}
