//! Made-up books and comics for tests and for trying the app by hand. Never part of a released build.

use image::{ImageFormat, Rgb, RgbImage};
use std::io::{Cursor, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cover {
    Epub3,
    Epub2Meta,
    GuidePage,
    FirstPageOnly,
    None,
}

#[derive(Debug, Clone)]
pub struct Sample {
    pub title: &'static str,
    pub author: &'static str,
    pub language: &'static str,
    pub direction: Option<&'static str>,
    pub series: Option<(&'static str, f64)>,
    pub cover: Cover,
    pub color: [u8; 3],
    pub encryption: Option<&'static str>,
    pub vertical: bool,
    pub paragraph: &'static str,
    pub chapter_word: &'static str,
}

impl Sample {
    pub fn english() -> Sample {
        Sample {
            title: "The Lantern Keeper",
            author: "Mara Ellison",
            language: "en",
            direction: None,
            series: None,
            cover: Cover::Epub3,
            color: [38, 84, 92],
            encryption: None,
            vertical: false,
            paragraph: "The lamp had burned for forty years before anyone thought to ask who filled it. Each evening the keeper climbed the hundred and twelve steps with a can of oil in one hand and a book in the other, and each morning the harbour woke to find both of them empty.",
            chapter_word: "Chapter",
        }
    }

    pub fn arabic() -> Sample {
        Sample {
            title: "حارس المنارة",
            author: "ليلى منصور",
            language: "ar",
            color: [122, 62, 44],
            paragraph: "ظلّ المصباح مضيئًا أربعين عامًا قبل أن يخطر ببال أحد أن يسأل من الذي يملؤه بالزيت. كان الحارس يصعد الدرجات كل مساء وفي يده كتاب، وكانت المدينة تستيقظ كل صباح على ضوء هادئ يشبه الوعد.",
            chapter_word: "الفصل",
            ..Sample::english()
        }
    }

    pub fn japanese() -> Sample {
        Sample {
            title: "灯台守",
            author: "森野 灯",
            language: "ja",
            direction: Some("rtl"),
            vertical: true,
            color: [58, 52, 96],
            paragraph: "その灯りは四十年のあいだ燃えつづけていたが、誰が油を注いでいるのかを尋ねる者はいなかった。灯台守は毎晩、片手に油の缶を、もう片方の手に本を持って百十二段の階段をのぼった。",
            chapter_word: "第",
            ..Sample::english()
        }
    }
}

fn png(image: RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

pub fn cover_png(sample: &Sample) -> Vec<u8> {
    let [r, g, b] = sample.color.map(f32::from);
    png(RgbImage::from_fn(400, 600, |x, y| {
        let (dx, dy) = (x as f32 - 200.0, y as f32 - 235.0);
        let shade = 1.25 - y as f32 / 900.0;
        if (dx * dx + dy * dy).sqrt() < 92.0 {
            Rgb([246, 214, 140])
        } else if y > 420 && ((x as f32 / 34.0).sin() * 12.0 + 440.0) < y as f32 {
            Rgb([r, g, b].map(|c| (c * 0.55) as u8))
        } else {
            Rgb([r, g, b].map(|c| (c * shade).min(255.0) as u8))
        }
    }))
}

/// A comic page: panel borders plus one filled square per page number, so the order is visible.
pub fn page_png(page: u32, tint: [u8; 3]) -> Vec<u8> {
    png(RgbImage::from_fn(700, 1000, |x, y| {
        let border = !(24..=676).contains(&x) || !(24..=976).contains(&y) || (488..512).contains(&y) || (y < 488 && (338..362).contains(&x));
        let (col, row) = (x.wrapping_sub(60) / 60, y.wrapping_sub(560) / 60);
        let in_grid = x >= 60 && y >= 560 && col < 9 && row < 6 && (x - 60) % 60 < 40 && (y - 560) % 60 < 40;
        if border {
            Rgb([250, 250, 247])
        } else if in_grid && row * 9 + col < page {
            Rgb([30, 30, 34])
        } else {
            let k = 0.75 + (x + y) as f32 / 6800.0;
            Rgb(tint.map(|c| (f32::from(c) * k).min(255.0) as u8))
        }
    }))
}

pub fn write_cbz(path: &Path, pages: u32, tint: [u8; 3]) {
    write_comic(path, pages, tint, "<ComicInfo/>");
}

/// The same, with a `ComicInfo.xml` that says something.
pub fn write_comic(path: &Path, pages: u32, tint: [u8; 3], info: &str) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for n in 1..=pages {
        zip.start_file(format!("{n}.png"), SimpleFileOptions::default()).unwrap();
        zip.write_all(&page_png(n, tint)).unwrap();
    }
    zip.start_file("ComicInfo.xml", SimpleFileOptions::default()).unwrap();
    zip.write_all(info.as_bytes()).unwrap();
    zip.finish().unwrap();
}

pub fn write_epub(path: &Path, s: &Sample) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let mut add = |name: &str, data: &[u8]| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    };

    add(
        "META-INF/container.xml",
        br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    if let Some(algorithm) = s.encryption {
        add(
            "META-INF/encryption.xml",
            format!(r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/></enc:EncryptedData></encryption>"#).as_bytes(),
        );
    }

    let (mut meta, mut manifest, mut spine, mut guide) = (String::new(), String::new(), String::new(), String::new());
    let cover_page = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Cover</title></head><body><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 400 600"><image width="400" height="600" xlink:href="../images/front.png"/></svg></body></html>"#;
    match s.cover {
        Cover::Epub3 => manifest += r#"<item id="img1" href="images/front.png" media-type="image/png" properties="cover-image"/>"#,
        Cover::Epub2Meta => {
            meta += r#"<meta name="cover" content="img1"/>"#;
            manifest += r#"<item id="img1" href="images/front.png" media-type="image/png"/>"#;
        }
        Cover::GuidePage | Cover::FirstPageOnly => {
            manifest +=
                r#"<item id="img1" href="images/front.png" media-type="image/png"/><item id="p0" href="text/p0.xhtml" media-type="application/xhtml+xml"/>"#;
            spine += r#"<itemref idref="p0"/>"#;
            if s.cover == Cover::GuidePage {
                guide += r#"<guide><reference type="cover" href="text/p0.xhtml"/></guide>"#;
            }
            add("OEBPS/text/p0.xhtml", cover_page.as_bytes());
        }
        Cover::None => {}
    }
    if s.cover != Cover::None {
        add("OEBPS/images/front.png", &cover_png(s));
    }
    if let Some((name, n)) = s.series {
        meta += &format!(r##"<meta property="belongs-to-collection" id="c1">{name}</meta><meta refines="#c1" property="group-position">{n}</meta>"##);
    }

    let (mut nav, dir) = (String::new(), if crate::epub::is_rtl_language(s.language) { "rtl" } else { "ltr" });
    for ch in 1..=3 {
        manifest += &format!(r#"<item id="c{ch}" href="text/ch{ch}.xhtml" media-type="application/xhtml+xml"/>"#);
        spine += &format!(r#"<itemref idref="c{ch}"/>"#);
        nav += &format!(r#"<li><a href="text/ch{ch}.xhtml">{} {ch}</a>"#, s.chapter_word);
        if ch == 1 {
            nav += r#"<ol><li><a href="text/ch1.xhtml#part-two">2</a></li></ol>"#;
        }
        nav += "</li>";
        let paragraphs: String = (1..=30)
            .map(|p| {
                let id = if p == 16 { r#" id="part-two""# } else { "" };
                let extra = if p == 8 { r#" <a href="ch3.xhtml">&nbsp;&rarr;</a>"# } else { "" };
                format!("<p{id}>{ch}.{p}. {}{extra}</p>", s.paragraph)
            })
            .collect();
        add(
            &format!("OEBPS/text/ch{ch}.xhtml"),
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml" xml:lang="{lang}" dir="{dir}"><head><title/><link rel="stylesheet" type="text/css" href="../style.css"/><script>document.title = "script ran"; window.top.shokaScriptRan = true;</script></head><body onload="window.top.shokaScriptRan = true"><a id="top"/><h1>{word} {ch}</h1>{paragraphs}</body></html>"#,
                lang = s.language,
                word = s.chapter_word
            )
            .as_bytes(),
        );
    }
    let writing = if s.vertical { "html { writing-mode: vertical-rl; }" } else { "" };
    add("OEBPS/style.css", format!("{writing} h1 {{ font-weight: 600; }} p {{ text-indent: 1.4em; margin: 0; }}").as_bytes());
    add(
        "OEBPS/nav.xhtml",
        format!(r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>"#).as_bytes(),
    );
    let direction = s.direction.map(|d| format!(r#" page-progression-direction="{d}""#)).unwrap_or_default();
    add(
        "OEBPS/book.opf",
        format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:language>{}</dc:language>{meta}</metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="css" href="style.css" media-type="text/css"/>{manifest}</manifest><spine{direction}>{spine}</spine>{guide}</package>"#,
            s.title, s.author, s.language
        )
        .as_bytes(),
    );
    zip.finish().unwrap();
}
