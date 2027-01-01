//! Reading pages out of CBZ/ZIP files and folders of images.

use crate::epub::decode_text;
use crate::error::{Error, Result};
use crate::util::{has_extension, image_mime, natural_cmp};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipArchive;

const MAX_PAGE: u64 = 128 * 1024 * 1024;

/// Longer than any real `ComicInfo.xml`.
const MAX_INFO: u64 = 4 * 1024 * 1024;

pub fn is_archive(path: &Path) -> bool {
    has_extension(path, &["cbz", "zip"])
}

/// Whether it's really a RAR archive, whatever it is called.
pub fn is_rar(path: &Path) -> bool {
    let mut start = [0; 6];
    File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && start == *b"Rar!\x1a\x07"
}

/// Names of the pages in reading order.
pub fn page_names(path: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = if path.is_dir() {
        fs::read_dir(path)?.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    } else {
        open_zip(path)?.file_names().flatten().map(|n| n.into_owned()).collect()
    };
    names.retain(|n| {
        let hidden = n.split(['/', '\\']).any(|part| part.starts_with('.') || part == "__MACOSX");
        image_mime(n).is_some() && !hidden
    });
    names.sort_by(|a, b| natural_cmp(a, b));
    Ok(names)
}

/// One page and its media type.
pub fn read_page(path: &Path, index: usize) -> Result<(Vec<u8>, &'static str)> {
    let names = page_names(path)?;
    let name = names.get(index).ok_or(Error::NotFound)?;
    let mime = image_mime(name).unwrap_or("application/octet-stream");
    if path.is_dir() {
        return Ok((fs::read(path.join(name))?, mime));
    }
    let mut out = Vec::new();
    open_zip(path)?.by_name(name)?.take(MAX_PAGE + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_PAGE {
        return Err(Error::BadArchive(format!("{name} is too large")));
    }
    Ok((out, mime))
}

/// Whether an archive contains exactly this file.
pub fn has_file(archive: &Path, name: &str) -> Result<bool> {
    Ok(open_zip(archive)?.index_for_name(name).is_some())
}

/// The text of an archive's `ComicInfo.xml`, or nothing if there is none.
pub fn comic_info(archive: &Path) -> Result<String> {
    let mut zip = open_zip(archive)?;
    let is_info = |n: &str| n.rsplit(['/', '\\']).next().is_some_and(|n| n.eq_ignore_ascii_case("ComicInfo.xml"));
    let Some(name) = zip.file_names().flatten().find(|n| is_info(n)).map(|n| n.into_owned()) else { return Ok(String::new()) };
    let mut out = Vec::new();
    zip.by_name(&name)?.take(MAX_INFO).read_to_end(&mut out)?;
    Ok(decode_text(&out))
}

fn open_zip(path: &Path) -> Result<ZipArchive<BufReader<File>>> {
    Ok(ZipArchive::new(BufReader::new(File::open(path)?))?)
}

/// Writes pages to a CBZ. The file only appears under its real name once it is complete.
pub fn write_cbz(target: &Path, pages: &[(Vec<u8>, &str)]) -> Result<()> {
    let partial = target.with_extension("part");
    let write = || -> Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(&partial)?);
        // Images are already compressed.
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (i, (bytes, ext)) in pages.iter().enumerate() {
            zip.start_file(format!("{:04}.{ext}", i + 1), options)?;
            zip.write_all(bytes)?;
        }
        zip.finish()?.sync_all()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&partial);
        return Err(e);
    }
    fs::rename(&partial, target)?;
    Ok(())
}

pub struct FoundManga {
    /// Path relative to the local manga folder.
    pub key: String,
    pub title: String,
    pub chapters: Vec<FoundChapter>,
    pub cover: Option<PathBuf>,
}

pub struct FoundChapter {
    pub key: String,
    pub name: String,
}

/// Finds manga in the reader's folder: each subfolder is a manga, and each loose archive is a one-chapter manga.
pub fn scan(root: &Path) -> Result<Vec<FoundManga>> {
    let mut found = Vec::new();
    for path in sorted_entries(root)? {
        let key = file_name(&path);
        if path.is_dir() {
            let mut chapters: Vec<FoundChapter> = sorted_entries(&path)?
                .iter()
                .filter(|p| if p.is_dir() { has_pages(p) } else { is_archive(p) })
                .map(|p| FoundChapter { key: format!("{key}/{}", file_name(p)), name: chapter_name(p) })
                .collect();
            if chapters.is_empty() && has_pages(&path) {
                chapters.push(FoundChapter { key: key.clone(), name: key.clone() });
            }
            if !chapters.is_empty() {
                let cover = ["jpg", "jpeg", "png", "webp"].iter().map(|e| path.join(format!("cover.{e}"))).find(|p| p.is_file());
                found.push(FoundManga { title: key.clone(), key, chapters, cover });
            }
        } else if is_archive(&path) {
            let name = chapter_name(&path);
            found.push(FoundManga { title: name.clone(), chapters: vec![FoundChapter { key: key.clone(), name }], key, cover: None });
        }
    }
    Ok(found)
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| !file_name(p).starts_with('.')).collect();
    paths.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
    Ok(paths)
}

fn has_pages(dir: &Path) -> bool {
    // A lone cover image next to nothing else is not a chapter.
    page_names(dir).is_ok_and(|names| names.iter().any(|n| !n.to_lowercase().starts_with("cover.")))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn chapter_name(path: &Path) -> String {
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    name.unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn reads_pages_in_order_and_skips_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cbz");
        samples::write_cbz(&path, 11, [90, 90, 90]);
        let names = page_names(&path).unwrap();
        assert_eq!(names.len(), 11);
        assert_eq!((names[1].as_str(), names[10].as_str()), ("2.png", "11.png"));
        assert_eq!(read_page(&path, 9).unwrap(), (samples::page_png(10, [90, 90, 90]), "image/png"));
        assert!(matches!(read_page(&path, 11), Err(Error::NotFound)));
    }

    #[test]
    fn written_archives_can_be_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.cbz");
        write_cbz(&path, &[(b"one".to_vec(), "jpg"), (b"two".to_vec(), "webp")]).unwrap();
        assert_eq!(page_names(&path).unwrap(), ["0001.jpg", "0002.webp"]);
        assert_eq!(read_page(&path, 1).unwrap(), (b"two".to_vec(), "image/webp"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn broken_archives_are_an_error_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.cbz");
        fs::write(&path, b"nope").unwrap();
        assert!(matches!(page_names(&path), Err(Error::BadArchive(_))));
    }
}
