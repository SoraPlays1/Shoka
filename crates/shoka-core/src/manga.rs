//! The Manga half of the library, for both local files and manga from sources.

use crate::comics;
use crate::error::{Error, Result};
use crate::library::Library;
use crate::util::{chapter_number, now};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The `source_id` of manga read from the reader's own folder.
pub const LOCAL: &str = "local";

#[derive(Debug, Clone, Serialize)]
pub struct Manga {
    pub id: i64,
    pub source_id: String,
    pub source_name: String,
    pub key: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub status: String,
    pub genres: Vec<String>,
    pub cover: Option<String>,
    pub in_library: bool,
    pub added_at: Option<i64>,
    pub refreshed_at: Option<i64>,
    pub reading_mode: Option<String>,
    pub chapters: i64,
    pub unread: i64,
    pub downloaded: i64,
    pub read_at: Option<i64>,
    pub categories: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chapter {
    pub id: i64,
    pub manga_id: i64,
    pub key: String,
    pub name: String,
    pub number: Option<f64>,
    pub scanlator: String,
    pub uploaded_at: Option<i64>,
    pub found_at: Option<i64>,
    pub last_page: i64,
    pub page_count: Option<i64>,
    pub read: bool,
    pub downloaded: bool,
    /// `queued`, `running` or `failed` while it is in the download queue.
    pub download_state: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Update {
    pub manga_id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub chapter: Chapter,
}

#[derive(Debug, Clone, Serialize)]
pub struct Download {
    pub chapter_id: i64,
    pub manga_id: i64,
    pub title: String,
    pub chapter: String,
    pub state: String,
    pub done: i64,
    pub total: i64,
    pub error: Option<String>,
}

/// What a source says about a manga.
#[derive(Debug, Clone, Default)]
pub struct MangaDetails {
    pub title: String,
    pub author: String,
    pub description: String,
    pub status: String,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ChapterDetails {
    pub key: String,
    pub name: String,
    pub number: Option<f64>,
    pub scanlator: String,
    pub uploaded_at: Option<i64>,
}

const MANGA_COLUMNS: &str = "m.id, m.source_id, m.source_name, m.key, m.title, m.author, m.description, m.status, m.genres, m.cover,
    m.in_library, m.added_at, m.refreshed_at, m.reading_mode,
    (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND NOT c.missing),
    (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND NOT c.missing AND NOT c.read),
    (SELECT COUNT(*) FROM chapter c WHERE c.manga_id = m.id AND c.download_path IS NOT NULL),
    (SELECT MAX(h.read_at) FROM history h JOIN chapter c ON c.id = h.chapter_id WHERE c.manga_id = m.id)";

const CHAPTER_COLUMNS: &str = "c.id, c.manga_id, c.key, c.name, c.number, c.scanlator, c.uploaded_at, c.found_at, c.last_page, c.page_count, c.read,
    c.download_path IS NOT NULL, (SELECT d.state FROM download d WHERE d.chapter_id = c.id)";

fn manga_row(r: &Row) -> rusqlite::Result<Manga> {
    Ok(Manga {
        id: r.get(0)?,
        source_id: r.get(1)?,
        source_name: r.get(2)?,
        key: r.get(3)?,
        title: r.get(4)?,
        author: r.get(5)?,
        description: r.get(6)?,
        status: r.get(7)?,
        genres: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
        cover: r.get(9)?,
        in_library: r.get(10)?,
        added_at: r.get(11)?,
        refreshed_at: r.get(12)?,
        reading_mode: r.get(13)?,
        chapters: r.get(14)?,
        unread: r.get(15)?,
        downloaded: r.get(16)?,
        read_at: r.get(17)?,
        categories: Vec::new(),
    })
}

fn chapter_row(r: &Row, at: usize) -> rusqlite::Result<Chapter> {
    Ok(Chapter {
        id: r.get(at)?,
        manga_id: r.get(at + 1)?,
        key: r.get(at + 2)?,
        name: r.get(at + 3)?,
        number: r.get(at + 4)?,
        scanlator: r.get(at + 5)?,
        uploaded_at: r.get(at + 6)?,
        found_at: r.get(at + 7)?,
        last_page: r.get(at + 8)?,
        page_count: r.get(at + 9)?,
        read: r.get(at + 10)?,
        downloaded: r.get(at + 11)?,
        download_state: r.get(at + 12)?,
    })
}

impl Library {
    pub fn local_manga_dir(&self) -> Result<Option<PathBuf>> {
        Ok(self.setting("local_manga_dir")?.map(PathBuf::from))
    }

    /// Brings the library in line with the local manga folder. Returns how many manga it found.
    ///
    /// Files that have gone are hidden rather than forgotten, so progress survives a rename back or an unplugged drive.
    pub fn scan_local_manga(&self) -> Result<usize> {
        let Some(root) = self.local_manga_dir()? else {
            self.db().execute("UPDATE manga SET missing = 1 WHERE source_id = ?", [LOCAL])?;
            return Ok(0);
        };
        if !root.is_dir() {
            return Err(Error::NotFound);
        }
        let found = comics::scan(&root)?;
        self.db().execute("UPDATE manga SET missing = 1 WHERE source_id = ?", [LOCAL])?;
        for manga in &found {
            let (id, has_cover): (i64, bool) = {
                let db = self.db();
                db.execute(
                    "INSERT INTO manga (source_id, key, title, in_library, added_at) VALUES (?1, ?2, ?3, 1, ?4)
                     ON CONFLICT (source_id, key) DO UPDATE SET missing = 0",
                    params![LOCAL, manga.key, manga.title, now()],
                )?;
                db.query_row("SELECT id, cover IS NOT NULL FROM manga WHERE source_id = ? AND key = ?", [LOCAL, &manga.key], |r| Ok((r.get(0)?, r.get(1)?)))?
            };
            let chapters: Vec<ChapterDetails> = manga
                .chapters
                .iter()
                .map(|c| ChapterDetails { key: c.key.clone(), name: c.name.clone(), number: chapter_number(&c.name), ..Default::default() })
                .collect();
            self.save_chapters(id, &chapters)?;
            if !has_cover {
                let image = match &manga.cover {
                    Some(path) => std::fs::read(path).ok(),
                    None => manga.chapters.iter().find_map(|c| comics::read_page(&root.join(&c.key), 0).ok()).map(|p| p.0),
                };
                if let Some(bytes) = image {
                    self.set_manga_cover(id, &bytes)?;
                }
            }
        }
        Ok(found.len())
    }

    /// Manga in the library, by title.
    pub fn manga_list(&self) -> Result<Vec<Manga>> {
        let db = self.db();
        let mut categories: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut q = db.prepare("SELECT manga_id, category_id FROM manga_category")?;
        for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (manga, category) = row?;
            categories.entry(manga).or_default().push(category);
        }
        let mut q = db.prepare(&format!("SELECT {MANGA_COLUMNS} FROM manga m WHERE in_library AND NOT missing ORDER BY title COLLATE NOCASE"))?;
        let rows = q.query_map([], manga_row)?;
        let mut out = Vec::new();
        for manga in rows {
            let mut manga = manga?;
            manga.categories = categories.remove(&manga.id).unwrap_or_default();
            out.push(manga);
        }
        Ok(out)
    }

    pub fn manga(&self, id: i64) -> Result<Manga> {
        let db = self.db();
        let mut manga = db.query_row(&format!("SELECT {MANGA_COLUMNS} FROM manga m WHERE m.id = ?"), [id], manga_row).optional()?.ok_or(Error::NotFound)?;
        let mut q = db.prepare("SELECT category_id FROM manga_category WHERE manga_id = ?")?;
        manga.categories = q.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(manga)
    }

    /// Chapters in reading order, first to last.
    pub fn chapters(&self, manga: i64) -> Result<Vec<Chapter>> {
        let db = self.db();
        let mut q = db.prepare(&format!("SELECT {CHAPTER_COLUMNS} FROM chapter c WHERE manga_id = ? AND NOT missing ORDER BY position"))?;
        let rows = q.query_map([manga], |r| chapter_row(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn chapter(&self, id: i64) -> Result<Chapter> {
        let db = self.db();
        db.query_row(&format!("SELECT {CHAPTER_COLUMNS} FROM chapter c WHERE c.id = ?"), [id], |r| chapter_row(r, 0)).optional()?.ok_or(Error::NotFound)
    }

    /// Remembers a manga seen while browsing, without adding it to the library.
    pub fn remember_manga(&self, source_id: &str, source_name: &str, key: &str, title: &str) -> Result<i64> {
        let db = self.db();
        db.execute(
            "INSERT INTO manga (source_id, source_name, key, title) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (source_id, key) DO UPDATE SET source_name = ?2",
            [source_id, source_name, key, title],
        )?;
        Ok(db.query_row("SELECT id FROM manga WHERE source_id = ? AND key = ?", [source_id, key], |r| r.get(0))?)
    }

    pub(crate) fn save_details(&self, id: i64, d: &MangaDetails) -> Result<()> {
        self.db().execute(
            "UPDATE manga SET title = COALESCE(NULLIF(?, ''), title), author = ?, description = ?, status = ?, genres = ?, refreshed_at = ? WHERE id = ?",
            params![d.title, d.author, d.description, d.status, serde_json::to_string(&d.genres).unwrap_or_default(), now(), id],
        )?;
        Ok(())
    }

    /// Replaces the chapter list, given first to last, keeping the progress of chapters already known.
    /// Returns how many appeared since the manga was first fetched.
    pub(crate) fn save_chapters(&self, manga: i64, chapters: &[ChapterDetails]) -> Result<usize> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let local: bool = tx.query_row("SELECT source_id = ? FROM manga WHERE id = ?", params![LOCAL, manga], |r| r.get(0))?;
        let first_time = !tx.query_row("SELECT EXISTS (SELECT 1 FROM chapter WHERE manga_id = ?)", [manga], |r| r.get::<_, bool>(0))?;
        // A chapter that has vanished stays available if it was downloaded.
        tx.execute("UPDATE chapter SET missing = download_path IS NULL WHERE manga_id = ?", [manga])?;
        let mut new = 0;
        for (i, c) in chapters.iter().enumerate() {
            let known = tx.execute(
                "UPDATE chapter SET name = ?, number = ?, scanlator = ?, uploaded_at = ?, position = ?, missing = 0 WHERE manga_id = ? AND key = ?",
                params![c.name, c.number, c.scanlator, c.uploaded_at, i as i64, manga, c.key],
            )?;
            if known == 0 {
                let found_at = (!first_time && !local).then(now);
                new += usize::from(found_at.is_some());
                tx.execute(
                    "INSERT INTO chapter (manga_id, key, name, number, scanlator, uploaded_at, position, found_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    params![manga, c.key, c.name, c.number, c.scanlator, c.uploaded_at, i as i64, found_at],
                )?;
            }
        }
        tx.commit()?;
        Ok(new)
    }

    pub(crate) fn set_manga_cover(&self, id: i64, image: &[u8]) -> Result<()> {
        let Some(new) = self.save_cover(&format!("manga-{id}"), image, "") else { return Ok(()) };
        let db = self.db();
        let old: Option<String> = db.query_row("SELECT cover FROM manga WHERE id = ?", [id], |r| r.get(0))?;
        db.execute("UPDATE manga SET cover = ? WHERE id = ?", params![new, id])?;
        drop(db);
        self.delete_cover(old);
        Ok(())
    }

    /// Adds to the library or takes out of it. Reading progress is kept either way, and local files are never touched.
    pub fn set_in_library(&self, id: i64, in_library: bool, delete_downloads: bool) -> Result<()> {
        if in_library {
            self.db().execute("UPDATE manga SET in_library = 1, added_at = ? WHERE id = ? AND NOT in_library", params![now(), id])?;
            return Ok(());
        }
        if delete_downloads {
            for c in self.chapters(id)?.iter().filter(|c| c.downloaded) {
                self.delete_download(c.id)?;
            }
        }
        let db = self.db();
        db.execute("DELETE FROM download WHERE chapter_id IN (SELECT id FROM chapter WHERE manga_id = ?)", [id])?;
        db.execute("DELETE FROM manga_category WHERE manga_id = ?", [id])?;
        db.execute("UPDATE chapter SET found_at = NULL WHERE manga_id = ?", [id])?;
        db.execute("UPDATE manga SET in_library = 0 WHERE id = ?", [id])?;
        Ok(())
    }

    /// Brings back local manga the reader had removed. Returns how many.
    pub fn restore_hidden_local_manga(&self) -> Result<usize> {
        Ok(self.db().execute("UPDATE manga SET in_library = 1, added_at = ? WHERE source_id = ? AND NOT in_library", params![now(), LOCAL])?)
    }

    pub fn set_reading_mode(&self, id: i64, mode: Option<&str>) -> Result<()> {
        self.db().execute("UPDATE manga SET reading_mode = ? WHERE id = ?", params![mode, id])?;
        Ok(())
    }

    pub fn save_chapter_progress(&self, id: i64, page: i64, page_count: i64) -> Result<()> {
        let finished = page_count > 0 && page >= page_count - 1;
        self.db().execute(
            "UPDATE chapter SET last_page = ?1, page_count = ?2, read = read OR ?3 WHERE id = ?4",
            params![page.clamp(0, (page_count - 1).max(0)), page_count, finished, id],
        )?;
        self.note_read(Some(id), None)
    }

    pub fn mark_read(&self, chapters: &[i64], read: bool) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for id in chapters {
            tx.execute("UPDATE chapter SET read = ?1, last_page = 0 WHERE id = ?2", params![read, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Chapters that appeared since their manga was added, newest first.
    pub fn updates(&self) -> Result<Vec<Update>> {
        let db = self.db();
        let mut q = db.prepare(&format!(
            "SELECT m.id, m.title, m.cover, {CHAPTER_COLUMNS} FROM chapter c JOIN manga m ON m.id = c.manga_id
             WHERE c.found_at IS NOT NULL AND m.in_library AND NOT c.missing ORDER BY c.found_at DESC, m.title, c.position DESC LIMIT 300"
        ))?;
        let rows = q.query_map([], |r| Ok(Update { manga_id: r.get(0)?, title: r.get(1)?, cover: r.get(2)?, chapter: chapter_row(r, 3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Library manga that come from a source, for checking for new chapters.
    pub(crate) fn followed_manga(&self) -> Result<Vec<(i64, String)>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id, title FROM manga WHERE in_library AND source_id <> ? ORDER BY title COLLATE NOCASE")?;
        let rows = q.query_map([LOCAL], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The file or folder holding a chapter's pages, if they are on this computer.
    pub fn chapter_file(&self, id: i64) -> Result<Option<PathBuf>> {
        let (source, key, download): (String, String, Option<String>) = self
            .db()
            .query_row("SELECT m.source_id, c.key, c.download_path FROM chapter c JOIN manga m ON m.id = c.manga_id WHERE c.id = ?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?
            .ok_or(Error::NotFound)?;
        if source == LOCAL {
            let path = self.local_manga_dir()?.ok_or(Error::NotFound)?.join(key);
            return if path.exists() { Ok(Some(path)) } else { Err(Error::NotFound) };
        }
        let path = download.map(|d| self.files_dir().map(|dir| dir.join(d))).transpose()?;
        // If someone deleted the file by hand, fall back to reading it from the source.
        Ok(path.filter(|p| p.exists()))
    }

    pub fn queue_downloads(&self, chapters: &[i64]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for id in chapters {
            tx.execute(
                "INSERT INTO download (chapter_id, queued_at)
                 SELECT c.id, ?1 FROM chapter c JOIN manga m ON m.id = c.manga_id WHERE c.id = ?2 AND c.download_path IS NULL AND m.source_id <> ?3
                 ON CONFLICT (chapter_id) DO UPDATE SET state = 'queued', error = NULL, done = 0 WHERE state = 'failed'",
                params![now(), id, LOCAL],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn cancel_downloads(&self, chapters: &[i64]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for id in chapters {
            tx.execute("DELETE FROM download WHERE chapter_id = ?", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn downloads(&self) -> Result<Vec<Download>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT d.chapter_id, m.id, m.title, c.name, d.state, d.done, d.total, d.error
             FROM download d JOIN chapter c ON c.id = d.chapter_id JOIN manga m ON m.id = c.manga_id
             ORDER BY d.state = 'failed', d.state <> 'running', d.queued_at, c.position",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Download {
                chapter_id: r.get(0)?,
                manga_id: r.get(1)?,
                title: r.get(2)?,
                chapter: r.get(3)?,
                state: r.get(4)?,
                done: r.get(5)?,
                total: r.get(6)?,
                error: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn next_download(&self) -> Result<Option<i64>> {
        let db = self.db();
        let next = db
            .query_row(
                "SELECT d.chapter_id FROM download d JOIN chapter c ON c.id = d.chapter_id WHERE d.state <> 'failed' ORDER BY d.queued_at, c.manga_id, c.position LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(next)
    }

    /// Records progress on a queued chapter. Returns false if it has been cancelled.
    pub(crate) fn update_download(&self, chapter: i64, done: usize, total: usize) -> Result<bool> {
        let n = self
            .db()
            .execute("UPDATE download SET state = 'running', done = ?, total = ? WHERE chapter_id = ?", params![done as i64, total as i64, chapter])?;
        Ok(n > 0)
    }

    pub(crate) fn fail_download(&self, chapter: i64, code: &str) -> Result<()> {
        self.db().execute("UPDATE download SET state = 'failed', error = ? WHERE chapter_id = ?", params![code, chapter])?;
        Ok(())
    }

    pub(crate) fn finish_download(&self, chapter: i64, file: &str, pages: usize) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute("UPDATE chapter SET download_path = ?, page_count = ? WHERE id = ?", params![file, pages as i64, chapter])?;
        tx.execute("DELETE FROM download WHERE chapter_id = ?", [chapter])?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_download(&self, chapter: i64) -> Result<()> {
        let file: Option<String> = self.db().query_row("SELECT download_path FROM chapter WHERE id = ?", [chapter], |r| r.get(0)).optional()?.flatten();
        if let Some(file) = file {
            let path = self.files_dir()?.join(file);
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            if let Some(folder) = path.parent().filter(|p| *p != Path::new("")) {
                // Only succeeds once the manga's last download is gone.
                let _ = std::fs::remove_dir(folder);
            }
            self.db().execute("UPDATE chapter SET download_path = NULL WHERE id = ?", [chapter])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::{library, TestLibrary};
    use crate::library::GroupKind;
    use crate::samples;
    use std::fs;

    fn with_local_manga() -> (TestLibrary, PathBuf) {
        let t = library();
        let root = t.dir.path().join("manga");
        let series = root.join("Moon Harbour");
        fs::create_dir_all(series.join("Chapter 10")).unwrap();
        fs::write(series.join("Chapter 10/1.png"), samples::page_png(1, [80, 80, 80])).unwrap();
        samples::write_cbz(&series.join("Chapter 1.cbz"), 3, [80, 100, 140]);
        samples::write_cbz(&series.join("Chapter 2.zip"), 4, [80, 100, 140]);
        samples::write_cbz(&root.join("One Shot.cbz"), 5, [140, 100, 80]);
        fs::create_dir_all(root.join("Empty")).unwrap();
        t.lib.set_setting("local_manga_dir", Some(&root.to_string_lossy())).unwrap();
        (t, root)
    }

    #[test]
    fn finds_local_manga_and_reads_it_in_place() {
        let (t, root) = with_local_manga();
        assert_eq!(t.lib.scan_local_manga().unwrap(), 2);
        let list = t.lib.manga_list().unwrap();
        assert_eq!(list.iter().map(|m| (m.title.as_str(), m.chapters)).collect::<Vec<_>>(), [("Moon Harbour", 3), ("One Shot", 1)]);
        assert!(list.iter().all(|m| m.cover.is_some()));
        let chapters = t.lib.chapters(list[0].id).unwrap();
        assert_eq!(chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chapter 1", "Chapter 2", "Chapter 10"]);
        assert_eq!(t.lib.chapter_file(chapters[1].id).unwrap().unwrap(), root.join("Moon Harbour/Chapter 2.zip"));
        assert!(t.lib.updates().unwrap().is_empty());
    }

    #[test]
    fn progress_survives_files_going_away_and_coming_back() {
        let (t, root) = with_local_manga();
        t.lib.scan_local_manga().unwrap();
        let id = t.lib.manga_list().unwrap()[0].id;
        let chapter = t.lib.chapters(id).unwrap()[0].id;
        t.lib.save_chapter_progress(chapter, 1, 3).unwrap();
        assert!(!t.lib.chapter(chapter).unwrap().read);
        t.lib.save_chapter_progress(chapter, 2, 3).unwrap();
        assert!(t.lib.chapter(chapter).unwrap().read, "reaching the last page marks it read");

        fs::rename(root.join("Moon Harbour"), t.dir.path().join("away")).unwrap();
        t.lib.scan_local_manga().unwrap();
        assert_eq!(t.lib.manga_list().unwrap().len(), 1);
        fs::rename(t.dir.path().join("away"), root.join("Moon Harbour")).unwrap();
        t.lib.scan_local_manga().unwrap();
        assert_eq!(t.lib.manga_list().unwrap()[0].unread, 2);
    }

    #[test]
    fn removed_local_manga_stays_hidden_until_restored() {
        let (t, root) = with_local_manga();
        t.lib.scan_local_manga().unwrap();
        let id = t.lib.manga_list().unwrap()[1].id;
        t.lib.set_in_library(id, false, true).unwrap();
        t.lib.scan_local_manga().unwrap();
        assert_eq!(t.lib.manga_list().unwrap().len(), 1);
        assert!(root.join("One Shot.cbz").exists(), "removing never deletes the reader's own files");
        assert_eq!(t.lib.restore_hidden_local_manga().unwrap(), 1);
        assert_eq!(t.lib.manga_list().unwrap().len(), 2);
    }

    #[test]
    fn only_later_chapters_count_as_updates() {
        let t = library();
        let id = t.lib.remember_manga("7", "Test", "/m/1", "Series").unwrap();
        t.lib.set_in_library(id, true, false).unwrap();
        let chapter = |n: i64| ChapterDetails { key: format!("/c/{n}"), name: format!("Chapter {n}"), ..Default::default() };
        assert_eq!(t.lib.save_chapters(id, &[chapter(1), chapter(2)]).unwrap(), 0);
        t.lib.mark_read(&[t.lib.chapters(id).unwrap()[0].id], true).unwrap();
        assert_eq!(t.lib.save_chapters(id, &[chapter(1), chapter(2), chapter(3)]).unwrap(), 1);
        let updates = t.lib.updates().unwrap();
        assert_eq!((updates.len(), updates[0].chapter.name.as_str()), (1, "Chapter 3"));
        assert_eq!(t.lib.manga(id).unwrap().unread, 2);
    }

    #[test]
    fn removing_from_the_library_keeps_progress_and_asks_about_downloads() {
        let t = library();
        let id = t.lib.remember_manga("7", "Test", "/m/1", "Series").unwrap();
        t.lib.set_in_library(id, true, false).unwrap();
        let category = t.lib.create_group(GroupKind::Category, "Weekly").unwrap();
        t.lib.set_groups(GroupKind::Category, id, &[category]).unwrap();
        t.lib.save_chapters(id, &[ChapterDetails { key: "1".into(), name: "1".into(), ..Default::default() }]).unwrap();
        let chapter = t.lib.chapters(id).unwrap()[0].id;
        t.lib.save_chapter_progress(chapter, 4, 9).unwrap();
        let folder = t.lib.files_dir().unwrap().join("Manga/Series");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("1.cbz"), b"x").unwrap();
        t.lib.finish_download(chapter, "Manga/Series/1.cbz", 9).unwrap();

        t.lib.set_in_library(id, false, false).unwrap();
        assert!(folder.join("1.cbz").exists());
        assert!(t.lib.manga_list().unwrap().is_empty());
        t.lib.set_in_library(id, true, false).unwrap();
        assert_eq!(t.lib.chapters(id).unwrap()[0].last_page, 4);
        t.lib.set_in_library(id, false, true).unwrap();
        assert!(!folder.exists());
        assert!(!t.lib.chapters(id).unwrap()[0].downloaded);
    }

    #[test]
    fn download_queue_runs_in_order_and_retries_failures() {
        let t = library();
        let id = t.lib.remember_manga("7", "Test", "/m/1", "Series").unwrap();
        let list: Vec<_> = (1..=2).map(|n| ChapterDetails { key: n.to_string(), name: n.to_string(), ..Default::default() }).collect();
        t.lib.save_chapters(id, &list).unwrap();
        let ids: Vec<i64> = t.lib.chapters(id).unwrap().iter().map(|c| c.id).collect();
        t.lib.queue_downloads(&[ids[1], ids[0]]).unwrap();
        assert_eq!(t.lib.next_download().unwrap(), Some(ids[0]));
        t.lib.fail_download(ids[0], "network").unwrap();
        assert_eq!(t.lib.next_download().unwrap(), Some(ids[1]));
        t.lib.queue_downloads(&[ids[0]]).unwrap();
        assert_eq!(t.lib.next_download().unwrap(), Some(ids[0]));
        t.lib.cancel_downloads(&ids).unwrap();
        assert_eq!(t.lib.next_download().unwrap(), None);
        assert!(!t.lib.update_download(ids[0], 1, 5).unwrap());
    }
}
