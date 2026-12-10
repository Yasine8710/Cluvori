//! Pure logic: no Windows calls, fully unit-tested (architecture 2).

pub mod log;
pub mod settings;

/// Default Gemini model; issue #15 measures the free limits before this is final.
pub const DEFAULT_MODEL: &str = "gemini-3.8-flash";
pub mod extract;
pub mod names;
pub mod normalize;
pub mod query;
pub mod rank;
pub mod shortcut;
pub mod store;
pub mod tap;
