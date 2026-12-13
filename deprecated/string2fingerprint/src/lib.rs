//! Deprecated: `string2fingerprint` has been renamed to
//! [`blackhash`](https://crates.io/crates/blackhash).
//!
//! This crate only re-exports `blackhash`. Depend on `blackhash` directly,
//! and replace `string2fingerprint::` with `blackhash::` in paths.

pub use blackhash::*;
