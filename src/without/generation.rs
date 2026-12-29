//! In place of `src/generation.rs` in a build without the `archive` feature: no
//! ship model is ever made. The pages draw their own outline instead.
use axum::http::StatusCode;

pub const DIR: &str = ".local/generated";
pub struct Generator;
impl Generator {
    pub fn start(_: bool) -> Self {
        Self
    }
    pub fn pending(&self, _: &str) -> bool {
        false
    }
    pub fn enqueue(&self, _: &str, _: bool) -> bool {
        false
    }
    pub fn fitted(&self, _: &str, _: &[String]) -> Option<String> {
        None
    }
}
pub async fn status() -> StatusCode {
    StatusCode::NOT_FOUND
}
pub async fn retry() -> StatusCode {
    StatusCode::NOT_FOUND
}
