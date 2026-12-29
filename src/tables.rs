//! What Dogleg knows about the game's own goods, places and ships. The tables
//! at the top of the repository were written from the installed game by the
//! scripts of the same names. A build without the `tables` feature has none of
//! them: each is an empty one of the same shape, and the pages that live on
//! them are not offered (see `parts.rs`).
macro_rules! tables {
    ($($name:ident $file:literal $empty:literal)*) => {$(
        #[cfg(feature = "tables")]
        pub const $name: &str = include_str!(concat!("../", $file));
        #[cfg(not(feature = "tables"))]
        pub const $name: &str = $empty;
    )*};
}
tables! {
    ATLAS "atlas.json" r#"{"version":"","rings":[],"many":[],"places":[]}"#
    BLUEPRINTS "blueprints.json" r#"{"version":"","dismantle":{"share":0.5,"never":[],"sizes":{}},"sources":[],"lists":[],"contracts":{},"items":[]}"#
    CLASSES "classes.json" r#"{"version":"","names":{}}"#
    COMMODITIES "commodities.json" "{}"
    CRAFTING "crafting.json" r#"{"version":"","stats":[],"places":[],"where":{},"caves":[],"recipes":[],"items":{}}"#
    DETAILS "details.json" r#"{"version":"","sheets":[],"crafted":{},"makes":{},"classes":{},"several":[],"names":{}}"#
    HANDINS "handins.json" r#"{"version":"","sources":{"items":{}},"firsts":{},"contracts":[]}"#
    HOLDS "holds.json" r#"{"version":"","ships":{}}"#
    MINING "mining.json" r#"{"version":"","decayPerMass":0.2,"clusters":{},"rocks":[],"gems":[],"lasers":[],"modules":[],"gadgets":[]}"#
    RANKS "ranks.json" r#"{"version":"","ladders":{},"kinds":{}}"#
    SHOPS "shops.json" r#"{"version":"","ships":{},"items":{}}"#
    SPOTS "spots.json" r#"{"version":"","halo":{"inner":0,"outer":0,"depth":0,"ores":[]},"places":[],"spots":[]}"#
    TANKS "tanks.json" "{}"
}
