//! In place of `src/scan.rs` in a build without the `screen` feature: there is
//! never a scan, and nothing was found by one.
use crate::{
    App,
    cargo::{Kind, Material},
};
use axum::http::StatusCode;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

/// All the stacks of one item at one place, as last read.
pub struct Found {
    pub place: String,
    pub section: String,
    pub name: String,
    pub n: i64,
    pub unread: usize,
    pub grades: BTreeMap<u32, i64>,
    pub at: i64,
}
pub struct Scan;
impl Scan {
    pub fn open(_: bool) -> Self {
        Self
    }
    pub fn asked(&self) -> Vec<[f32; 4]> {
        vec![]
    }
    pub fn busy(&self) -> bool {
        false
    }
    pub fn opened(&self, _: Vec<(String, String)>) -> Vec<(String, i64)> {
        vec![]
    }
    pub fn arrive(&self, _: Option<String>) {}
    pub fn found(&self) -> Vec<Found> {
        vec![]
    }
    pub fn materials(&self) -> Vec<Material> {
        vec![]
    }
    pub fn kinds(&self) -> Vec<Kind> {
        vec![]
    }
    pub fn cases(&self) -> BTreeMap<(String, String), (u32, i64)> {
        BTreeMap::new()
    }
    pub fn seen(&self) -> Vec<Value> {
        vec![]
    }
}
pub async fn get() -> StatusCode {
    StatusCode::NOT_FOUND
}
pub async fn post() -> StatusCode {
    StatusCode::NOT_FOUND
}
pub fn start(_: Arc<App>) {}
