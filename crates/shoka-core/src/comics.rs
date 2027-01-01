//! Reading Comics, and working out what a CBZ file is. What they share with Books is in `files`.

use crate::adult::{is_adult_tag, is_adult_title};
use crate::epub::Details;
use crate::error::{Error, Result};
use crate::files::{FileKind, Found};
use crate::library::Library;
use crate::pages;
use crate::util::{digit_runs, natural_cmp, volume_marker};
use roxmltree::Document;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;
use std::path::Path;

/// Everything the reading view needs to start.
#[derive(Debug, Serialize)]
pub struct OpenComic {
    pub id: i64,
    pub title: String,
    pub series: String,
    /// Left to right unless set.
    pub reading_mode: Option<String>,
    pub pages: usize,
    pub page: i64,
    /// The ones before and after it in its series.
    pub previous: Option<Issue>,
    pub next: Option<Issue>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Issue {
    pub id: i64,
    pub title: String,
}

/// Looks inside a CBZ file, and fails if it couldn't be read later.
pub(crate) fn read(path: &Path) -> Result<Found> {
    let names = pages::page_names(path).map_err(|e| if pages::is_rar(path) { Error::Rar } else { e })?;
    if pages::has_file(path, "META-INF/container.xml")? {
        return Err(Error::IsBook);
    }
    let first = names.first().ok_or(Error::NoPages)?;
    let ext = first.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let (cover, _) = pages::read_page(path, 0)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    // Many comics come without this, and a broken one is no reason to refuse the pages.
    let info = pages::comic_info(path).unwrap_or_default();
    let info = Document::parse(&info).map(|doc| Info::new(&doc)).unwrap_or_default();
    let details = info.details(from_name(&stem));
    let adult = info.adult || is_adult_title(&details.title) || is_adult_title(&stem);
    Ok(Found { details, cover: Some((cover, ext)), right_to_left: info.right_to_left, adult })
}

/// Notes what only comics have. A new issue is read the way the rest of its series is.
pub(crate) fn settle_in(tx: &Transaction, id: i64, right_to_left: bool, adult: bool) -> rusqlite::Result<()> {
    let mode = right_to_left.then_some("rtl");
    tx.execute(
        "UPDATE comic SET adult = ?1, reading_mode = COALESCE(
            (SELECT o.reading_mode FROM comic o WHERE o.series = comic.series COLLATE NOCASE AND o.series <> '' AND o.id <> comic.id ORDER BY o.id DESC LIMIT 1), ?2)
         WHERE id = ?3",
        params![adult, mode, id],
    )?;
    Ok(())
}

impl Library {
    pub fn open_comic(&self, id: i64) -> Result<OpenComic> {
        let path = self.file_path(FileKind::Comic, id)?;
        let pages = pages::page_names(&path)?.len();
        let (title, series, reading_mode, page, finished): (String, String, Option<String>, i64, bool) = self
            .db()
            .query_row("SELECT title, series, reading_mode, page, finished FROM comic WHERE id = ?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?
            .ok_or(Error::NotFound)?;
        let issues = self.issues(&series)?;
        let at = issues.iter().position(|i| i.id == id);
        let beside = |step: isize| at.and_then(|at| issues.get(at.checked_add_signed(step)?)).cloned();
        // A finished one starts again from the front.
        let page = if finished { 0 } else { page.clamp(0, (pages as i64 - 1).max(0)) };
        Ok(OpenComic { id, title, reading_mode, pages, page, previous: beside(-1), next: beside(1), series })
    }

    /// A series in reading order.
    fn issues(&self, series: &str) -> Result<Vec<Issue>> {
        if series.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.db();
        let mut q = db.prepare("SELECT id, title, series_index FROM comic WHERE series = ? COLLATE NOCASE")?;
        let rows = q.query_map([series], |r| Ok((Issue { id: r.get(0)?, title: r.get(1)? }, r.get::<_, Option<f64>>(2)?)))?;
        let mut issues: Vec<(Issue, Option<f64>)> = rows.collect::<rusqlite::Result<_>>()?;
        // Those without a number come last.
        let number = |n: Option<f64>| n.unwrap_or(f64::INFINITY);
        issues.sort_by(|(a, x), (b, y)| number(*x).total_cmp(&number(*y)).then_with(|| natural_cmp(&a.title, &b.title)).then(a.id.cmp(&b.id)));
        Ok(issues.into_iter().map(|(issue, _)| issue).collect())
    }

    pub fn comic_page(&self, id: i64, index: usize) -> Result<(Vec<u8>, &'static str)> {
        pages::read_page(&self.file_path(FileKind::Comic, id)?, index)
    }

    pub fn save_comic_progress(&self, id: i64, page: i64, page_count: i64) -> Result<()> {
        let page = page.clamp(0, (page_count - 1).max(0));
        let percent = (page + 1) as f64 / page_count.max(1) as f64;
        // Only opening a finished comic doesn't count as reading it again.
        self.db().execute(
            "UPDATE comic SET page = ?1, percent = ?2, finished = ?3 OR (finished AND ?1 = 0) WHERE id = ?4",
            params![page, percent, page + 1 >= page_count, id],
        )?;
        self.note_read("comic_id", id)
    }

    /// Goes for the whole series, the way it does for all chapters of a manga.
    pub fn set_comic_mode(&self, id: i64, mode: Option<&str>) -> Result<()> {
        self.db().execute(
            "UPDATE comic SET reading_mode = ?1 WHERE id = ?2 OR (series <> '' AND series = (SELECT series FROM comic WHERE id = ?2) COLLATE NOCASE)",
            params![mode, id],
        )?;
        Ok(())
    }
}

/// What a `ComicInfo.xml` says. Programs that organise comics put one inside the CBZ.
#[derive(Debug, Default)]
struct Info {
    title: String,
    series: String,
    number: String,
    /// Either the volume, or the year its series began.
    volume: Option<u32>,
    writer: String,
    language: String,
    right_to_left: bool,
    adult: bool,
}

impl Info {
    fn new(doc: &Document) -> Info {
        let text = |name: &str| {
            let node = doc.root_element().children().find(|n| n.tag_name().name().eq_ignore_ascii_case(name));
            node.and_then(|n| n.text()).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
        };
        Info {
            title: text("Title"),
            series: text("Series"),
            number: text("Number"),
            volume: text("Volume").parse().ok(),
            writer: text("Writer"),
            language: text("LanguageISO"),
            right_to_left: text("Manga").eq_ignore_ascii_case("YesAndRightToLeft"),
            adult: [text("AgeRating"), text("Genre"), text("Tags")].iter().any(|t| t.split(',').any(is_adult_tag)),
        }
    }

    /// Fills in from the file's name whatever it doesn't say.
    fn details(&self, named: Details) -> Details {
        let mut details = Details { author: self.writer.clone(), language: self.language.clone(), ..named };
        if self.series.is_empty() {
            if !self.title.is_empty() {
                details.title = self.title.clone();
            }
            return details;
        }
        let year = self.volume.filter(|v| *v >= 1900);
        let volume = self.volume.filter(|v| (1..1900).contains(v));
        // Publishers start the same series over every few years.
        details.series = year.map_or_else(|| self.series.clone(), |y| format!("{} ({y})", self.series));
        details.series_index = if self.number.is_empty() { volume.map(f64::from) } else { self.number.parse().ok() };
        let name = match volume {
            _ if self.number.starts_with(|c: char| c.is_ascii_digit()) => format!("{} #{}", self.series, self.number),
            _ if !self.number.is_empty() => format!("{} {}", self.series, self.number),
            Some(v) => format!("{}, Vol. {v}", self.series),
            None => self.series.clone(),
        };
        let told = self.title.is_empty() || self.title.eq_ignore_ascii_case(&self.series);
        details.title = if told { name } else { format!("{name}: {}", self.title) };
        details
    }
}

/// Makes the best of a name such as "Batman 012 (of 50) (2016) (Digital) (Someone)".
fn from_name(stem: &str) -> Details {
    let stem = stem.replace('_', " ");
    let (mut name, mut year) = (stem.trim(), None);
    // What scanners add at the end. Of that, only the year helps to tell comics apart.
    while let Some((rest, tag)) = name.strip_suffix([')', ']']).and_then(|n| n.rsplit_once(['(', '['])) {
        if rest.trim().is_empty() {
            break;
        }
        if is_year(tag) {
            year = Some(tag);
        }
        name = rest.trim_end();
    }
    let title = year.map_or_else(|| name.to_string(), |y| format!("{name} ({y})"));
    let (series, series_index) = issue(name).map_or((String::new(), None), |(series, n)| (series.to_string(), Some(n)));
    Details { title, series, series_index, ..Default::default() }
}

/// The series and number in a name without anything in brackets at its end.
fn issue(name: &str) -> Option<(&str, f64)> {
    struct Number<'a> {
        before: &'a str,
        digits: &'a str,
        value: f64,
        volume: Option<&'a str>,
    }
    let found: Vec<Number> = digit_runs(name)
        .filter_map(|(before, digits, after)| {
            // The second half of "1.5" belongs to the first.
            if before.strip_suffix('.').is_some_and(|b| b.ends_with(|c: char| c.is_ascii_digit())) {
                return None;
            }
            let decimals = after.strip_prefix('.').map_or(0, |a| a.chars().take_while(char::is_ascii_digit).count());
            let whole = if decimals > 0 { &name[before.len()..before.len() + digits.len() + 1 + decimals] } else { digits };
            let rest = &name[before.len() + whole.len()..];
            let volume = volume_marker(before.trim_end_matches([' ', '.']));
            let apart = volume.is_some() || !before.ends_with(char::is_alphanumeric);
            let number = Number { before, digits, value: whole.parse().ok()?, volume };
            (apart && !rest.starts_with(char::is_alphabetic)).then_some(number)
        })
        .collect();
    let counts = |n: &&Number| n.volume.is_none() && !is_year(n.digits);
    let number = found
        .iter()
        .find(|n| n.before.ends_with('#'))
        .or_else(|| found.iter().filter(counts).find(|n| n.digits.len() > 1 && n.digits.starts_with('0')))
        .or_else(|| found.iter().rfind(counts))
        .or_else(|| found.iter().find(|n| n.volume.is_some()))?;
    let series = number.volume.unwrap_or(number.before).trim_end_matches([' ', '#', '-', '–', ',', ':', '.']);
    (!series.is_empty()).then_some((series, number.value))
}

fn is_year(text: &str) -> bool {
    text.len() == 4 && text.parse().is_ok_and(|y: u32| (1900..2100).contains(&y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{FileEdit, ImportReport};
    use crate::library::testing::{library, TestLibrary};
    use crate::library::GroupKind;
    use crate::samples::{write_cbz, write_comic, write_epub, Sample};
    use std::cell::RefCell;
    use std::fs;
    use std::path::PathBuf;

    fn add(t: &TestLibrary, paths: &[PathBuf]) -> ImportReport {
        t.lib.add_files(FileKind::Comic, paths, |_, _| {})
    }
    fn file(t: &TestLibrary, name: &str, pages: u32, info: &str) -> PathBuf {
        let path = t.dir.path().join(name);
        write_comic(&path, pages, [90, 120, 150], info);
        path
    }
    fn named(stem: &str) -> (String, String, Option<f64>) {
        let d = from_name(stem);
        (d.title, d.series, d.series_index)
    }

    #[test]
    fn names_tell_series_and_number() {
        let is = |stem: &str, title: &str, series: &str, number: Option<f64>| assert_eq!(named(stem), (title.into(), series.into(), number), "{stem}");
        is("Batman 012 (2016) (Digital) (Someone-Empire)", "Batman 012 (2016)", "Batman", Some(12.0));
        is("Paper_Moon_03_(of_06)_(2019)", "Paper Moon 03 (2019)", "Paper Moon", Some(3.0));
        is("Harbour #7 [Scans]", "Harbour #7", "Harbour", Some(7.0));
        is("Saga v03", "Saga v03", "Saga", Some(3.0));
        is("Saga, Vol. 3", "Saga, Vol. 3", "Saga", Some(3.0));
        is("Batman v2 001.5", "Batman v2 001.5", "Batman v2", Some(1.5));
        is("Blacksad 01 - Part 2", "Blacksad 01 - Part 2", "Blacksad", Some(1.0));
        is("Night Man 2099 004", "Night Man 2099 004", "Night Man 2099", Some(4.0));
        is("2000 AD 1234", "2000 AD 1234", "2000 AD", Some(1234.0));
        is("حكايات 05", "حكايات 05", "حكايات", Some(5.0));
        // These have no number.
        is("300", "300", "", None);
        is("Night Man 2099", "Night Man 2099", "", None);
        is("The C3PO Story", "The C3PO Story", "", None);
        is("(2016)", "(2016)", "", None);
        is("", "", "", None);
    }

    #[test]
    fn comic_info_comes_before_the_name() {
        let t = library();
        let info = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><ComicInfo xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\"><Title>Low &amp; Tide</Title><Series>Harbour</Series>
            <Number>4</Number><Volume>2016</Volume><Writer>Mara Ellison, Tomas Reyes</Writer><LanguageISO>en</LanguageISO><Manga>YesAndRightToLeft</Manga></ComicInfo>";
        let id = add(&t, &[file(&t, "xyz 99.cbz", 3, info)]).added[0];
        let comic = &t.lib.files(FileKind::Comic).unwrap()[0];
        assert_eq!((comic.title.as_str(), comic.author.as_str()), ("Harbour #4: Low & Tide", "Mara Ellison, Tomas Reyes"));
        assert_eq!((comic.series.as_str(), comic.series_index, comic.language.as_str()), ("Harbour (2016)", Some(4.0), "en"));
        assert_eq!(t.lib.open_comic(id).unwrap().reading_mode.as_deref(), Some("rtl"));
        assert!(t.lib.files_dir().unwrap().join("Comics/Harbour #4 Low & Tide - Mara Ellison, Tomas Reyes.cbz").exists());

        let details = |info: &str| Info::new(&Document::parse(&format!("<ComicInfo>{info}</ComicInfo>")).unwrap()).details(from_name("Moon 05"));
        let of = |info: &str| (details(info).title, details(info).series, details(info).series_index);
        assert_eq!(of("<Series>Saga</Series><Volume>3</Volume>"), ("Saga, Vol. 3".into(), "Saga".into(), Some(3.0)));
        assert_eq!(of("<Series>Saga</Series><Title>Saga</Title>"), ("Saga".into(), "Saga".into(), None));
        assert_eq!(of("<Series>Saga</Series><Number>Annual 1</Number>"), ("Saga Annual 1".into(), "Saga".into(), None));
        assert_eq!(of("<Title>Low Tide</Title>"), ("Low Tide".into(), "Moon".into(), Some(5.0)));
        assert_eq!(of(""), ("Moon 05".into(), "Moon".into(), Some(5.0)));
    }

    #[test]
    fn a_comic_without_or_with_broken_info_is_still_added() {
        let t = library();
        let report = add(&t, &[file(&t, "Moon 01.cbz", 2, "<ComicInfo>"), file(&t, "Moon 02.zip", 3, "")]);
        assert_eq!((report.added.len(), report.failed.len()), (2, 0));
        let comics = t.lib.files(FileKind::Comic).unwrap();
        assert_eq!(comics.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Moon 01", "Moon 02"]);
        assert!(comics.iter().all(|c| c.cover.is_some()));
        // The copies are all CBZ files, and outlive the originals.
        fs::remove_file(t.dir.path().join("Moon 02.zip")).unwrap();
        assert!(t.lib.files_dir().unwrap().join("Comics/Moon 02.cbz").exists());
        let (page, mime) = t.lib.comic_page(report.added[1], 2).unwrap();
        assert_eq!((page, mime), (crate::samples::page_png(3, [90, 120, 150]), "image/png"));
        assert!(matches!(t.lib.comic_page(report.added[1], 3), Err(Error::NotFound)));
    }

    #[test]
    fn says_why_a_file_was_not_added() {
        let t = library();
        let dir = t.dir.path().join("mine");
        fs::create_dir_all(dir.join("more")).unwrap();
        write_cbz(&dir.join("more/Good 1.cbz"), 2, [90, 90, 90]);
        write_cbz(&dir.join("more/Not by itself.zip"), 2, [90, 91, 90]);
        fs::write(dir.join("a broken.cbz"), b"nope").unwrap();
        write_cbz(&dir.join("b empty.cbz"), 0, [90, 90, 90]);
        fs::write(dir.join("c rar.cbr"), b"Rar!\x1a\x07\x01\x00 and so on").unwrap();
        fs::write(dir.join("d really rar.cbz"), b"Rar!\x1a\x07\x00 and so on").unwrap();
        fs::write(dir.join("notes.txt"), b"skip me").unwrap();
        let book = t.dir.path().join("lantern.epub");
        write_epub(&book, &Sample::english());
        let steps = RefCell::new(Vec::new());
        let paths = [dir.clone(), book.clone()];
        let report = t.lib.add_files(FileKind::Comic, &paths, |done, total| steps.borrow_mut().push((done, total)));
        assert_eq!(report.added.len(), 1);
        let failed: Vec<_> = report.failed.iter().map(|f| (f.file.as_str(), f.code)).collect();
        assert_eq!(
            failed,
            [("a broken.cbz", "bad_archive"), ("b empty.cbz", "no_pages"), ("c rar.cbr", "rar"), ("d really rar.cbz", "rar"), ("lantern.epub", "is_book")]
        );
        assert_eq!(*steps.borrow(), (0..6).map(|n| (n, 6)).collect::<Vec<_>>());
        assert_eq!(fs::read_dir(t.lib.files_dir().unwrap().join("Comics")).unwrap().count(), 1, "nothing is left of what failed");

        let size = t.lib.files_size(FileKind::Comic, &paths);
        let sum = ["a broken.cbz", "b empty.cbz", "c rar.cbr", "d really rar.cbz", "more/Good 1.cbz"].iter().map(|f| fs::metadata(dir.join(f)).unwrap().len());
        assert_eq!(size, sum.sum::<u64>() + fs::metadata(&book).unwrap().len());

        let comic = t.lib.add_files(FileKind::Book, &[dir.join("more/Good 1.cbz")], |_, _| {});
        assert_eq!(comic.failed[0].code, "is_comic");
        assert!(t.lib.files(FileKind::Book).unwrap().is_empty());
    }

    #[test]
    fn cut_off_copies_are_cleared_away() {
        let t = library();
        let dir = t.lib.files_dir().unwrap().join("Comics");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Half.part"), b"half").unwrap();
        fs::write(dir.join("Something else.txt"), b"kept").unwrap();
        add(&t, &[file(&t, "Moon 01.cbz", 2, "")]);
        let mut left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["Moon 01.cbz", "Something else.txt"]);
    }

    #[test]
    fn progress_follows_and_survives_a_second_look() {
        let t = library();
        let id = add(&t, &[file(&t, "Moon 01.cbz", 4, "")]).added[0];
        let seen = || {
            let comic = t.lib.files(FileKind::Comic).unwrap().remove(0);
            (t.lib.open_comic(id).unwrap().page, comic.percent, comic.finished)
        };
        assert_eq!(seen(), (0, 0.0, false));
        t.lib.save_comic_progress(id, 1, 4).unwrap();
        assert_eq!(seen(), (1, 0.5, false));
        t.lib.save_comic_progress(id, 3, 4).unwrap();
        assert_eq!(seen(), (0, 1.0, true), "a finished one starts from the front");
        t.lib.save_comic_progress(id, 0, 4).unwrap();
        assert!(seen().2, "opening it is not reading it again");
        t.lib.save_comic_progress(id, 1, 4).unwrap();
        assert_eq!(seen(), (1, 0.5, false));

        let history = t.lib.history().unwrap();
        assert_eq!(history.len(), 1, "one entry per day, not one per page");
        assert_eq!((history[0].kind.as_str(), history[0].item_id, history[0].percent), ("comic", id, 0.5));
        t.lib.remove_file_with(FileKind::Comic, id, |p| Ok(fs::remove_file(p)?)).unwrap();
        assert!(t.lib.history().unwrap().is_empty());
        assert!(matches!(t.lib.open_comic(id), Err(Error::NotFound)));
    }

    #[test]
    fn issues_follow_each_other_by_number() {
        let t = library();
        let files = ["Moon 10.cbz", "Moon 2.cbz", "Moon 01.cbz", "Other 3.cbz", "Alone.cbz"].map(|n| file(&t, n, 2, n));
        let ids = add(&t, &files).added;
        let [ten, two, one, other, alone] = ids[..] else { panic!() };
        let around = |id| {
            let open = t.lib.open_comic(id).unwrap();
            (open.previous.map(|i| i.id), open.next.map(|i| i.id))
        };
        assert_eq!((around(one), around(two), around(ten)), ((None, Some(two)), (Some(one), Some(ten)), (Some(two), None)));
        assert_eq!((around(other), around(alone)), ((None, None), (None, None)));
        assert_eq!(t.lib.open_comic(one).unwrap().next.unwrap().title, "Moon 2");
        // Moving one into the series, without a number, puts it last.
        let edit = FileEdit { title: "Extra".into(), author: String::new(), series: "moon".into(), series_index: None };
        t.lib.edit_file(FileKind::Comic, alone, &edit).unwrap();
        assert_eq!((around(ten), around(alone)), ((Some(two), Some(alone)), (Some(ten), None)));
    }

    #[test]
    fn a_series_is_read_one_way() {
        let t = library();
        let ids = add(&t, &["Moon 1.cbz", "Moon 2.cbz", "Alone.cbz", "Solo.cbz"].map(|n| file(&t, n, 2, n))).added;
        t.lib.set_comic_mode(ids[0], Some("vertical")).unwrap();
        t.lib.set_comic_mode(ids[2], Some("rtl")).unwrap();
        let later = add(&t, &[file(&t, "Moon 3.cbz", 5, "")]).added[0];
        let mode = |id| t.lib.open_comic(id).unwrap().reading_mode;
        assert_eq!([ids[0], ids[1], later].map(mode), [(); 3].map(|_| Some("vertical".to_string())));
        assert_eq!((mode(ids[2]).as_deref(), mode(ids[3])), (Some("rtl"), None));
    }

    #[test]
    fn shelves_of_comics_and_books_are_separate() {
        let t = library();
        let id = add(&t, &[file(&t, "Moon 01.cbz", 2, "")]).added[0];
        let shelf = t.lib.create_group(GroupKind::ComicShelf, "Fantasy").unwrap();
        t.lib.create_group(GroupKind::Shelf, "Fantasy").unwrap();
        t.lib.set_groups(GroupKind::ComicShelf, id, &[shelf]).unwrap();
        assert_eq!(t.lib.files(FileKind::Comic).unwrap()[0].shelves, [shelf]);
        assert_eq!((t.lib.groups(GroupKind::ComicShelf).unwrap()[0].count, t.lib.groups(GroupKind::Shelf).unwrap()[0].count), (1, 0));
        t.lib.delete_group(GroupKind::ComicShelf, shelf).unwrap();
        assert!(t.lib.files(FileKind::Comic).unwrap()[0].shelves.is_empty());
    }

    #[test]
    fn the_cover_is_the_first_page_unless_changed() {
        let t = library();
        let id = add(&t, &[file(&t, "Moon 01.cbz", 2, "")]).added[0];
        let cover = || t.lib.cover_bytes(&t.lib.files(FileKind::Comic).unwrap()[0].cover.clone().unwrap()).unwrap();
        let first = cover();
        let image = t.dir.path().join("new.png");
        fs::write(&image, crate::samples::cover_png(&Sample::arabic())).unwrap();
        t.lib.set_file_cover(FileKind::Comic, id, Some(&image)).unwrap();
        assert_ne!(cover(), first);
        t.lib.set_file_cover(FileKind::Comic, id, None).unwrap();
        assert_eq!(cover(), first);
    }
}
