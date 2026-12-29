//! In place of `src/pictures.rs` in a build without the `archive` feature.
use axum::http::StatusCode;

pub async fn get() -> StatusCode {
    StatusCode::NOT_FOUND
}
