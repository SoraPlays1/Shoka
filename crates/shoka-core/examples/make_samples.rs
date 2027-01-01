//! Fills a folder with made-up books, comics and manga for trying the app by hand:
//! cargo run -p shoka-core --features samples --example make_samples -- some/folder

use shoka_core::samples::{write_cbz, write_comic, write_epub, Cover, Sample};
use std::fs::{create_dir_all, write};
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).expect("give a folder to fill"));
    let books = root.join("books");
    let series = root.join("manga/Moon Harbour");
    create_dir_all(&books).unwrap();
    create_dir_all(&series).unwrap();
    write_epub(&books.join("lantern.epub"), &Sample { series: Some(("Harbour", 1.0)), ..Sample::english() });
    write_epub(&books.join("arabic.epub"), &Sample::arabic());
    write_epub(&books.join("japanese.epub"), &Sample::japanese());
    write_epub(&books.join("plain.epub"), &Sample { title: "Notes on a Quiet Sea", author: "Tomas Reyes", cover: Cover::None, ..Sample::english() });
    write_epub(
        &books.join("old style.epub"),
        &Sample { title: "The Salt Road", author: "Ines Duarte", cover: Cover::Epub2Meta, color: [96, 70, 40], ..Sample::english() },
    );
    write_epub(&books.join("locked.epub"), &Sample { title: "Locked", encryption: Some("http://www.w3.org/2001/04/xmlenc#aes128-cbc"), ..Sample::english() });
    write(books.join("broken.epub"), b"not a book").unwrap();
    for ch in 1..=3 {
        write_cbz(&series.join(format!("Chapter {ch}.cbz")), 7, [70 + ch * 30, 96, 150]);
    }
    write_cbz(&root.join("manga/Paper Tigers.cbz"), 5, [170, 92, 70]);

    let comics = root.join("comics");
    create_dir_all(comics.join("Night Ferry")).unwrap();
    for n in 1..=12 {
        write_cbz(&comics.join(format!("Night Ferry/Night Ferry {n:03} (2016) (Digital).cbz")), 6, [60, 70 + n * 12, 110]);
    }
    let info = "<ComicInfo><Title>Low Tide</Title><Series>Harbour Lights</Series><Number>1</Number><Volume>2019</Volume><Writer>Mara Ellison</Writer><LanguageISO>en</LanguageISO></ComicInfo>";
    write_comic(&comics.join("hl1.cbz"), 9, [150, 120, 60], info);
    write_comic(&comics.join("حكايات المرفأ 01.cbz"), 5, [140, 70, 90], "<ComicInfo><Manga>YesAndRightToLeft</Manga></ComicInfo>");
    write_cbz(&comics.join("The Glass Orchard.cbz"), 4, [90, 130, 90]);
    write(comics.join("old.cbr"), b"Rar!\x1a\x07\x01\x00").unwrap();
    write(comics.join("broken.cbz"), b"not a comic").unwrap();
}
