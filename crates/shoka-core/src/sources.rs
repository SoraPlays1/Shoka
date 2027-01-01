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
    /// Going by its name too, because many extension repos only tell "none" from "some".
    pub all_adult: bool,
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
    /// The site has left out what it calls 18+ itself.
    pub clean: bool,
}

#[derive(Debug, Clone)]
pub struct BrowseItem {
    pub key: String,
    pub title: String,
    /// Pass to [`Sources::image`].
    pub thumbnail: Option<String>,
    /// The list already says that it's 18+. Lists rarely say anything, so `false` means nothing.
    pub adult: bool,
}

/// The genres a source can list by themselves. Empty if it can't, or if it has to be browsed before it knows them.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Genres {
    pub groups: Vec<GenreGroup>,
    /// Whether a genre can come with the latest first.
    pub latest: bool,
    /// Whether it can be searched in. Some sites do only one or the other.
    pub search: bool,
}

/// Under the name the site gives them, such as "Genre" or "Theme".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GenreGroup {
    pub name: String,
    pub genres: Vec<String>,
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
    async fn genres(&self, source: &str) -> Result<Genres>;
    /// With `clean`, the site is asked to leave out 18+ titles, if it's one that can.
    async fn browse(&self, source: &str, kind: BrowseKind, query: &str, genre: Option<&str>, page: u32, clean: bool) -> Result<BrowsePage>;
    /// The genres and tags on a manga's own page.
    async fn tags(&self, manga: &MangaRef) -> Result<Vec<String>>;
    async fn fetch(&self, manga: &MangaRef) -> Result<FetchedManga>;
    /// One reference per page, to pass to [`Sources::image`].
    async fn pages(&self, manga: &MangaRef, chapter_key: &str) -> Result<Vec<String>>;
    async fn image(&self, reference: &str) -> Result<Vec<u8>>;
}
