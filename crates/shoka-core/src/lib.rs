//! Everything Shoka does that isn't drawing the interface.

pub mod adult;
pub mod anilist;
pub mod books;
pub mod comics;
pub mod discord;
mod download;
pub mod engine;
pub mod epub;
pub mod error;
pub mod files;
pub mod java;
pub mod library;
pub mod manga;
pub mod online;
mod pages;
pub mod release;
#[cfg(any(test, feature = "samples"))]
pub mod samples;
pub mod site_check;
pub mod sources;
pub mod util;

pub use error::{Error, Result};
pub use library::Library;
