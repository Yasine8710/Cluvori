//! Pure logic: no Windows calls, fully unit-tested (architecture 2).

pub mod log;
pub mod settings;

/// Default Gemini model; issue #15 measures the free limits before this is final.
pub const DEFAULT_MODEL: &str = "gemini-3.8-flash";
/// Described search: one small call that must fit its 4 s budget. Measured 2026-12-11: this model
/// answers in about 1.1 s; the photo model refuses "minimal" thinking and took over 10 s at "low".
pub const SEARCH_MODEL: &str = "gemini-3.1-flash-lite";
pub mod eval;
pub mod extract;
pub mod names;
pub mod normalize;
pub mod query;
pub mod rank;
pub mod shortcut;
pub mod store;
pub mod tap;
pub mod vector;
