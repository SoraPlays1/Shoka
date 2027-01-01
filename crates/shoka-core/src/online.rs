//! Joins the library to sources: opening manga, reading pages, downloading and checking for new chapters.

use crate::adult::{is_adult_tag, is_adult_title};
use crate::comics;
use crate::error::{Error, Result};
use crate::library::Library;
use crate::manga::LOCAL;
use crate::sources::{BrowseKind, Genres, MangaRef, Rating, Sources};
use crate::util::{free_path, now, safe_name, sniff_image};
use futures_util::StreamExt;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// Something the interface should know about.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// The download queue moved. `chapter_id` is set when that chapter finished or failed.
    Downloads {
        chapter_id: Option<i64>,
    },
    Checking {
        done: usize,
        total: usize,
    },
    Checked {
        new_chapters: usize,
        failed: usize,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowseResult {
    pub items: Vec<BrowseEntry>,
    pub has_next: bool,
    /// How many are missing because their source doesn't say whether they are 18+.
    pub unsaid: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowseEntry {
    pub key: String,
    pub title: String,
    pub thumbnail: Option<String>,
    pub in_library: bool,
    /// It may be 18+, so it has to go through [`Online::look_at`] before it is shown.
    pub unknown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Fine,
    Adult,
    /// Its source doesn't say.
    Unsaid,
}

impl Verdict {
    fn of(title: &str, tags: &[String]) -> Verdict {
        if is_adult_title(title) || tags.iter().any(|t| is_adult_tag(t)) {
            Verdict::Adult
        } else if tags.iter().all(|t| t.trim().is_empty()) {
            Verdict::Unsaid
        } else {
            Verdict::Fine
        }
    }

    /// A source that says it has no 18+ manga is believed when nothing speaks against it.
    fn from(self, source: Rating) -> Verdict {
        if self == Verdict::Unsaid && source == Rating::Everyone {
            Verdict::Fine
        } else {
            self
        }
    }
}

/// Titles do get new tags, just not often.
const LOOK_AGAIN: i64 = 30 * 24 * 3600;
const LONGEST_LOOK: Duration = Duration::from_secs(60);

pub struct Online {
    lib: Arc<Library>,
    sources: Arc<dyn Sources>,
    pages: Mutex<HashMap<i64, Vec<String>>>,
    queue: Notify,
    checking: AtomicBool,
    notify: Box<dyn Fn(Event) + Send + Sync>,
}

impl Online {
    pub fn new(lib: Arc<Library>, sources: Arc<dyn Sources>, notify: impl Fn(Event) + Send + Sync + 'static) -> Online {
        Online { lib, sources, pages: Mutex::default(), queue: Notify::new(), checking: AtomicBool::new(false), notify: Box::new(notify) }
    }

    /// The genres to choose from in a source.
    pub async fn genres(&self, source: &str) -> Result<Genres> {
        let mut genres = self.sources.genres(source).await?;
        if self.lib.hides_adult()? {
            genres.groups.iter_mut().for_each(|g| g.genres.retain(|name| !is_adult_tag(name)));
            genres.groups.retain(|g| !g.genres.is_empty());
        }
        Ok(genres)
    }

    pub async fn browse(&self, source: &str, kind: BrowseKind, query: &str, genre: Option<&str>, page: u32) -> Result<BrowseResult> {
        let clean = self.lib.hides_adult()?;
        let mut rating = Rating::Mixed;
        if clean {
            let from = self.sources.list().await?.into_iter().find(|s| s.id == source);
            if from.as_ref().is_some_and(|s| s.all_adult) || genre.is_some_and(is_adult_tag) {
                return Ok(BrowseResult { items: vec![], has_next: false, unsaid: 0 });
            }
            rating = from.map_or(rating, |s| s.rating);
        }
        let result = self.sources.browse(source, kind, query, genre, page, clean).await?;
        // Sites without an end give empty pages forever.
        let mut out = BrowseResult { has_next: result.has_next && !result.items.is_empty(), items: vec![], unsaid: 0 };
        let db = self.lib.db();
        let mut known = db.prepare("SELECT EXISTS (SELECT 1 FROM manga WHERE source_id = ? AND key = ? AND in_library)")?;
        let mut looked_at = db.prepare("SELECT adult FROM looked_at WHERE source_id = ? AND key = ? AND at > ?")?;
        for i in result.items {
            let mut unknown = false;
            if clean {
                let tags: Option<Option<bool>> = looked_at.query_row(params![source, i.key, now() - LOOK_AGAIN], |r| r.get(0)).optional()?;
                let verdict = match tags {
                    _ if i.adult => Some(Verdict::Adult),
                    Some(Some(true)) => Some(Verdict::Adult),
                    // The site has vouched for these. Its word and the tags both have to be good.
                    _ if result.clean => Some(Verdict::Fine),
                    Some(Some(false)) => Some(Verdict::Fine),
                    Some(None) => Some(Verdict::Unsaid.from(rating)),
                    None => None,
                };
                match verdict {
                    Some(Verdict::Adult) => continue,
                    Some(Verdict::Unsaid) => {
                        out.unsaid += 1;
                        continue;
                    }
                    Some(Verdict::Fine) => {}
                    None => unknown = true,
                }
            }
            let in_library = known.query_row([source, &i.key], |r| r.get(0))?;
            out.items.push(BrowseEntry { key: i.key, title: i.title, thumbnail: i.thumbnail, in_library, unknown });
        }
        Ok(out)
    }

    /// Finds out from a manga's own page whether it is 18+, and remembers the answer.
    pub async fn look_at(&self, source: &str, key: &str, title: &str) -> Result<Verdict> {
        let manga = MangaRef { source_id: source.into(), key: key.into(), title: title.into() };
        let rating = self.sources.list().await?.into_iter().find(|s| s.id == source).map_or(Rating::Mixed, |s| s.rating);
        let tags = tokio::time::timeout(LONGEST_LOOK, self.sources.tags(&manga)).await;
        let tags = tags.map_err(|_| Error::Network("it took too long".into()))??;
        self.lib.remember_tags(source, key, title, &tags)?;
        Ok(Verdict::of(title, &tags).from(rating))
    }

    fn manga_ref(&self, id: i64) -> Result<MangaRef> {
        let m = self.lib.manga(id)?;
        Ok(MangaRef { source_id: m.source_id, key: m.key, title: m.title })
    }

    /// Fetches the latest details, cover and chapters. Returns how many chapters are new.
    pub async fn refresh(&self, id: i64) -> Result<usize> {
        self.fetch(id, true).await
    }

    async fn fetch(&self, id: i64, renew_cover: bool) -> Result<usize> {
        let manga = self.manga_ref(id)?;
        if manga.source_id == LOCAL {
            return Ok(0);
        }
        let fetched = self.sources.fetch(&manga).await?;
        self.lib.save_details(id, &fetched.details)?;
        self.lib.remember_tags(&manga.source_id, &manga.key, &manga.title, &fetched.details.genres)?;
        // A site that suddenly has no chapters is more likely in trouble than out of them, so the known ones stay.
        let new = if fetched.chapters.is_empty() { 0 } else { self.lib.save_chapters(id, &fetched.chapters)? };
        let wanted = renew_cover || self.lib.manga(id)?.cover.is_none();
        if let Some(reference) = fetched.thumbnail.filter(|_| wanted) {
            // A missing cover is no reason to fail the refresh.
            match self.sources.image(&reference).await {
                Ok(bytes) => self.lib.set_manga_cover(id, &bytes)?,
                Err(e) => tracing::warn!("no cover for manga {id}: {e}"),
            }
        }
        Ok(new)
    }

    async fn page_refs(&self, chapter: i64) -> Result<Vec<String>> {
        if let Some(refs) = self.pages.lock().unwrap_or_else(|e| e.into_inner()).get(&chapter) {
            return Ok(refs.clone());
        }
        let c = self.lib.chapter(chapter)?;
        let refs = self.sources.pages(&self.manga_ref(c.manga_id)?, &c.key).await?;
        self.pages.lock().unwrap_or_else(|e| e.into_inner()).insert(chapter, refs.clone());
        Ok(refs)
    }

    fn forget_pages(&self, chapter: i64) {
        self.pages.lock().unwrap_or_else(|e| e.into_inner()).remove(&chapter);
    }

    pub async fn page_count(&self, chapter: i64) -> Result<usize> {
        let count = match self.lib.chapter_file(chapter)? {
            Some(path) => blocking(move || Ok(comics::page_names(&path)?.len())).await?,
            None => self.page_refs(chapter).await?.len(),
        };
        if count == 0 {
            return Err(Error::Source("this chapter has no pages".into()));
        }
        Ok(count)
    }

    /// One page, from this computer if it is here and from its source otherwise.
    pub async fn page(&self, chapter: i64, index: usize) -> Result<(Vec<u8>, &'static str)> {
        if let Some(path) = self.lib.chapter_file(chapter)? {
            return blocking(move || comics::read_page(&path, index)).await;
        }
        let bytes = self.online_page(chapter, index).await?;
        let mime = sniff_image(&bytes).map_or("application/octet-stream", |t| t.1);
        Ok((bytes, mime))
    }

    async fn online_page(&self, chapter: i64, index: usize) -> Result<Vec<u8>> {
        let reference = self.page_refs(chapter).await?.get(index).cloned().ok_or(Error::NotFound)?;
        match self.sources.image(&reference).await {
            Ok(bytes) => Ok(bytes),
            Err(_) => {
                // Many sites hand out page addresses that expire, so ask for new ones once.
                self.forget_pages(chapter);
                let reference = self.page_refs(chapter).await?.get(index).cloned().ok_or(Error::NotFound)?;
                self.sources.image(&reference).await
            }
        }
    }

    pub fn queue_downloads(&self, chapters: &[i64]) -> Result<()> {
        self.lib.queue_downloads(chapters)?;
        self.queue.notify_one();
        (self.notify)(Event::Downloads { chapter_id: None });
        Ok(())
    }

    pub fn cancel_downloads(&self, chapters: &[i64]) -> Result<()> {
        self.lib.cancel_downloads(chapters)?;
        (self.notify)(Event::Downloads { chapter_id: None });
        Ok(())
    }

    /// Works through the queue for as long as the app is open.
    pub async fn run_downloads(&self) {
        loop {
            match self.lib.next_download() {
                Ok(Some(chapter)) => {
                    if let Err(e) = self.download(chapter).await {
                        tracing::warn!("download of chapter {chapter} failed: {e}");
                        if let Err(e) = self.lib.fail_download(chapter, e.code()) {
                            tracing::error!("could not record the failure: {e}");
                            tokio::time::sleep(Duration::from_secs(5)).await;
                        }
                    }
                    (self.notify)(Event::Downloads { chapter_id: Some(chapter) });
                }
                Ok(None) => self.queue.notified().await,
                Err(e) => {
                    tracing::error!("could not read the download queue: {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn download(&self, chapter: i64) -> Result<()> {
        let total = self.page_refs(chapter).await?.len();
        if total == 0 {
            return Err(Error::Source("this chapter has no pages".into()));
        }
        let mut pages = Vec::with_capacity(total);
        for i in 0..total {
            if !self.lib.update_download(chapter, i, total)? {
                return Ok(()); // Cancelled.
            }
            (self.notify)(Event::Downloads { chapter_id: None });
            let mut attempt = 0;
            let bytes = loop {
                match self.online_page(chapter, i).await {
                    Ok(bytes) => break bytes,
                    Err(e) if attempt >= 2 => return Err(e),
                    Err(_) => {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_secs(attempt * 2)).await;
                    }
                }
            };
            let ext = sniff_image(&bytes).ok_or_else(|| Error::Source("a page was not an image".into()))?.0;
            pages.push((bytes, ext));
        }
        if !self.lib.update_download(chapter, total, total)? {
            return Ok(());
        }
        let c = self.lib.chapter(chapter)?;
        let manga = self.lib.manga(c.manga_id)?;
        let folder = safe_name(&format!("{} ({})", manga.title, manga.source_name));
        let root = self.lib.files_dir()?;
        let dir = root.join("Manga").join(&folder);
        blocking(move || {
            std::fs::create_dir_all(&dir)?;
            let target = free_path(&dir, &safe_name(&c.name), "cbz");
            comics::write_cbz(&target, &pages)?;
            Ok(target)
        })
        .await
        .and_then(|target| {
            let file = format!("Manga/{folder}/{}", target.file_name().unwrap_or_default().to_string_lossy());
            self.lib.finish_download(chapter, &file, total)
        })?;
        self.forget_pages(chapter);
        Ok(())
    }

    /// Whether it is time for the automatic check: more than 12 hours since the last one, and something to check.
    pub fn check_is_due(&self) -> Result<bool> {
        let last = self.lib.setting("last_check")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        Ok(now() - last > 12 * 3600 && !self.lib.followed_manga()?.is_empty())
    }

    /// Looks for new chapters of everything in the library that comes from a source.
    pub async fn check_for_chapters(&self) -> Result<()> {
        if self.checking.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let result = self.check_all().await;
        self.checking.store(false, Ordering::SeqCst);
        result
    }

    async fn check_all(&self) -> Result<()> {
        let manga = self.lib.followed_manga()?;
        let total = manga.len();
        let (done, new, failed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        (self.notify)(Event::Checking { done: 0, total });
        futures_util::stream::iter(manga)
            // A few at a time, so no website gets hammered.
            .for_each_concurrent(3, |(id, title)| {
                let (done, new, failed) = (&done, &new, &failed);
                async move {
                    match self.fetch(id, false).await {
                        Ok(n) => new.fetch_add(n, Ordering::Relaxed),
                        Err(e) => {
                            tracing::warn!("could not check {title}: {e}");
                            failed.fetch_add(1, Ordering::Relaxed)
                        }
                    };
                    (self.notify)(Event::Checking { done: done.fetch_add(1, Ordering::Relaxed) + 1, total });
                }
            })
            .await;
        let (new_chapters, failed) = (new.into_inner(), failed.into_inner());
        // If nothing could be reached, try again next time the app opens.
        if total == 0 || failed < total {
            self.lib.set_setting("last_check", Some(&now().to_string()))?;
        }
        (self.notify)(Event::Checked { new_chapters, failed });
        Ok(())
    }

    pub fn is_checking(&self) -> bool {
        self.checking.load(Ordering::SeqCst)
    }
}

impl Library {
    /// Whether the reader wants to see nothing 18+ in sources.
    pub fn hides_adult(&self) -> Result<bool> {
        Ok(self.setting("hide_adult")?.as_deref() == Some("yes"))
    }

    fn remember_tags(&self, source: &str, key: &str, title: &str, tags: &[String]) -> Result<()> {
        let adult = match Verdict::of(title, tags) {
            Verdict::Fine => Some(false),
            Verdict::Adult => Some(true),
            Verdict::Unsaid => None,
        };
        self.db().execute(
            "INSERT INTO looked_at VALUES (?1, ?2, ?3, ?4) ON CONFLICT (source_id, key) DO UPDATE SET adult = ?3, at = ?4",
            params![source, key, adult, now()],
        )?;
        Ok(())
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::{library, TestLibrary};
    use crate::manga::{ChapterDetails, MangaDetails};
    use crate::samples::page_png;
    use crate::sources::{BrowseItem, BrowsePage, FetchedManga, GenreGroup, Source};
    use async_trait::async_trait;

    #[derive(Default)]
    struct FakeSite {
        chapters: AtomicUsize,
        page_lists: AtomicUsize,
        broken: AtomicBool,
        /// What the site has, with the tags on each page. Two plain ones if it's empty.
        shelf: Mutex<Vec<(&'static str, &'static [&'static str])>>,
        /// The site can leave out 18+ titles itself, but only knows about these.
        own_filter: Mutex<Option<&'static [&'static str]>>,
        looks: AtomicUsize,
    }

    #[async_trait]
    impl Sources for FakeSite {
        async fn list(&self) -> Result<Vec<Source>> {
            let source = |id: &str, rating| Source {
                id: id.into(),
                name: id.into(),
                lang: "en".into(),
                rating,
                all_adult: id == "18",
                has_latest: true,
                icon: "".into(),
            };
            Ok(vec![source("7", Rating::Mixed), source("1", Rating::Everyone), source("18", Rating::Mixed)])
        }
        async fn genres(&self, _: &str) -> Result<Genres> {
            let group = |name: &str, genres: &[&str]| GenreGroup { name: name.into(), genres: genres.iter().map(|g| g.to_string()).collect() };
            Ok(Genres { groups: vec![group("Genre", &["Action", "Smut", "Drama"]), group("18+", &["Hentai"])], latest: true, search: true })
        }
        async fn browse(&self, _: &str, _: BrowseKind, _: &str, _: Option<&str>, _: u32, clean: bool) -> Result<BrowsePage> {
            let item = |key: &str| BrowseItem { key: key.into(), title: key.into(), thumbnail: None, adult: key.contains("marked") };
            let shelf = self.shelf.lock().unwrap();
            if shelf.is_empty() {
                return Ok(BrowsePage { items: vec![item("/a"), item("/b")], has_next: true, clean: false });
            }
            let own = self.own_filter.lock().unwrap().filter(|_| clean);
            let items = shelf.iter().filter(|(key, _)| !own.is_some_and(|o| o.contains(key))).map(|(key, _)| item(key)).collect();
            Ok(BrowsePage { items, has_next: true, clean: own.is_some() })
        }
        async fn tags(&self, manga: &MangaRef) -> Result<Vec<String>> {
            self.looks.fetch_add(1, Ordering::SeqCst);
            if self.broken.load(Ordering::SeqCst) {
                return Err(Error::SiteCheck("site.example".into()));
            }
            let shelf = self.shelf.lock().unwrap();
            Ok(shelf.iter().find(|(key, _)| *key == manga.key).unwrap().1.iter().map(|t| t.to_string()).collect())
        }
        async fn fetch(&self, _: &MangaRef) -> Result<FetchedManga> {
            if self.broken.load(Ordering::SeqCst) {
                return Err(Error::Network("down".into()));
            }
            let chapters = (1..=self.chapters.load(Ordering::SeqCst))
                .map(|n| ChapterDetails { key: format!("/c/{n}"), name: format!("Chapter {n}: What/Now?"), ..Default::default() })
                .collect();
            let details = MangaDetails { title: "Series".into(), author: "Someone".into(), genres: vec!["Drama".into()], ..Default::default() };
            Ok(FetchedManga { details, chapters, thumbnail: Some("cover".into()) })
        }
        async fn pages(&self, _: &MangaRef, _: &str) -> Result<Vec<String>> {
            let list = self.page_lists.fetch_add(1, Ordering::SeqCst);
            Ok((1..=3).map(|p| format!("{list}:{p}")).collect())
        }
        async fn image(&self, reference: &str) -> Result<Vec<u8>> {
            if self.broken.load(Ordering::SeqCst) || reference.starts_with("0:") {
                return Err(Error::Source("expired".into())); // The first list of addresses has always expired.
            }
            Ok(page_png(reference.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(0), [90, 90, 90]))
        }
    }

    fn setup(chapters: usize) -> (TestLibrary, Arc<FakeSite>, Arc<Online>, i64) {
        let t = library();
        let site = Arc::new(FakeSite { chapters: chapters.into(), ..Default::default() });
        let lib = Arc::new(Library::open(&t.dir.path().join("data"), &t.dir.path().join("files")).unwrap());
        let online = Arc::new(Online::new(lib, site.clone(), |_| {}));
        let id = t.lib.remember_manga("7", "Site", "/a", "Series").unwrap();
        t.lib.set_in_library(id, true, false).unwrap();
        (t, site, online, id)
    }

    #[tokio::test]
    async fn browsing_shows_what_is_already_in_the_library() {
        let (_t, _, online, _) = setup(1);
        let page = online.browse("7", BrowseKind::Popular, "", None, 1).await.unwrap();
        assert_eq!(page.items.iter().map(|i| i.in_library).collect::<Vec<_>>(), [true, false]);
    }

    const SHELF: &[(&str, &[&str])] =
        &[("/fine", &["Action", "Mature"]), ("/adult", &["Romance", "Smut"]), ("/marked", &["Action"]), ("/untagged", &[]), ("/drama", &["Drama"])];

    async fn seen(online: &Online, source: &str) -> (Vec<(String, bool)>, usize) {
        let page = online.browse(source, BrowseKind::Popular, "", None, 1).await.unwrap();
        (page.items.into_iter().map(|i| (i.key, i.unknown)).collect(), page.unsaid)
    }
    fn keys(of: &[(&str, bool)]) -> Vec<(String, bool)> {
        of.iter().map(|(key, unknown)| (key.to_string(), *unknown)).collect()
    }

    #[tokio::test]
    async fn nothing_is_hidden_or_looked_at_unless_asked_for() {
        let (_t, site, online, _) = setup(1);
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        *site.own_filter.lock().unwrap() = Some(&["/adult"]);
        assert_eq!(seen(&online, "7").await, (keys(&SHELF.iter().map(|s| (s.0, false)).collect::<Vec<_>>()), 0));
        assert_eq!(seen(&online, "18").await.0.len(), 5);
        assert_eq!(site.looks.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn titles_are_looked_at_once_before_they_are_shown() {
        let (t, site, online, _) = setup(1);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        // Already marked in the list itself, so there's no need to look.
        assert_eq!(seen(&online, "7").await, (keys(&[("/fine", true), ("/adult", true), ("/untagged", true), ("/drama", true)]), 0));

        assert_eq!(online.look_at("7", "/fine", "Fine").await.unwrap(), Verdict::Fine);
        assert_eq!(online.look_at("7", "/adult", "Adult").await.unwrap(), Verdict::Adult);
        assert_eq!(online.look_at("7", "/untagged", "Untagged").await.unwrap(), Verdict::Unsaid);
        assert_eq!(online.look_at("7", "/drama", "Drama [R-18]").await.unwrap(), Verdict::Adult, "its title says so");
        assert_eq!(seen(&online, "7").await, (keys(&[("/fine", false)]), 1));

        // The answers belong to this source, and don't last forever.
        assert_eq!(seen(&online, "1").await.0.len(), 4);
        t.lib.db().execute("UPDATE looked_at SET at = at - ?", [LOOK_AGAIN + 1]).unwrap();
        assert_eq!(seen(&online, "7").await.0, keys(&[("/fine", true), ("/adult", true), ("/untagged", true), ("/drama", true)]));
    }

    #[tokio::test]
    async fn a_title_that_cannot_be_looked_at_stays_unknown() {
        let (t, site, online, _) = setup(1);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        site.broken.store(true, Ordering::SeqCst);
        assert_eq!(online.look_at("7", "/adult", "Adult").await.unwrap_err().code(), "site_check");
        assert!(seen(&online, "7").await.0.contains(&("/adult".into(), true)));
    }

    #[tokio::test]
    async fn a_site_and_its_tags_both_have_a_say() {
        let (t, site, online, _) = setup(1);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        *site.own_filter.lock().unwrap() = Some(&["/fine"]);
        // Not marked by the site, but known from its page.
        online.look_at("7", "/adult", "Adult").await.unwrap();
        assert_eq!(seen(&online, "7").await, (keys(&[("/untagged", false), ("/drama", false)]), 0));
    }

    #[tokio::test]
    async fn sources_for_everyone_are_believed_and_adult_ones_stay_empty() {
        let (t, site, online, _) = setup(1);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        assert_eq!(online.look_at("1", "/untagged", "Untagged").await.unwrap(), Verdict::Fine);
        assert_eq!(online.look_at("1", "/adult", "Adult").await.unwrap(), Verdict::Adult, "but not blindly");
        assert_eq!(seen(&online, "1").await, (keys(&[("/fine", true), ("/untagged", false), ("/drama", true)]), 0));
        let page = online.browse("18", BrowseKind::Popular, "", None, 1).await.unwrap();
        assert!(page.items.is_empty() && !page.has_next);
    }

    #[tokio::test]
    async fn adult_genres_are_left_out_too() {
        let (t, site, online, _) = setup(1);
        *site.shelf.lock().unwrap() = SHELF.to_vec();
        let genres = || async { online.genres("7").await.unwrap().groups.into_iter().map(|g| g.genres).collect::<Vec<_>>() };
        assert_eq!(genres().await, [vec!["Action", "Smut", "Drama"], vec!["Hentai"]]);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        assert_eq!(genres().await, [["Action", "Drama"]]);
        let count = |genre| online.browse("7", BrowseKind::Popular, "", Some(genre), 1);
        assert_eq!(count("Smut").await.unwrap().items.len(), 0);
        assert_eq!(count("Drama").await.unwrap().items.len(), 4);
    }

    #[tokio::test]
    async fn opening_a_manga_counts_as_looking_at_it() {
        let (t, site, online, id) = setup(1);
        t.lib.set_setting("hide_adult", Some("yes")).unwrap();
        online.refresh(id).await.unwrap();
        assert_eq!(seen(&online, "7").await.0, keys(&[("/a", false), ("/b", true)]));
        assert_eq!(site.looks.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn refreshing_saves_details_and_renews_expired_pages() {
        let (t, site, online, id) = setup(2);
        assert_eq!(online.refresh(id).await.unwrap(), 0);
        let manga = t.lib.manga(id).unwrap();
        assert_eq!((manga.author.as_str(), manga.chapters, manga.cover.is_some()), ("Someone", 2, true));
        let chapter = t.lib.chapters(id).unwrap()[0].id;
        assert_eq!(online.page_count(chapter).await.unwrap(), 3);
        assert_eq!(online.page(chapter, 1).await.unwrap(), (page_png(2, [90, 90, 90]), "image/png"));
        assert_eq!(site.page_lists.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_manga_without_chapters_still_has_details() {
        let (t, site, online, id) = setup(0);
        online.refresh(id).await.unwrap();
        assert_eq!((t.lib.manga(id).unwrap().genres, t.lib.chapters(id).unwrap().len()), (vec!["Drama".to_string()], 0));
        site.chapters.store(2, Ordering::SeqCst);
        online.refresh(id).await.unwrap();
        site.chapters.store(0, Ordering::SeqCst);
        online.refresh(id).await.unwrap();
        assert_eq!(t.lib.chapters(id).unwrap().len(), 2, "the ones known before stay");
    }

    #[tokio::test]
    async fn only_refreshing_by_hand_replaces_the_cover() {
        let (t, _, online, id) = setup(1);
        t.lib.set_manga_cover(id, &page_png(9, [10, 200, 10])).unwrap();
        let cover = || t.lib.cover_bytes(&t.lib.manga(id).unwrap().cover.unwrap()).unwrap();
        let wrong = cover();
        online.check_for_chapters().await.unwrap();
        assert_eq!(cover(), wrong);
        online.refresh(id).await.unwrap();
        assert_ne!(cover(), wrong);
    }

    #[tokio::test]
    async fn downloaded_chapters_work_without_the_source() {
        let (t, site, online, id) = setup(1);
        online.refresh(id).await.unwrap();
        let chapter = t.lib.chapters(id).unwrap()[0].id;
        online.queue_downloads(&[chapter]).unwrap();
        let worker = tokio::spawn({
            let online = online.clone();
            async move { online.run_downloads().await }
        });
        for _ in 0..200 {
            if t.lib.chapter(chapter).unwrap().downloaded {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        worker.abort();
        site.broken.store(true, Ordering::SeqCst);
        assert!(t.lib.downloads().unwrap().is_empty());
        assert_eq!(online.page_count(chapter).await.unwrap(), 3);
        assert_eq!(online.page(chapter, 2).await.unwrap().0, page_png(3, [90, 90, 90]));
        assert!(t.lib.files_dir().unwrap().join("Manga/Series (Site)/Chapter 1 What Now.cbz").exists());
    }

    #[tokio::test]
    async fn checking_finds_new_chapters_and_waits_twelve_hours() {
        let (t, site, online, id) = setup(2);
        online.refresh(id).await.unwrap();
        assert!(online.check_is_due().unwrap());

        site.broken.store(true, Ordering::SeqCst);
        online.check_for_chapters().await.unwrap();
        assert!(online.check_is_due().unwrap(), "a check that reached nothing doesn't count");

        site.broken.store(false, Ordering::SeqCst);
        site.chapters.store(4, Ordering::SeqCst);
        online.check_for_chapters().await.unwrap();
        assert_eq!(t.lib.updates().unwrap().len(), 2);
        assert!(!online.check_is_due().unwrap());
        t.lib.set_setting("last_check", Some(&(now() - 13 * 3600).to_string())).unwrap();
        assert!(online.check_is_due().unwrap());
    }
}
