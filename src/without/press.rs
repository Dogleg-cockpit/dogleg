//! In place of `src/press.rs` in a build without the `keys` feature.
pub fn press(_: &[crate::bridge::Key], _: u64) -> Result<(), String> {
    Err("This version of Dogleg presses no keys".into())
}
