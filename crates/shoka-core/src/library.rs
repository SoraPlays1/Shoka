//! The library database and the folders that belong to it.

use crate::error::{Error, Result};
use crate::util::now;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE manga (
    id INTEGER PRIMARY KEY,
    source_id TEXT NOT NULL,
    source_name TEXT NOT NULL DEFAULT '',
    key TEXT NOT NULL,
    title TEXT NOT NULL,
    author TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'unknown',
    genres TEXT NOT NULL DEFAULT '[]',
    cover TEXT,
    in_library INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER,
    refreshed_at INTEGER,
    reading_mode TEXT,
    missing INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source_id, key)
);
CREATE TABLE chapter (
    id INTEGER PRIMARY KEY,
    manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    name TEXT NOT NULL,
    number REAL,
    scanlator TEXT NOT NULL DEFAULT '',
    uploaded_at INTEGER,
    position INTEGER NOT NULL,
    -- Set only for chapters that appeared after the manga was first fetched.
    found_at INTEGER,
    last_page INTEGER NOT NULL DEFAULT 0,
    page_count INTEGER,
    read INTEGER NOT NULL DEFAULT 0,
    download_path TEXT,
    missing INTEGER NOT NULL DEFAULT 0,
    UNIQUE (manga_id, key)
);
CREATE TABLE category (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE manga_category (
    manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    PRIMARY KEY (manga_id, category_id)
);
CREATE TABLE download (
    chapter_id INTEGER PRIMARY KEY REFERENCES chapter(id) ON DELETE CASCADE,
    state TEXT NOT NULL DEFAULT 'queued',
    done INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    queued_at INTEGER NOT NULL
);

CREATE TABLE book (
    id INTEGER PRIMARY KEY,
    hash TEXT NOT NULL UNIQUE,
    file TEXT NOT NULL,
    title TEXT NOT NULL,
    author TEXT NOT NULL DEFAULT '',
    series TEXT NOT NULL DEFAULT '',
    series_index REAL,
    language TEXT NOT NULL DEFAULT '',
    cover TEXT,
    added_at INTEGER NOT NULL,
    spine INTEGER NOT NULL DEFAULT 0,
    place INTEGER NOT NULL DEFAULT 0,
    percent REAL NOT NULL DEFAULT 0,
    finished INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE shelf (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE book_shelf (
    book_id INTEGER NOT NULL REFERENCES book(id) ON DELETE CASCADE,
    shelf_id INTEGER NOT NULL REFERENCES shelf(id) ON DELETE CASCADE,
    PRIMARY KEY (book_id, shelf_id)
);
CREATE TABLE bookmark (
    id INTEGER PRIMARY KEY,
    book_id INTEGER NOT NULL REFERENCES book(id) ON DELETE CASCADE,
    spine INTEGER NOT NULL,
    place INTEGER NOT NULL,
    percent REAL NOT NULL,
    excerpt TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);

-- One row per chapter or book per day it was read.
CREATE TABLE history (
    id INTEGER PRIMARY KEY,
    chapter_id INTEGER REFERENCES chapter(id) ON DELETE CASCADE,
    book_id INTEGER REFERENCES book(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    read_at INTEGER NOT NULL,
    UNIQUE (chapter_id, day),
    UNIQUE (book_id, day),
    CHECK ((chapter_id IS NULL) <> (book_id IS NULL))
);
CREATE INDEX history_read_at ON history(read_at);
CREATE INDEX chapter_found_at ON chapter(found_at) WHERE found_at IS NOT NULL;
",
    "
-- What Shoka has put on the reader's AniList list. Empty while no account is linked.
CREATE TABLE anilist (
    id INTEGER PRIMARY KEY,
    manga_id INTEGER UNIQUE REFERENCES manga(id) ON DELETE CASCADE,
    book_id INTEGER UNIQUE REFERENCES book(id) ON DELETE CASCADE,
    -- new: waiting to be sent. on: on the list. unmatched: AniList has no sure match. off: here before linking, and not asked for.
    state TEXT NOT NULL,
    media_id INTEGER,
    title TEXT NOT NULL DEFAULT '',
    -- The reading that was last sent.
    started INTEGER NOT NULL DEFAULT 0,
    chapters INTEGER NOT NULL DEFAULT 0,
    volumes INTEGER NOT NULL DEFAULT 0,
    CHECK ((manga_id IS NULL) <> (book_id IS NULL))
);
-- Adding a manga again sends it again, to the same AniList title as before.
CREATE TRIGGER anilist_added_again AFTER UPDATE OF in_library ON manga WHEN NEW.in_library AND NOT OLD.in_library
BEGIN
    UPDATE anilist SET state = 'new' WHERE manga_id = NEW.id;
END;
",
    "
-- What the tags on a manga's own page say, so that each only has to be looked at once in a while.
CREATE TABLE looked_at (
    source_id TEXT NOT NULL,
    key TEXT NOT NULL,
    -- Empty if there are no tags.
    adult INTEGER,
    at INTEGER NOT NULL,
    PRIMARY KEY (source_id, key)
) WITHOUT ROWID;
",
];

pub struct Library {
    db: Mutex<Connection>,
    data_dir: PathBuf,
    default_files_dir: PathBuf,
}

/// A Shelf or a Category.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GroupKind {
    Shelf,
    Category,
}

impl GroupKind {
    fn tables(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            GroupKind::Shelf => ("shelf", "book_shelf", "shelf_id", "book_id"),
            GroupKind::Category => ("category", "manga_category", "category_id", "manga_id"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub kind: &'static str,
    /// The book, or the manga the chapter belongs to.
    pub item_id: i64,
    pub chapter_id: Option<i64>,
    pub title: String,
    pub detail: String,
    pub cover: Option<String>,
    pub percent: f64,
    pub read_at: i64,
}

impl Library {
    /// `data_dir` holds the database and cover thumbnails. `default_files_dir` is where books and
    /// downloads go until the reader picks somewhere else.
    pub fn open(data_dir: &Path, default_files_dir: &Path) -> Result<Library> {
        fs::create_dir_all(data_dir.join("covers"))?;
        let mut db = Connection::open(data_dir.join("library.db"))?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;")?;
        let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = db.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Library { db: Mutex::new(db), data_dir: data_dir.into(), default_files_dir: default_files_dir.into() })
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db().query_row("SELECT value FROM setting WHERE key = ?", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.db().execute("INSERT INTO setting VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [key, v])?,
            None => self.db().execute("DELETE FROM setting WHERE key = ?", [key])?,
        };
        Ok(())
    }

    /// The folder holding copied books and downloaded chapters.
    pub fn files_dir(&self) -> Result<PathBuf> {
        Ok(self.setting("files_dir")?.map(PathBuf::from).unwrap_or_else(|| self.default_files_dir.clone()))
    }

    /// Moves the library's files to a new folder. Originals are removed only after everything has been copied.
    pub fn move_files_dir(&self, to: &Path) -> Result<()> {
        let from = self.files_dir()?;
        if from == to {
            return Ok(());
        }
        if to.starts_with(&from) {
            return Err(Error::FolderInUse);
        }
        let parts = ["Books", "Manga"];
        if parts.iter().any(|p| to.join(p).exists()) {
            return Err(Error::FolderInUse);
        }
        fs::create_dir_all(to)?;
        let copied = parts.iter().filter(|p| from.join(p).exists()).try_for_each(|p| copy_dir(&from.join(p), &to.join(p)));
        if let Err(e) = copied {
            for p in parts {
                let _ = fs::remove_dir_all(to.join(p));
            }
            return Err(e);
        }
        self.set_setting("files_dir", Some(&to.to_string_lossy()))?;
        for p in parts {
            let _ = fs::remove_dir_all(from.join(p));
        }
        // Only succeeds when nothing else is in there.
        let _ = fs::remove_dir(&from);
        Ok(())
    }

    pub(crate) fn covers_dir(&self) -> PathBuf {
        self.data_dir.join("covers")
    }

    /// Reads a cover thumbnail by the name stored in the database.
    pub fn cover_bytes(&self, name: &str) -> Result<Vec<u8>> {
        if name.contains(['/', '\\', ':']) || name.contains("..") {
            return Err(Error::NotFound);
        }
        fs::read(self.covers_dir().join(name)).map_err(|_| Error::NotFound)
    }

    /// Saves a cover thumbnail and returns its name. The name changes every time so the interface never shows an old one.
    pub(crate) fn save_cover(&self, prefix: &str, bytes: &[u8], ext: &str) -> Option<String> {
        let (bytes, ext) = make_thumbnail(bytes, ext)?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        let name = format!("{prefix}-{stamp:x}.{ext}");
        fs::write(self.covers_dir().join(&name), bytes).ok()?;
        Some(name)
    }

    pub(crate) fn delete_cover(&self, name: Option<String>) {
        if let Some(name) = name {
            let _ = fs::remove_file(self.covers_dir().join(name));
        }
    }

    pub fn groups(&self, kind: GroupKind) -> Result<Vec<Group>> {
        let (table, links, group_col, _) = kind.tables();
        let counted = match kind {
            GroupKind::Shelf => "1",
            GroupKind::Category => "(SELECT in_library AND NOT missing FROM manga WHERE id = l.manga_id)",
        };
        let db = self.db();
        let mut q = db.prepare(&format!(
            "SELECT g.id, g.name, (SELECT COUNT(*) FROM {links} l WHERE l.{group_col} = g.id AND {counted}) FROM {table} g ORDER BY g.name COLLATE NOCASE"
        ))?;
        let rows = q.query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_group(&self, kind: GroupKind, name: &str) -> Result<i64> {
        let name = checked_name(name)?;
        let db = self.db();
        db.execute(&format!("INSERT INTO {} (name) VALUES (?)", kind.tables().0), [name]).map_err(name_taken)?;
        Ok(db.last_insert_rowid())
    }

    pub fn rename_group(&self, kind: GroupKind, id: i64, name: &str) -> Result<()> {
        let name = checked_name(name)?;
        self.db().execute(&format!("UPDATE {} SET name = ? WHERE id = ?", kind.tables().0), params![name, id]).map_err(name_taken)?;
        Ok(())
    }

    /// Deletes the grouping only. What was in it stays in the library.
    pub fn delete_group(&self, kind: GroupKind, id: i64) -> Result<()> {
        self.db().execute(&format!("DELETE FROM {} WHERE id = ?", kind.tables().0), [id])?;
        Ok(())
    }

    /// Puts a book on exactly these shelves, or a manga in exactly these categories.
    pub fn set_groups(&self, kind: GroupKind, item: i64, groups: &[i64]) -> Result<()> {
        let (_, links, group_col, item_col) = kind.tables();
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute(&format!("DELETE FROM {links} WHERE {item_col} = ?"), [item])?;
        for g in groups {
            tx.execute(&format!("INSERT OR IGNORE INTO {links} ({item_col}, {group_col}) VALUES (?, ?)"), [item, *g])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn note_read(&self, chapter: Option<i64>, book: Option<i64>) -> Result<()> {
        let at = now();
        let db = self.db();
        let day: String = db.query_row("SELECT strftime('%Y-%m-%d', ?, 'unixepoch', 'localtime')", [at], |r| r.get(0))?;
        let updated = db.execute("UPDATE history SET read_at = ?1 WHERE day = ?2 AND chapter_id IS ?3 AND book_id IS ?4", params![at, day, chapter, book])?;
        if updated == 0 {
            db.execute("INSERT INTO history (chapter_id, book_id, day, read_at) VALUES (?, ?, ?, ?)", params![chapter, book, day, at])?;
        }
        Ok(())
    }

    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT h.id, 'manga', m.id, c.id, m.title, c.name, m.cover,
                    CASE WHEN c.read THEN 1.0 WHEN c.page_count > 0 THEN (c.last_page + 1.0) / c.page_count ELSE 0 END, h.read_at
             FROM history h JOIN chapter c ON c.id = h.chapter_id JOIN manga m ON m.id = c.manga_id
             UNION ALL
             SELECT h.id, 'book', b.id, NULL, b.title, b.author, b.cover, b.percent, h.read_at
             FROM history h JOIN book b ON b.id = h.book_id
             ORDER BY 9 DESC, 1 DESC LIMIT 500",
        )?;
        let rows = q.query_map([], |r| {
            Ok(HistoryEntry {
                id: r.get(0)?,
                kind: if r.get::<_, String>(1)? == "book" { "book" } else { "manga" },
                item_id: r.get(2)?,
                chapter_id: r.get(3)?,
                title: r.get(4)?,
                detail: r.get(5)?,
                cover: r.get(6)?,
                percent: r.get(7)?,
                read_at: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets that something was read. Reading progress is not touched.
    pub fn delete_history(&self, id: Option<i64>) -> Result<()> {
        match id {
            Some(id) => self.db().execute("DELETE FROM history WHERE id = ?", [id])?,
            None => self.db().execute("DELETE FROM history", [])?,
        };
        Ok(())
    }
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::EmptyName)
    } else {
        Ok(name)
    }
}

fn name_taken(e: rusqlite::Error) -> Error {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => Error::NameTaken,
        _ => e.into(),
    }
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if fs::copy(entry.path(), &target)? != entry.metadata()?.len() {
            return Err(Error::Other(format!("{} was not copied completely", target.display())));
        }
    }
    Ok(())
}

/// Shrinks a cover to thumbnail size. Formats we can't decode but the web view can show are kept as they are.
fn make_thumbnail(bytes: &[u8], ext: &str) -> Option<(Vec<u8>, String)> {
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let img = if img.width() > 480 || img.height() > 720 { img.thumbnail(480, 720) } else { img };
            // JPEG has no transparency, so put see-through covers on white.
            let rgba = img.to_rgba8();
            let mut flat = image::RgbImage::new(rgba.width(), rgba.height());
            for (to, from) in flat.pixels_mut().zip(rgba.pixels()) {
                let a = u16::from(from[3]);
                *to = image::Rgb([0, 1, 2].map(|i| ((u16::from(from[i]) * a + 255 * (255 - a)) / 255) as u8));
            }
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&flat).ok()?;
            Some((out, "jpg".into()))
        }
        Err(_) if matches!(ext, "svg" | "avif") => Some((bytes.to_vec(), ext.to_string())),
        Err(_) => None,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub struct TestLibrary {
        pub lib: Library,
        pub dir: tempfile::TempDir,
    }

    pub fn library() -> TestLibrary {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("data"), &dir.path().join("files")).unwrap();
        TestLibrary { lib, dir }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::library;
    use super::*;

    #[test]
    fn reopening_keeps_settings() {
        let t = library();
        t.lib.set_setting("theme", Some("dark")).unwrap();
        let again = Library::open(&t.dir.path().join("data"), &t.dir.path().join("files")).unwrap();
        assert_eq!(again.setting("theme").unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn group_names_are_unique_and_not_blank() {
        let t = library();
        t.lib.create_group(GroupKind::Shelf, " Fantasy ").unwrap();
        assert!(matches!(t.lib.create_group(GroupKind::Shelf, "fantasy"), Err(Error::NameTaken)));
        assert!(matches!(t.lib.create_group(GroupKind::Shelf, "  "), Err(Error::EmptyName)));
        t.lib.create_group(GroupKind::Category, "Fantasy").unwrap();
        assert_eq!(t.lib.groups(GroupKind::Shelf).unwrap()[0].name, "Fantasy");
    }

    #[test]
    fn cover_names_cannot_escape_the_folder() {
        let t = library();
        assert!(matches!(t.lib.cover_bytes("../library.db"), Err(Error::NotFound)));
        assert!(matches!(t.lib.cover_bytes("C:evil"), Err(Error::NotFound)));
    }

    #[test]
    fn moving_the_library_folder_keeps_every_file() {
        let t = library();
        let old = t.lib.files_dir().unwrap();
        fs::create_dir_all(old.join("Manga/Series")).unwrap();
        fs::write(old.join("Manga/Series/1.cbz"), b"pages").unwrap();
        let new = t.dir.path().join("elsewhere");
        t.lib.move_files_dir(&new).unwrap();
        assert_eq!(fs::read(new.join("Manga/Series/1.cbz")).unwrap(), b"pages");
        assert!(!old.exists());
        assert_eq!(t.lib.files_dir().unwrap(), new);

        let taken = t.dir.path().join("taken");
        fs::create_dir_all(taken.join("Books")).unwrap();
        assert!(matches!(t.lib.move_files_dir(&taken), Err(Error::FolderInUse)));
        assert!(matches!(t.lib.move_files_dir(&new.join("inside")), Err(Error::FolderInUse)));
    }
}
