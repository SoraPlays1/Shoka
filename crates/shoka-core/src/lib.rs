//! Everything Shoka does that isn't drawing the interface.

pub mod anilist;
pub mod books;
pub mod comics;
pub mod engine;
pub mod epub;
pub mod error;
pub mod library;
pub mod manga;
pub mod online;
#[cfg(any(test, feature = "samples"))]
pub mod samples;
pub mod sources;
pub mod util;

pub use error::{Error, Result};
pub use library::Library;
