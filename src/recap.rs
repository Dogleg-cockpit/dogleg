//! One page about a play session: the money, the flights, the contracts, the
//! blueprints and the refinery. It only puts together what others saved.
use crate::{App, control::Access, earnings};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn get(
    State(app): State<Arc<App>>,
    Extension(access): Extension<Access>,
    Query(pick): Query<earnings::Pick>,
) -> Result<Json<Value>, StatusCode> {
    if !access.control {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut out = app.feed.earnings.view(pick.session);
    let s = &out["session"];
    let (Some(start), Some(last)) = (s["start"].as_i64(), s["last"].as_i64()) else {
        return Ok(Json(json!({"session":null})));
    };
    // The game log can be a moment behind the last frame.
    out["blueprints"] = json!(app.blueprints.between(start, last + 60_000));
    // The game does not say what is still refining, so these are the typed
    // timers and the finished orders whose goods were not sold yet.
    out["timers"] = app.mining.view();
    out["collect"] = app.feed.earnings.collect();
    Ok(Json(out))
}
