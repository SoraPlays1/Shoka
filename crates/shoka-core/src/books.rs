//! Reading Books. What they share with Comics is in `files`.

use crate::epub::{Epub, SpineItem, TocEntry};
use crate::error::{Error, Result};
use crate::files::FileKind;
use crate::library::Library;
use crate::util::now;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::sync::Mutex;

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
            *slot = Some((id, Epub::open(&lib.file_path(FileKind::Book, id)?)?));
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
    pub fn save_book_progress(&self, id: i64, spine: i64, place: i64, percent: f64, finished: bool) -> Result<()> {
        self.db().execute(
            "UPDATE book SET spine = ?, place = ?, percent = ?, finished = ? WHERE id = ?",
            params![spine, place, percent.clamp(0.0, 1.0), finished, id],
        )?;
        self.note_read("book_id", id)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::FileEdit;
    use crate::library::testing::{library, TestLibrary};
    use crate::library::GroupKind;
    use crate::samples::{write_epub, Cover, Sample};
    use std::fs;
    use std::path::PathBuf;

    fn add(t: &TestLibrary, paths: &[PathBuf]) -> crate::files::ImportReport {
        t.lib.add_files(FileKind::Book, paths, |_, _| {})
    }

    #[test]
    fn adds_a_copy_and_ignores_the_same_file_twice() {
        let t = library();
        let source = t.dir.path().join("download.epub");
        write_epub(&source, &Sample::english());
        let report = add(&t, &[source.clone(), source.clone()]);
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
        let report = add(&t, &[t.dir.path().join("mine")]);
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
        let id = add(&t, &[source]).added[0];
        let a = t.lib.create_group(GroupKind::Shelf, "Fantasy").unwrap();
        let b = t.lib.create_group(GroupKind::Shelf, "To read").unwrap();
        t.lib.set_groups(GroupKind::Shelf, id, &[a, b]).unwrap();
        assert_eq!(t.lib.files(FileKind::Book).unwrap()[0].shelves.len(), 2);
        t.lib.delete_group(GroupKind::Shelf, a).unwrap();
        assert_eq!(t.lib.files(FileKind::Book).unwrap()[0].shelves, [b]);
    }

    #[test]
    fn details_and_cover_can_be_changed_and_reset() {
        let t = library();
        let source = t.dir.path().join("a.epub");
        write_epub(&source, &Sample { cover: Cover::None, ..Sample::english() });
        let id = add(&t, &[source]).added[0];
        assert!(t.lib.files(FileKind::Book).unwrap()[0].cover.is_none());

        let image = t.dir.path().join("new.png");
        fs::write(&image, crate::samples::cover_png(&Sample::arabic())).unwrap();
        t.lib.set_file_cover(FileKind::Book, id, Some(&image)).unwrap();
        let name = t.lib.files(FileKind::Book).unwrap()[0].cover.clone().unwrap();
        assert!(!t.lib.cover_bytes(&name).unwrap().is_empty());
        t.lib.set_file_cover(FileKind::Book, id, None).unwrap();
        assert!(t.lib.files(FileKind::Book).unwrap()[0].cover.is_none());
        assert!(t.lib.cover_bytes(&name).is_err());

        let edit = FileEdit { title: " New ".into(), author: "Someone".into(), series: "Set".into(), series_index: Some(1.5) };
        t.lib.edit_file(FileKind::Book, id, &edit).unwrap();
        let book = &t.lib.files(FileKind::Book).unwrap()[0];
        assert_eq!((book.title.as_str(), book.series_index), ("New", Some(1.5)));
        assert!(matches!(t.lib.edit_file(FileKind::Book, id, &FileEdit { title: " ".into(), ..edit }), Err(Error::EmptyName)));
    }

    #[test]
    fn progress_bookmarks_and_history_go_with_the_book() {
        let t = library();
        let source = t.dir.path().join("a.epub");
        write_epub(&source, &Sample::english());
        let id = add(&t, &[source]).added[0];
        t.lib.save_book_progress(id, 1, 240, 0.4, false).unwrap();
        t.lib.save_book_progress(id, 1, 900, 0.5, false).unwrap();
        t.lib.add_bookmark(id, 1, 900, 0.5, "The lamp").unwrap();
        let open = OpenBooks::default().open(&t.lib, id).unwrap();
        assert_eq!((open.at_spine, open.at_place, open.bookmarks.len()), (1, 900, 1));
        assert_eq!(t.lib.history().unwrap().len(), 1, "one entry per day, not one per page");

        let mut discarded = None;
        t.lib
            .remove_file_with(FileKind::Book, id, |p| {
                discarded = Some(p.to_path_buf());
                Ok(fs::remove_file(p)?)
            })
            .unwrap();
        assert!(discarded.unwrap().ends_with("The Lantern Keeper - Mara Ellison.epub"));
        assert!(t.lib.files(FileKind::Book).unwrap().is_empty());
        assert!(t.lib.history().unwrap().is_empty());
    }
}
