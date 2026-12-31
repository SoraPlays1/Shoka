//! Joins the library to sources: opening manga, reading pages, downloading and checking for new chapters.

use crate::comics;
use crate::error::{Error, Result};
use crate::library::Library;
use crate::manga::LOCAL;
use crate::sources::{BrowseKind, MangaRef, Sources};
use crate::util::{free_path, now, safe_name, sniff_image};
use futures_util::StreamExt;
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
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowseEntry {
    pub key: String,
    pub title: String,
    pub thumbnail: Option<String>,
    pub in_library: bool,
}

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

    pub async fn browse(&self, source: &str, kind: BrowseKind, query: &str, page: u32) -> Result<BrowseResult> {
        let result = self.sources.browse(source, kind, query, page).await?;
        let db = self.lib.db();
        let mut known = db.prepare("SELECT EXISTS (SELECT 1 FROM manga WHERE source_id = ? AND key = ? AND in_library)")?;
        let items = result
            .items
            .into_iter()
            .map(|i| {
                let in_library = known.query_row([source, &i.key], |r| r.get(0))?;
                Ok(BrowseEntry { key: i.key, title: i.title, thumbnail: i.thumbnail, in_library })
            })
            .collect::<Result<_>>()?;
        Ok(BrowseResult { items, has_next: result.has_next })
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
        let new = self.lib.save_chapters(id, &fetched.chapters)?;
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

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::{library, TestLibrary};
    use crate::manga::{ChapterDetails, MangaDetails};
    use crate::samples::page_png;
    use crate::sources::{BrowseItem, BrowsePage, FetchedManga, Source};
    use async_trait::async_trait;

    #[derive(Default)]
    struct FakeSite {
        chapters: AtomicUsize,
        page_lists: AtomicUsize,
        broken: AtomicBool,
    }

    #[async_trait]
    impl Sources for FakeSite {
        async fn list(&self) -> Result<Vec<Source>> {
            Ok(vec![])
        }
        async fn browse(&self, _: &str, _: BrowseKind, _: &str, _: u32) -> Result<BrowsePage> {
            let item = |key: &str| BrowseItem { key: key.into(), title: key.into(), thumbnail: None };
            Ok(BrowsePage { items: vec![item("/a"), item("/b")], has_next: true })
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
        let page = online.browse("7", BrowseKind::Popular, "", 1).await.unwrap();
        assert_eq!(page.items.iter().map(|i| i.in_library).collect::<Vec<_>>(), [true, false]);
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
