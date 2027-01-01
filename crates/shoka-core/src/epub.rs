//! Reading EPUB files: details, cover, contents and the files inside.

use crate::error::{Error, Result};
use crate::util::image_mime;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use zip::ZipArchive;

/// No single file inside a real book comes near this; it stops a crafted archive filling memory.
const MAX_ENTRY: u64 = 128 * 1024 * 1024;

pub struct Epub {
    zip: ZipArchive<BufReader<File>>,
    pub details: Details,
    pub spine: Vec<SpineItem>,
    pub toc: Vec<TocEntry>,
    pub rtl: bool,
    cover_path: Option<String>,
    types: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub author: String,
    pub series: String,
    pub series_index: Option<f64>,
    pub language: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpineItem {
    pub path: String,
    /// Size in bytes, used to estimate how far through the whole book a place is.
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TocEntry {
    pub label: String,
    pub path: String,
    pub fragment: String,
    pub depth: u32,
}

struct ManifestItem {
    id: String,
    path: String,
    media_type: String,
    properties: String,
}

impl Epub {
    pub fn open(path: &Path) -> Result<Epub> {
        let mut zip = ZipArchive::new(BufReader::new(File::open(path)?)).map_err(|e| Error::BadEpub(e.to_string()))?;
        if is_copy_protected(&mut zip) {
            return Err(Error::CopyProtected);
        }
        let container = read_text(&mut zip, "META-INF/container.xml")?;
        let opf_path = with_xml(&container, |doc| {
            doc.descendants().find(|n| n.tag_name().name() == "rootfile").and_then(|n| n.attribute("full-path")).map(str::to_string)
        })?
        .ok_or_else(|| Error::BadEpub("no package file listed".into()))?;

        let opf = read_text(&mut zip, &opf_path)?;
        let (details, items, spine_ids, page_direction, cover_id, guide_cover, ncx_id) = with_xml(&opf, |doc| parse_package(doc, &opf_path))?;

        let by_id: HashMap<&str, &ManifestItem> = items.iter().map(|i| (i.id.as_str(), i)).collect();
        let mut spine = Vec::new();
        for id in &spine_ids {
            let Some(item) = by_id.get(id.as_str()) else { continue };
            if let Ok(entry) = find_entry(&mut zip, &item.path) {
                spine.push(SpineItem { path: item.path.clone(), size: entry.1.max(1) });
            }
        }
        if spine.is_empty() {
            return Err(Error::BadEpub("it has no readable chapters".into()));
        }

        let cover_path = find_cover(&mut zip, &items, cover_id.as_deref(), guide_cover.as_deref(), &spine);
        let toc = read_toc(&mut zip, &items, ncx_id.as_deref());
        let rtl = match page_direction.as_deref() {
            Some("rtl") => true,
            Some("ltr") => false,
            _ => is_rtl_language(&details.language),
        };
        let types = items.into_iter().map(|i| (i.path, i.media_type)).collect();
        Ok(Epub { zip, details, spine, toc, rtl, cover_path, types })
    }

    /// The cover image and its file extension, if the book has one.
    pub fn cover(&mut self) -> Option<(Vec<u8>, String)> {
        let path = self.cover_path.clone()?;
        let bytes = read_entry(&mut self.zip, &path).ok().filter(|b| !b.is_empty())?;
        let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        Some((bytes, ext))
    }

    /// Any file inside the book, with its media type.
    pub fn resource(&mut self, path: &str) -> Result<(Vec<u8>, String)> {
        let bytes = read_entry(&mut self.zip, path)?;
        let mime = self.types.get(path).cloned().or_else(|| image_mime(path).map(str::to_string)).unwrap_or_else(|| guess_type(path).to_string());
        Ok((bytes, mime))
    }
}

type Package = (Details, Vec<ManifestItem>, Vec<String>, Option<String>, Option<String>, Option<String>, Option<String>);

fn parse_package(doc: &Document, opf_path: &str) -> Package {
    let texts = |name: &str| -> Vec<(String, Option<String>)> {
        doc.descendants()
            .filter(|n| n.tag_name().name() == name && n.parent_element().is_some_and(|p| matches!(p.tag_name().name(), "metadata" | "dc-metadata")))
            .map(|n| (squash(&node_text(n)), n.attribute("id").map(str::to_string)))
            .filter(|(t, _)| !t.is_empty())
            .collect()
    };
    let metas: Vec<Node> = doc.descendants().filter(|n| n.tag_name().name() == "meta").collect();
    let named = |name: &str| metas.iter().find(|m| m.attribute("name") == Some(name)).and_then(|m| m.attribute("content")).map(str::to_string);
    let refining = |id: &str, property: &str| {
        metas
            .iter()
            .find(|m| m.attribute("refines").is_some_and(|r| r.trim_start_matches('#') == id) && m.attribute("property") == Some(property))
            .map(|m| squash(&node_text(*m)))
    };

    let titles = texts("title");
    let title = titles
        .iter()
        .find(|(_, id)| id.as_deref().and_then(|id| refining(id, "title-type")).as_deref() == Some("main"))
        .or(titles.first())
        .map(|t| t.0.clone())
        .unwrap_or_default();

    let creators: Vec<Node> = doc.descendants().filter(|n| n.tag_name().name() == "creator").collect();
    let role = |n: &Node| {
        let attr = n.attributes().find(|a| a.name() == "role").map(|a| a.value().to_string());
        attr.or_else(|| n.attribute("id").and_then(|id| refining(id, "role")))
    };
    let mut authors: Vec<String> =
        creators.iter().filter(|n| role(n).is_none_or(|r| r == "aut")).map(|n| squash(&node_text(*n))).filter(|t| !t.is_empty()).collect();
    if authors.is_empty() {
        authors = texts("creator").into_iter().map(|t| t.0).collect();
    }

    // EPUB 3 collections first, then the convention calibre writes into EPUB 2 files.
    let collection = metas.iter().find(|m| m.attribute("property") == Some("belongs-to-collection"));
    let (series, series_index) = match collection {
        Some(m) => (squash(&node_text(*m)), m.attribute("id").and_then(|id| refining(id, "group-position"))),
        None => (named("calibre:series").unwrap_or_default(), named("calibre:series_index")),
    };

    let details = Details {
        title,
        author: authors.join(", "),
        series,
        series_index: series_index.and_then(|s| s.trim().parse().ok()),
        language: texts("language").into_iter().next().map(|t| t.0).unwrap_or_default(),
    };

    let items = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "item")
        .filter_map(|n| {
            Some(ManifestItem {
                id: n.attribute("id")?.to_string(),
                path: resolve(opf_path, n.attribute("href")?).0,
                media_type: n.attribute("media-type").unwrap_or("").to_string(),
                properties: n.attribute("properties").unwrap_or("").to_string(),
            })
        })
        .collect();

    let spine = doc.descendants().find(|n| n.tag_name().name() == "spine");
    let spine_ids = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "itemref" && n.attribute("linear") != Some("no"))
        .filter_map(|n| n.attribute("idref").map(str::to_string))
        .collect();
    let direction = spine.and_then(|s| s.attribute("page-progression-direction")).map(str::to_string);
    let ncx = spine.and_then(|s| s.attribute("toc")).map(str::to_string);
    let guide_cover = doc
        .descendants()
        .find(|n| n.tag_name().name() == "reference" && n.attribute("type").is_some_and(|t| t.eq_ignore_ascii_case("cover")))
        .and_then(|n| n.attribute("href"))
        .map(|h| resolve(opf_path, h).0);
    (details, items, spine_ids, direction, named("cover"), guide_cover, ncx)
}

/// Finds the cover the book itself names, trying the official ways first and then the common informal ones.
fn find_cover(
    zip: &mut ZipArchive<BufReader<File>>,
    items: &[ManifestItem],
    cover_id: Option<&str>,
    guide: Option<&str>,
    spine: &[SpineItem],
) -> Option<String> {
    let is_image = |i: &&ManifestItem| i.media_type.starts_with("image/") || image_mime(&i.path).is_some();
    let mut page = None;

    if let Some(i) = items.iter().find(|i| i.properties.split_whitespace().any(|p| p == "cover-image")) {
        return Some(i.path.clone());
    }
    if let Some(id) = cover_id {
        // Some books give the path here instead of the id.
        if let Some(i) = items.iter().find(|i| i.id == id || i.path.ends_with(id)) {
            if is_image(&i) {
                return Some(i.path.clone());
            }
            page = Some(i.path.clone());
        }
    }
    if let Some(path) = page.or_else(|| guide.map(str::to_string)) {
        if image_mime(&path).is_some() {
            return Some(path);
        }
        if let Some(image) = first_image_on_page(zip, &path) {
            return Some(image);
        }
    }
    let named_cover = items.iter().filter(is_image).find(|i| {
        let file = i.path.rsplit('/').next().unwrap_or("").to_lowercase();
        i.id.to_lowercase().contains("cover") || file.contains("cover")
    });
    if let Some(i) = named_cover {
        return Some(i.path.clone());
    }
    // Last resort: a first page that is only a picture is a cover page.
    let first = spine.first()?.path.clone();
    let text = read_text(zip, &first).ok()?;
    let words = with_xml(&text, |doc| {
        let body = doc.descendants().find(|n| n.tag_name().name() == "body");
        body.map(|b| squash(&node_text(b)).chars().count()).unwrap_or(usize::MAX)
    })
    .ok()?;
    if words < 40 {
        first_image_on_page(zip, &first)
    } else {
        None
    }
}

fn first_image_on_page(zip: &mut ZipArchive<BufReader<File>>, page: &str) -> Option<String> {
    let text = read_text(zip, page).ok()?;
    let href = with_xml(&text, |doc| {
        doc.descendants().find_map(|n| match n.tag_name().name() {
            "img" => n.attribute("src").map(str::to_string),
            "image" => n.attributes().find(|a| a.name() == "href").map(|a| a.value().to_string()),
            _ => None,
        })
    })
    .ok()??;
    let path = resolve(page, &href).0;
    find_entry(zip, &path).is_ok().then_some(path)
}

fn read_toc(zip: &mut ZipArchive<BufReader<File>>, items: &[ManifestItem], ncx_id: Option<&str>) -> Vec<TocEntry> {
    if let Some(nav) = items.iter().find(|i| i.properties.split_whitespace().any(|p| p == "nav")) {
        if let Ok(text) = read_text(zip, &nav.path) {
            let toc = with_xml(&text, |doc| {
                let navs: Vec<Node> = doc.descendants().filter(|n| n.tag_name().name() == "nav").collect();
                let toc = navs.iter().find(|n| n.attributes().any(|a| a.name() == "type" && a.value().split_whitespace().any(|v| v == "toc")));
                let mut out = Vec::new();
                if let Some(list) = toc.or(navs.first()).and_then(|n| n.children().find(|c| c.tag_name().name() == "ol")) {
                    walk_nav(list, &nav.path, 0, &mut out);
                }
                out
            })
            .unwrap_or_default();
            if !toc.is_empty() {
                return toc;
            }
        }
    }
    let ncx = items.iter().find(|i| Some(i.id.as_str()) == ncx_id).or_else(|| items.iter().find(|i| i.media_type == "application/x-dtbncx+xml"));
    let Some(ncx) = ncx else { return Vec::new() };
    let Ok(text) = read_text(zip, &ncx.path) else { return Vec::new() };
    with_xml(&text, |doc| {
        let mut out = Vec::new();
        if let Some(map) = doc.descendants().find(|n| n.tag_name().name() == "navMap") {
            walk_ncx(map, &ncx.path, 0, &mut out);
        }
        out
    })
    .unwrap_or_default()
}

fn walk_nav(list: Node, base: &str, depth: u32, out: &mut Vec<TocEntry>) {
    for li in list.children().filter(|n| n.tag_name().name() == "li") {
        let label = li.children().find(|n| matches!(n.tag_name().name(), "a" | "span"));
        if let Some(node) = label {
            push_toc(node.attribute("href"), &node_text(node), base, depth, out);
        }
        for sub in li.children().filter(|n| n.tag_name().name() == "ol") {
            walk_nav(sub, base, depth + 1, out);
        }
    }
}

fn walk_ncx(parent: Node, base: &str, depth: u32, out: &mut Vec<TocEntry>) {
    for point in parent.children().filter(|n| n.tag_name().name() == "navPoint") {
        let child = |name: &str| point.children().find(|n| n.tag_name().name() == name);
        let label = child("navLabel").map(node_text).unwrap_or_default();
        push_toc(child("content").and_then(|n| n.attribute("src")), &label, base, depth, out);
        walk_ncx(point, base, depth + 1, out);
    }
}

fn push_toc(href: Option<&str>, label: &str, base: &str, depth: u32, out: &mut Vec<TocEntry>) {
    let label = squash(label);
    if let (Some(href), false) = (href, label.is_empty()) {
        let (path, fragment) = resolve(base, href);
        out.push(TocEntry { label, path, fragment, depth });
    }
}

/// Copy protection always shows up as encrypted content. Scrambled fonts are allowed: many free books have them.
fn is_copy_protected(zip: &mut ZipArchive<BufReader<File>>) -> bool {
    if zip.index_for_name("META-INF/sinf.xml").is_some() || zip.index_for_name("META-INF/license.lcpl").is_some() {
        return true;
    }
    let Ok(text) = read_text(zip, "META-INF/encryption.xml") else { return false };
    with_xml(&text, |doc| {
        doc.descendants().filter(|n| n.tag_name().name() == "EncryptedData").any(|data| {
            let method = data.children().find(|n| n.tag_name().name() == "EncryptionMethod").and_then(|n| n.attribute("Algorithm"));
            !matches!(method, Some("http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC"))
        })
    })
    .unwrap_or(true)
}

pub fn is_rtl_language(tag: &str) -> bool {
    let tag = tag.to_ascii_lowercase();
    let lang = tag.split(['-', '_']).next().unwrap_or("");
    matches!(lang, "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "ug" | "yi" | "dv" | "ckb" | "ara" | "heb" | "fas" | "per" | "urd")
}

/// Resolves a link found in `base` to a path inside the archive, split from its `#fragment`.
pub fn resolve(base: &str, href: &str) -> (String, String) {
    let (href, fragment) = href.split_once('#').unwrap_or((href, ""));
    let href = percent_decode(href.split('?').next().unwrap_or(""));
    if href.is_empty() {
        return (base.to_string(), percent_decode(fragment));
    }
    let mut parts: Vec<&str> = if href.starts_with('/') { vec![] } else { base.split('/').collect() };
    parts.pop();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    (parts.join("/"), percent_decode(fragment))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten();
        let value = hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(v) = value {
            out.push(v);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_entry(zip: &mut ZipArchive<BufReader<File>>, path: &str) -> Result<(usize, u64)> {
    let index = zip.index_for_name(path).or_else(|| {
        // Some books list files with the wrong capital letters.
        let lower = path.to_lowercase();
        let name = zip.file_names().flatten().find(|n| n.to_lowercase() == lower)?.into_owned();
        zip.index_for_name(&name)
    });
    let index = index.ok_or(Error::NotFound)?;
    let size = zip.by_index_raw(index)?.size();
    Ok((index, size))
}

fn read_entry(zip: &mut ZipArchive<BufReader<File>>, path: &str) -> Result<Vec<u8>> {
    let (index, _) = find_entry(zip, path)?;
    let mut out = Vec::new();
    zip.by_index(index)?.take(MAX_ENTRY + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_ENTRY {
        return Err(Error::BadEpub(format!("{path} is too large")));
    }
    Ok(out)
}

fn read_text(zip: &mut ZipArchive<BufReader<File>>, path: &str) -> Result<String> {
    let bytes = read_entry(zip, path).map_err(|e| match e {
        Error::NotFound => Error::BadEpub(format!("{path} is missing")),
        e => e,
    })?;
    Ok(decode_text(&bytes))
}

pub(crate) fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| read(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn with_xml<T>(text: &str, f: impl FnOnce(&Document) -> T) -> Result<T> {
    let text = replace_named_entities(text.trim_start());
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(&text, options).map_err(|e| Error::BadEpub(e.to_string()))?;
    Ok(f(&doc))
}

/// XML only knows five named entities, but book pages also use HTML ones such as `&nbsp;`.
fn replace_named_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(|c: char| !c.is_ascii_alphanumeric()).map(|i| i + 1).unwrap_or(rest.len());
        let name = &rest[1..end];
        let closed = rest[end..].starts_with(';');
        let known = match name {
            "amp" | "lt" | "gt" | "quot" | "apos" if closed => None,
            "nbsp" => Some("\u{a0}"),
            "mdash" => Some("—"),
            "ndash" => Some("–"),
            "hellip" => Some("…"),
            "lsquo" => Some("‘"),
            "rsquo" => Some("’"),
            "ldquo" => Some("“"),
            "rdquo" => Some("”"),
            "laquo" => Some("«"),
            "raquo" => Some("»"),
            "copy" => Some("©"),
            "eacute" => Some("é"),
            _ if rest[1..].starts_with('#') => None,
            _ => {
                out.push_str("&amp;");
                rest = &rest[1..];
                continue;
            }
        };
        match known {
            Some(c) if closed => {
                out.push_str(c);
                rest = &rest[end + 1..];
            }
            Some(_) => {
                out.push_str("&amp;");
                rest = &rest[1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn node_text(node: Node) -> String {
    node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn guess_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("xhtml" | "html" | "htm" | "xml") => "application/xhtml+xml",
        Some("css") => "text/css",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("mp3") => "audio/mpeg",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::{self, Sample};

    fn open(sample: Sample) -> Result<Epub> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        samples::write_epub(&path, &sample);
        Epub::open(&path)
    }

    #[test]
    fn reads_details_and_the_cover_the_book_names() {
        let mut book = open(Sample { series: Some(("Harbour", 2.0)), ..Sample::english() }).unwrap();
        assert_eq!(book.details.title, "The Lantern Keeper");
        assert_eq!(book.details.author, "Mara Ellison");
        assert_eq!((book.details.series.as_str(), book.details.series_index), ("Harbour", Some(2.0)));
        let (bytes, ext) = book.cover().unwrap();
        assert_eq!(ext, "png");
        assert_eq!(bytes, samples::cover_png(&Sample::english()));
        assert!(!book.rtl);
        assert_eq!(book.spine.len(), 3);
    }

    #[test]
    fn finds_older_style_covers() {
        for style in [samples::Cover::Epub2Meta, samples::Cover::GuidePage, samples::Cover::FirstPageOnly] {
            let mut book = open(Sample { cover: style, ..Sample::english() }).unwrap();
            assert!(book.cover().is_some(), "no cover found for {style:?}");
        }
        assert!(open(Sample { cover: samples::Cover::None, ..Sample::english() }).unwrap().cover().is_none());
    }

    #[test]
    fn reads_contents_with_nesting() {
        let book = open(Sample::english()).unwrap();
        assert_eq!(book.toc[0].label, "Chapter 1");
        assert_eq!(book.toc[0].path, "OEBPS/text/ch1.xhtml");
        let nested = book.toc.iter().find(|t| t.depth == 1).unwrap();
        assert_eq!(nested.fragment, "part-two");
    }

    #[test]
    fn right_to_left_comes_from_the_book_or_its_language() {
        assert!(open(Sample::arabic()).unwrap().rtl);
        assert!(open(Sample { direction: Some("rtl"), ..Sample::english() }).unwrap().rtl);
        assert!(!open(Sample { direction: Some("ltr"), ..Sample::arabic() }).unwrap().rtl);
    }

    #[test]
    fn refuses_copy_protected_books_but_allows_scrambled_fonts() {
        let locked = open(Sample { encryption: Some("http://www.w3.org/2001/04/xmlenc#aes128-cbc"), ..Sample::english() });
        assert!(matches!(locked, Err(Error::CopyProtected)));
        assert!(open(Sample { encryption: Some("http://www.idpf.org/2008/embedding"), ..Sample::english() }).is_ok());
    }

    #[test]
    fn rejects_files_that_are_not_books() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake.epub");
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(matches!(Epub::open(&path), Err(Error::BadEpub(_))));
    }

    #[test]
    fn resolves_links() {
        assert_eq!(resolve("OEBPS/text/a.xhtml", "../img/x%20y.png"), ("OEBPS/img/x y.png".into(), "".into()));
        assert_eq!(resolve("OEBPS/a.xhtml", "#note"), ("OEBPS/a.xhtml".into(), "note".into()));
        assert_eq!(resolve("a.xhtml", "../../../b.xhtml#f").0, "b.xhtml");
    }

    #[test]
    fn copes_with_html_entities() {
        assert_eq!(replace_named_entities("a&nbsp;b &amp; c&bogus; & d &#65; &lt"), "a\u{a0}b &amp; c&amp;bogus; &amp; d &#65; &amp;lt");
    }
}
