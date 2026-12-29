//! Which parts this build has. Each is a Cargo feature, on unless a build
//! leaves it out, and the pages ask here what to offer.
use crate::App;
use axum::{
    extract::State,
    http::{HeaderMap, header},
    response::IntoResponse,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn list() -> Value {
    json!({
        "keys": cfg!(feature = "keys"),
        "screen": cfg!(feature = "screen"),
        "tables": cfg!(feature = "tables"),
        "archive": cfg!(feature = "archive"),
    })
}
/// What a guest's display may ask for: the cockpit. Everything else under
/// `/api/` is refused to it, also what is added later and not named here.
const GUEST: [&str; 8] = [
    "/api/events",
    "/api/frame",
    "/api/tablet",
    "/api/actions",
    "/api/deck",
    "/api/ship-view",
    "/api/suit-view",
    "/api/item-names",
];
pub fn guest_may(path: &str) -> bool {
    GUEST.contains(&path)
}
/// A frame without what a guest is not shown: the balance, and the reminder
/// of gear left in a ship.
pub fn for_guest(frame: &mut Value) {
    if let Some(data) = frame.get_mut("data").and_then(Value::as_object_mut) {
        data.insert("balance".into(), Value::Null);
    }
    if let Some(frame) = frame.as_object_mut() {
        frame.remove("gear");
    }
}
/// `/build.js`, which both pages load first. It says nothing about the player,
/// so a display may have it before it is paired. A paired one also learns here
/// that it is a guest, so that its pages offer only what it may ask for.
pub async fn script(State(app): State<Arc<App>>, asked: HeaderMap) -> impl IntoResponse {
    // Apart from the parts, which are the same for every device.
    let guest = app.access(&asked).is_some_and(|a| a.guest());
    let text = format!("window.DoglegBuild = {};\nwindow.DoglegGuest = {guest};\n", list());
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_guest_gets_the_cockpit_and_no_more() {
        for open in ["/api/events", "/api/frame", "/api/deck", "/api/tablet"] {
            assert!(guest_may(open), "{open}");
        }
        for shut in [
            "/api/inventory",
            "/api/career",
            "/api/atlas",
            "/api/contracts",
            "/api/mining",
            "/api/hangar",
            "/api/details/table",
            "/api/frame/",
            "/api/events2",
            "/api/something-new",
        ] {
            assert!(!guest_may(shut), "{shut}");
        }
        let mut frame = json!({"status":"Connected","data":{"balance":1_250_000,"speed":212},
            "gear":{"ship":"Drake Corsair"},"death":{"by":"a fall"}});
        for_guest(&mut frame);
        assert!(frame["data"]["balance"].is_null() && frame.get("gear").is_none());
        assert_eq!((&frame["data"]["speed"], &frame["death"]["by"]), (&json!(212), &json!("a fall")));
    }
}
