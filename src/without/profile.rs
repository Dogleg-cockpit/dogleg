//! In place of `src/profile.rs` in a build without the `archive` feature. The
//! player's own bindings are still read. Only the game's defaults are missing.
pub async fn refresh() -> Result<bool, &'static str> {
    Ok(false)
}
