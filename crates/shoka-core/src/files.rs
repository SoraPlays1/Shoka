//! What Books and Comics have in common: each is one file, and Shoka keeps its own copy of it.

use crate::comics;
use crate::epub::{Details, Epub};
use crate::error::{Error, Result};
use crate::library::{GroupKind, Library};
use crate::util::{free_path, has_extension, now, safe_name};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Book,
    Comic,
}

/// A Book or a Comic in the library.
#[derive(Debug, Clone, Serialize)]
pub struct LibraryFile {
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
pub struct FileEdit {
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

/// What a file says about itself.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub details: Details,
    /// The picture and its file extension.
    pub cover: Option<(Vec<u8>, String)>,
    /// Only comics say these. Books have a direction of their own.
    pub right_to_left: bool,
    pub adult: bool,
}

impl FileKind {
    pub(crate) fn table(self) -> &'static str {
        match self {
            FileKind::Book => "book",
            FileKind::Comic => "comic",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            FileKind::Book => "Books",
            FileKind::Comic => "Comics",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            FileKind::Book => "epub",
            FileKind::Comic => "cbz",
        }
    }

    fn shelf(self) -> GroupKind {
        match self {
            FileKind::Book => GroupKind::Shelf,
            FileKind::Comic => GroupKind::ComicShelf,
        }
    }

    /// Whether to pick a file up when the reader adds the folder around it. CBR files can't be read, but it's better to say so
    /// than to pass over them in silence.
    fn belongs(self, path: &Path) -> bool {
        match self {
            FileKind::Book => has_extension(path, &["epub"]),
            FileKind::Comic => has_extension(path, &["cbz", "cbr"]),
        }
    }

    fn read(self, path: &Path) -> Result<Found> {
        match self {
            FileKind::Book => {
                let mut epub = Epub::open(path).map_err(|e| match e {
                    Error::BadEpub(_) if FileKind::Comic.belongs(path) => Error::IsComic,
                    e => e,
                })?;
                Ok(Found { cover: epub.cover(), details: epub.details, ..Default::default() })
            }
            FileKind::Comic => comics::read(path),
        }
    }
}

impl Library {
    /// How many bytes adding these would copy, not counting that some may be in the library already.
    pub fn files_size(&self, kind: FileKind, paths: &[PathBuf]) -> u64 {
        collect(kind, paths).iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()
    }

    /// Adds files, looking inside any folders for more. `progress` receives how many are done and how many there are.
    pub fn add_files(&self, kind: FileKind, paths: &[PathBuf], progress: impl Fn(usize, usize)) -> ImportReport {
        // One at a time, so that two files with the same title never end up with the same name.
        let _turn = self.adding.lock().unwrap_or_else(|e| e.into_inner());
        self.sweep(kind);
        let files = collect(kind, paths);
        let mut report = ImportReport::default();
        for (i, file) in files.iter().enumerate() {
            progress(i, files.len());
            match self.add_file(kind, file) {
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

    /// Deletes what is left of copies that were cut off, as when the computer went off halfway.
    fn sweep(&self, kind: FileKind) {
        let Ok(dir) = self.files_dir().map(|d| d.join(kind.folder())) else { return };
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            if has_extension(&entry.path(), &["part"]) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Copies one file into the library. Returns `None` if the same file is already there.
    fn add_file(&self, kind: FileKind, source: &Path) -> Result<Option<i64>> {
        let table = kind.table();
        let hash = hash_file(source)?;
        let known: Option<i64> = self.db().query_row(&format!("SELECT id FROM {table} WHERE hash = ?"), [&hash], |r| r.get(0)).optional()?;
        if known.is_some() {
            return Ok(None);
        }
        let Found { mut details, cover, right_to_left, adult } = kind.read(source)?;
        if details.title.is_empty() {
            details.title = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }

        let dir = self.files_dir()?.join(kind.folder());
        fs::create_dir_all(&dir)?;
        let stem = if details.author.is_empty() { details.title.clone() } else { format!("{} - {}", details.title, details.author) };
        let target = free_path(&dir, &safe_name(&stem), kind.extension());
        let partial = target.with_extension("part");
        if let Err(e) = fs::copy(source, &partial).and_then(|_| fs::rename(&partial, &target)) {
            let _ = fs::remove_file(&partial);
            return Err(e.into());
        }

        let cover = cover.and_then(|(bytes, ext)| self.save_cover(&cover_prefix(kind, &hash), &bytes, &ext));
        let file = format!("{}/{}", kind.folder(), target.file_name().unwrap_or_default().to_string_lossy());
        let insert = || -> Result<i64> {
            let mut db = self.db();
            let tx = db.transaction()?;
            tx.execute(
                &format!("INSERT INTO {table} (hash, file, title, author, series, series_index, language, cover, added_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"),
                params![hash, file, details.title, details.author, details.series, details.series_index, details.language, cover, now()],
            )?;
            let id = tx.last_insert_rowid();
            if kind == FileKind::Comic {
                comics::settle_in(&tx, id, right_to_left, adult)?;
            }
            tx.commit()?;
            Ok(id)
        };
        match insert() {
            Ok(id) => Ok(Some(id)),
            Err(e) => {
                let _ = fs::remove_file(&target);
                self.delete_cover(cover);
                Err(e)
            }
        }
    }

    /// Everything of one kind, by title.
    pub fn files(&self, kind: FileKind) -> Result<Vec<LibraryFile>> {
        let table = kind.table();
        let (_, links, shelf_col, file_col) = kind.shelf().tables();
        let db = self.db();
        let mut shelves: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut q = db.prepare(&format!("SELECT {file_col}, {shelf_col} FROM {links}"))?;
        for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (file, shelf) = row?;
            shelves.entry(file).or_default().push(shelf);
        }
        let mut q = db.prepare(&format!(
            "SELECT f.id, title, author, series, series_index, language, cover, added_at, percent, finished,
                    (SELECT MAX(read_at) FROM history h WHERE h.{file_col} = f.id)
             FROM {table} f ORDER BY title COLLATE NOCASE"
        ))?;
        let rows = q.query_map([], |r| {
            let id = r.get(0)?;
            Ok(LibraryFile {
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

    pub(crate) fn file_path(&self, kind: FileKind, id: i64) -> Result<PathBuf> {
        let file: Option<String> = self.db().query_row(&format!("SELECT file FROM {} WHERE id = ?", kind.table()), [id], |r| r.get(0)).optional()?;
        let path = self.files_dir()?.join(file.ok_or(Error::NotFound)?);
        if path.exists() {
            Ok(path)
        } else {
            Err(Error::NotFound)
        }
    }

    pub fn edit_file(&self, kind: FileKind, id: i64, edit: &FileEdit) -> Result<()> {
        let title = edit.title.trim();
        if title.is_empty() {
            return Err(Error::EmptyName);
        }
        self.db().execute(
            &format!("UPDATE {} SET title = ?, author = ?, series = ?, series_index = ? WHERE id = ?", kind.table()),
            params![title, edit.author.trim(), edit.series.trim(), edit.series_index, id],
        )?;
        if kind == FileKind::Book {
            // With better details it may be found on AniList after all.
            self.db().execute("UPDATE anilist SET state = 'new' WHERE book_id = ? AND state = 'unmatched'", [id])?;
        }
        Ok(())
    }

    /// Uses an image file as the cover, or goes back to the file's own cover when `image` is `None`.
    pub fn set_file_cover(&self, kind: FileKind, id: i64, image: Option<&Path>) -> Result<()> {
        let table = kind.table();
        let (bytes, ext) = match image {
            Some(path) => {
                let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                (fs::read(path)?, ext)
            }
            None => kind.read(&self.file_path(kind, id)?)?.cover.unwrap_or_default(),
        };
        let (hash, old): (String, Option<String>) = self
            .db()
            .query_row(&format!("SELECT hash, cover FROM {table} WHERE id = ?"), [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or(Error::NotFound)?;
        let new = self.save_cover(&cover_prefix(kind, &hash), &bytes, &ext);
        if new.is_none() && image.is_some() {
            return Err(Error::Other("that image could not be read".into()));
        }
        self.db().execute(&format!("UPDATE {table} SET cover = ? WHERE id = ?"), params![new, id])?;
        self.delete_cover(old);
        Ok(())
    }

    /// Sends Shoka's copy to the Recycle Bin and forgets the file.
    pub fn remove_file(&self, kind: FileKind, id: i64) -> Result<()> {
        self.remove_file_with(kind, id, |path| trash::delete(path).map_err(|e| Error::Other(e.to_string())))
    }

    pub(crate) fn remove_file_with(&self, kind: FileKind, id: i64, discard: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let table = kind.table();
        let cover: Option<String> =
            self.db().query_row(&format!("SELECT cover FROM {table} WHERE id = ?"), [id], |r| r.get(0)).optional()?.ok_or(Error::NotFound)?;
        match self.file_path(kind, id) {
            Ok(path) => discard(&path)?,
            Err(Error::NotFound) => {}
            Err(e) => return Err(e),
        }
        self.db().execute(&format!("DELETE FROM {table} WHERE id = ?"), [id])?;
        self.delete_cover(cover);
        Ok(())
    }
}

fn cover_prefix(kind: FileKind, hash: &str) -> String {
    format!("{}-{}", kind.table(), &hash[..12])
}

fn collect(kind: FileKind, paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        collect_from(kind, path, &mut files, 0);
    }
    files
}

fn collect_from(kind: FileKind, path: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if path.is_file() {
        // A file picked directly is always tried, so the reader hears why it failed.
        if kind.belongs(path) || depth == 0 {
            out.push(path.to_path_buf());
        }
    } else if depth < 12 {
        let Ok(entries) = fs::read_dir(path) else { return };
        let mut entries: Vec<PathBuf> = entries.flatten().filter(|e| !e.file_type().is_ok_and(|t| t.is_symlink())).map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            collect_from(kind, &entry, out, depth + 1);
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
