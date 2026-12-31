//! The Books half of the library.

use crate::epub::{Epub, SpineItem, TocEntry};
use crate::error::{Error, Result};
use crate::library::Library;
use crate::util::{free_path, now, safe_name};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub author: String,
    pub series: String,
    pub series_index: Option<f64>,
    pub language: String,
    pub cover: Option<String>,
    pub added_at: i64,
    pub percent: f64,
    pub finished: bool,
    pub read_at: Option<i64>,
    pub shelves: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BookEdit {
    pub title: String,
    pub author: String,
    pub series: String,
    pub series_index: Option<f64>,
}

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    pub added: Vec<i64>,
    pub duplicates: usize,
    pub failed: Vec<ImportFailure>,
}

#[derive(Debug, Serialize)]
pub struct ImportFailure {
    pub file: String,
    pub code: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bookmark {
    pub id: i64,
    pub spine: i64,
    pub place: i64,
    pub percent: f64,
    pub excerpt: String,
    pub created_at: i64,
}

/// Everything the reading view needs to start.
#[derive(Debug, Serialize)]
pub struct OpenBook {
    pub id: i64,
    pub title: String,
    pub author: String,
    pub language: String,
    pub rtl: bool,
    pub spine: Vec<SpineItem>,
    pub toc: Vec<TocEntry>,
    pub at_spine: i64,
    pub at_place: i64,
    pub bookmarks: Vec<Bookmark>,
}

/// Keeps the book being read open, so each picture and page doesn't reopen the file.
#[derive(Default)]
pub struct OpenBooks(Mutex<Option<(i64, Epub)>>);

impl OpenBooks {
    fn with<T>(&self, lib: &Library, id: i64, f: impl FnOnce(&mut Epub) -> Result<T>) -> Result<T> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|(open, _)| *open != id) {
            *slot = Some((id, Epub::open(&lib.book_path(id)?)?));
        }
        f(&mut slot.as_mut().unwrap().1)
    }

    /// Lets go of the file, which Windows needs before it can be moved or deleted.
    pub fn close(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn open(&self, lib: &Library, id: i64) -> Result<OpenBook> {
        self.close();
        let (title, author, language, at_spine, at_place) = lib
            .db()
            .query_row("SELECT title, author, language, spine, place FROM book WHERE id = ?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?
            .ok_or(Error::NotFound)?;
        let bookmarks = lib.bookmarks(id)?;
        self.with(lib, id, |epub| {
            Ok(OpenBook { id, title, author, language, rtl: epub.rtl, spine: epub.spine.clone(), toc: epub.toc.clone(), at_spine, at_place, bookmarks })
        })
    }

    pub fn resource(&self, lib: &Library, id: i64, path: &str) -> Result<(Vec<u8>, String)> {
        self.with(lib, id, |epub| epub.resource(path))
    }
}

impl Library {
    /// Adds EPUB files, looking inside any folders for more.
    pub fn add_books(&self, paths: &[PathBuf]) -> ImportReport {
        let mut files = Vec::new();
        for path in paths {
            collect_epubs(path, &mut files, 0);
        }
        let mut report = ImportReport::default();
        for file in files {
            match self.add_book(&file) {
                Ok(Some(id)) => report.added.push(id),
                Ok(None) => report.duplicates += 1,
                Err(e) => {
                    tracing::warn!("could not add {}: {e}", file.display());
                    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    report.failed.push(ImportFailure { file: name, code: e.code() });
                }
            }
        }
        report
    }

    /// Copies one EPUB into the library. Returns `None` if the same file is already there.
    fn add_book(&self, source: &Path) -> Result<Option<i64>> {
        let hash = hash_file(source)?;
        let known: Option<i64> = self.db().query_row("SELECT id FROM book WHERE hash = ?", [&hash], |r| r.get(0)).optional()?;
        if known.is_some() {
            return Ok(None);
        }
        let mut epub = Epub::open(source)?;
        let mut details = epub.details.clone();
        if details.title.is_empty() {
            details.title = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }

        let dir = self.files_dir()?.join("Books");
        fs::create_dir_all(&dir)?;
        let stem = if details.author.is_empty() { details.title.clone() } else { format!("{} - {}", details.title, details.author) };
        let target = free_path(&dir, &safe_name(&stem), "epub");
        let partial = target.with_extension("part");
        fs::copy(source, &partial)?;
        fs::rename(&partial, &target)?;

        let cover = epub.cover().and_then(|(bytes, ext)| self.save_cover(&format!("book-{}", &hash[..12]), &bytes, &ext));
        let file = format!("Books/{}", target.file_name().unwrap_or_default().to_string_lossy());
        let db = self.db();
        let inserted = db.execute(
            "INSERT INTO book (hash, file, title, author, series, series_index, language, cover, added_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![hash, file, details.title, details.author, details.series, details.series_index, details.language, cover, now()],
        );
        if let Err(e) = inserted {
            drop(db);
            let _ = fs::remove_file(&target);
            self.delete_cover(cover);
            return Err(e.into());
        }
        Ok(Some(db.last_insert_rowid()))
    }

    pub fn books(&self) -> Result<Vec<Book>> {
        let db = self.db();
        let mut shelves: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut q = db.prepare("SELECT book_id, shelf_id FROM book_shelf")?;
        for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (book, shelf) = row?;
            shelves.entry(book).or_default().push(shelf);
        }
        let mut q = db.prepare(
            "SELECT b.id, title, author, series, series_index, language, cover, added_at, percent, finished,
                    (SELECT MAX(read_at) FROM history h WHERE h.book_id = b.id)
             FROM book b ORDER BY title COLLATE NOCASE",
        )?;
        let rows = q.query_map([], |r| {
            let id = r.get(0)?;
            Ok(Book {
                id,
                title: r.get(1)?,
                author: r.get(2)?,
                series: r.get(3)?,
                series_index: r.get(4)?,
                language: r.get(5)?,
                cover: r.get(6)?,
                added_at: r.get(7)?,
                percent: r.get(8)?,
                finished: r.get(9)?,
                read_at: r.get(10)?,
                shelves: shelves.remove(&id).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn book_path(&self, id: i64) -> Result<PathBuf> {
        let file: Option<String> = self.db().query_row("SELECT file FROM book WHERE id = ?", [id], |r| r.get(0)).optional()?;
        let path = self.files_dir()?.join(file.ok_or(Error::NotFound)?);
        if path.exists() {
            Ok(path)
        } else {
            Err(Error::NotFound)
        }
    }

    pub fn edit_book(&self, id: i64, edit: &BookEdit) -> Result<()> {
        let title = edit.title.trim();
        if title.is_empty() {
            return Err(Error::EmptyName);
        }
        self.db().execute(
            "UPDATE book SET title = ?, author = ?, series = ?, series_index = ? WHERE id = ?",
            params![title, edit.author.trim(), edit.series.trim(), edit.series_index, id],
        )?;
        // With better details it may be found on AniList after all.
        self.db().execute("UPDATE anilist SET state = 'new' WHERE book_id = ? AND state = 'unmatched'", [id])?;
        Ok(())
    }

    /// Uses an image file as the cover, or goes back to the book's own cover when `image` is `None`.
    pub fn set_book_cover(&self, id: i64, image: Option<&Path>) -> Result<()> {
        let (bytes, ext) = match image {
            Some(path) => {
                let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                (fs::read(path)?, ext)
            }
            None => Epub::open(&self.book_path(id)?)?.cover().unwrap_or_default(),
        };
        let (hash, old): (String, Option<String>) =
            self.db().query_row("SELECT hash, cover FROM book WHERE id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(Error::NotFound)?;
        let new = self.save_cover(&format!("book-{}", &hash[..12]), &bytes, &ext);
        if new.is_none() && image.is_some() {
            return Err(Error::Other("that image could not be read".into()));
        }
        self.db().execute("UPDATE book SET cover = ? WHERE id = ?", params![new, id])?;
        self.delete_cover(old);
        Ok(())
    }

    /// Sends Shoka's copy to the Recycle Bin and forgets the book.
    pub fn remove_book(&self, id: i64) -> Result<()> {
        self.remove_book_with(id, |path| trash::delete(path).map_err(|e| Error::Other(e.to_string())))
    }

    fn remove_book_with(&self, id: i64, discard: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let cover: Option<String> = self.db().query_row("SELECT cover FROM book WHERE id = ?", [id], |r| r.get(0)).optional()?.ok_or(Error::NotFound)?;
        match self.book_path(id) {
            Ok(path) => discard(&path)?,
            Err(Error::NotFound) => {}
            Err(e) => return Err(e),
        }
        self.db().execute("DELETE FROM book WHERE id = ?", [id])?;
        self.delete_cover(cover);
        Ok(())
    }

    pub fn save_book_progress(&self, id: i64, spine: i64, place: i64, percent: f64, finished: bool) -> Result<()> {
        self.db().execute(
            "UPDATE book SET spine = ?, place = ?, percent = ?, finished = ? WHERE id = ?",
            params![spine, place, percent.clamp(0.0, 1.0), finished, id],
        )?;
        self.note_read(None, Some(id))
    }

    pub fn bookmarks(&self, book: i64) -> Result<Vec<Bookmark>> {
        let db = self.db();
        let mut q = db.prepare("SELECT id, spine, place, percent, excerpt, created_at FROM bookmark WHERE book_id = ? ORDER BY spine, place")?;
        let rows = q.query_map([book], |r| {
            Ok(Bookmark { id: r.get(0)?, spine: r.get(1)?, place: r.get(2)?, percent: r.get(3)?, excerpt: r.get(4)?, created_at: r.get(5)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_bookmark(&self, book: i64, spine: i64, place: i64, percent: f64, excerpt: &str) -> Result<i64> {
        let db = self.db();
        db.execute(
            "INSERT INTO bookmark (book_id, spine, place, percent, excerpt, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![book, spine, place, percent, excerpt, now()],
        )?;
        Ok(db.last_insert_rowid())
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        self.db().execute("DELETE FROM bookmark WHERE id = ?", [id])?;
        Ok(())
    }
}

fn collect_epubs(path: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    let is_epub = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    if path.is_file() {
        // A file picked directly is always tried, so the reader hears why it failed.
        if is_epub || depth == 0 {
            out.push(path.to_path_buf());
        }
    } else if depth < 12 {
        let Ok(entries) = fs::read_dir(path) else { return };
        let mut entries: Vec<PathBuf> = entries.flatten().filter(|e| !e.file_type().is_ok_and(|t| t.is_symlink())).map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            collect_epubs(&entry, out, depth + 1);
        }
    }
}

fn hash_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::testing::library;
    use crate::library::GroupKind;
    use crate::samples::{write_epub, Cover, Sample};

    #[test]
    fn adds_a_copy_and_ignores_the_same_file_twice() {
        let t = library();
        let source = t.dir.path().join("download.epub");
        write_epub(&source, &Sample::english());
        let report = t.lib.add_books(&[source.clone(), source.clone()]);
        assert_eq!((report.added.len(), report.duplicates, report.failed.len()), (1, 1, 0));

        fs::remove_file(&source).unwrap();
        let open = OpenBooks::default();
        let book = open.open(&t.lib, report.added[0]).unwrap();
        assert_eq!(book.spine.len(), 3);
        let (page, mime) = open.resource(&t.lib, book.id, &book.spine[0].path).unwrap();
        assert!(!page.is_empty());
        assert_eq!(mime, "application/xhtml+xml");
        assert!(t.lib.files_dir().unwrap().join("Books/The Lantern Keeper - Mara Ellison.epub").exists());
    }

    #[test]
    fn adds_whole_folders_and_reports_what_failed() {
        let t = library();
        let dir = t.dir.path().join("mine/nested");
        fs::create_dir_all(&dir).unwrap();
        write_epub(&dir.join("a.epub"), &Sample::english());
        write_epub(&dir.join("b.EPUB"), &Sample::arabic());
        write_epub(&dir.join("locked.epub"), &Sample { encryption: Some("http://www.w3.org/2001/04/xmlenc#aes128-cbc"), ..Sample::japanese() });
        fs::write(dir.join("notes.txt"), b"skip me").unwrap();
        let report = t.lib.add_books(&[t.dir.path().join("mine")]);
        assert_eq!(report.added.len(), 2);
        assert_eq!(report.failed.len(), 1);
        assert_eq!((report.failed[0].file.as_str(), report.failed[0].code), ("locked.epub", "copy_protected"));
        assert_eq!(fs::read_dir(t.lib.files_dir().unwrap().join("Books")).unwrap().count(), 2);
    }

    #[test]
    fn a_book_can_be_on_several_shelves_and_outlives_them() {
        let t = library();
        let source = t.dir.path().join("a.epub");
        write_epub(&source, &Sample::english());
        let id = t.lib.add_books(&[source]).added[0];
        let a = t.lib.create_group(GroupKind::Shelf, "Fantasy").unwrap();
        let b = t.lib.create_group(GroupKind::Shelf, "To read").unwrap();
        t.lib.set_groups(GroupKind::Shelf, id, &[a, b]).unwrap();
        assert_eq!(t.lib.books().unwrap()[0].shelves.len(), 2);
        t.lib.delete_group(GroupKind::Shelf, a).unwrap();
        assert_eq!(t.lib.books().unwrap()[0].shelves, [b]);
    }

    #[test]
    fn details_and_cover_can_be_changed_and_reset() {
        let t = library();
        let source = t.dir.path().join("a.epub");
        write_epub(&source, &Sample { cover: Cover::None, ..Sample::english() });
        let id = t.lib.add_books(&[source]).added[0];
        assert!(t.lib.books().unwrap()[0].cover.is_none());

        let image = t.dir.path().join("new.png");
        fs::write(&image, crate::samples::cover_png(&Sample::arabic())).unwrap();
        t.lib.set_book_cover(id, Some(&image)).unwrap();
        let name = t.lib.books().unwrap()[0].cover.clone().unwrap();
        assert!(!t.lib.cover_bytes(&name).unwrap().is_empty());
        t.lib.set_book_cover(id, None).unwrap();
        assert!(t.lib.books().unwrap()[0].cover.is_none());
        assert!(t.lib.cover_bytes(&name).is_err());

        let edit = BookEdit { title: " New ".into(), author: "Someone".into(), series: "Set".into(), series_index: Some(1.5) };
        t.lib.edit_book(id, &edit).unwrap();
        let book = &t.lib.books().unwrap()[0];
        assert_eq!((book.title.as_str(), book.series_index), ("New", Some(1.5)));
        assert!(matches!(t.lib.edit_book(id, &BookEdit { title: " ".into(), ..edit }), Err(Error::EmptyName)));
    }

    #[test]
    fn progress_bookmarks_and_history_go_with_the_book() {
        let t = library();
        let source = t.dir.path().join("a.epub");
        write_epub(&source, &Sample::english());
        let id = t.lib.add_books(&[source]).added[0];
        t.lib.save_book_progress(id, 1, 240, 0.4, false).unwrap();
        t.lib.save_book_progress(id, 1, 900, 0.5, false).unwrap();
        t.lib.add_bookmark(id, 1, 900, 0.5, "The lamp").unwrap();
        let open = OpenBooks::default().open(&t.lib, id).unwrap();
        assert_eq!((open.at_spine, open.at_place, open.bookmarks.len()), (1, 900, 1));
        assert_eq!(t.lib.history().unwrap().len(), 1, "one entry per day, not one per page");

        let mut discarded = None;
        t.lib
            .remove_book_with(id, |p| {
                discarded = Some(p.to_path_buf());
                Ok(fs::remove_file(p)?)
            })
            .unwrap();
        assert!(discarded.unwrap().ends_with("The Lantern Keeper - Mara Ellison.epub"));
        assert!(t.lib.books().unwrap().is_empty());
        assert!(t.lib.history().unwrap().is_empty());
    }
}
