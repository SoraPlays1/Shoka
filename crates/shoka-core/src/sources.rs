//! The one doorway through which Shoka reaches sources. Everything else in the app depends on this
//! trait, not on the engine behind it, so another kind of source can be added later (see ADR 0003).

use crate::error::Result;
use crate::manga::{ChapterDetails, MangaDetails};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// How much 18+ content a source has.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Rating {
    Everyone,
    /// A general site that also carries some 18+ manga.
    Mixed,
    Adult,
}

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub rating: Rating,
    pub has_latest: bool,
    pub icon: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowseKind {
    Popular,
    Latest,
    Search,
}

#[derive(Debug, Clone, Default)]
pub struct BrowsePage {
    pub items: Vec<BrowseItem>,
    pub has_next: bool,
}

#[derive(Debug, Clone)]
pub struct BrowseItem {
    pub key: String,
    pub title: String,
    /// Pass to [`Sources::image`].
    pub thumbnail: Option<String>,
}

/// Points at a manga by things that stay the same if the engine is wiped and reinstalled.
#[derive(Debug, Clone)]
pub struct MangaRef {
    pub source_id: String,
    pub key: String,
    pub title: String,
}

#[derive(Debug, Clone, Default)]
pub struct FetchedManga {
    pub details: MangaDetails,
    /// First to last.
    pub chapters: Vec<ChapterDetails>,
    pub thumbnail: Option<String>,
}

#[async_trait]
pub trait Sources: Send + Sync {
    async fn list(&self) -> Result<Vec<Source>>;
    async fn browse(&self, source: &str, kind: BrowseKind, query: &str, page: u32) -> Result<BrowsePage>;
    async fn fetch(&self, manga: &MangaRef) -> Result<FetchedManga>;
    /// One reference per page, to pass to [`Sources::image`].
    async fn pages(&self, manga: &MangaRef, chapter_key: &str) -> Result<Vec<String>>;
    async fn image(&self, reference: &str) -> Result<Vec<u8>>;
}
