//! In place of `src/cargo.rs` in a build without the `screen` feature: what a
//! box of materials is, without the reading of one off the screen.

/// One material of one quality at one place.
#[derive(Clone, Debug)]
pub struct Material {
    pub place: String,
    pub name: String,
    pub quality: Option<u32>,
    /// In thousandths of an SCU.
    pub amount: u64,
    pub boxes: u32,
    /// When the place's boxes were last read.
    pub at: i64,
}
/// Boxes of one material that are the same in all: quality, size and amount.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub place: String,
    pub name: String,
    pub quality: Option<u32>,
    /// In thousandths of an SCU, as is how much one holds.
    pub amount: u32,
    pub size: u32,
    pub n: u32,
    pub at: i64,
}
