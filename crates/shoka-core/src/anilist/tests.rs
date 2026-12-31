//! Runs against a small stand-in for AniList that keeps one reader's list.

use super::*;
use crate::library::testing::{library, TestLibrary};
use crate::manga::ChapterDetails;
use crate::samples::page_png;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
pub(crate) struct Site {
    /// What is on the reader's list, by title number.
    list: Mutex<BTreeMap<i64, Value>>,
    saves: Mutex<Vec<Value>>,
    /// Answers with this instead, when set.
    trouble: Mutex<Option<(u16, &'static str)>>,
    user: Mutex<i64>,
    /// How often something was looked up without an account.
    pub asked_by_anyone: Mutex<usize>,
}

/// Number, title, author, format, popularity, whether it is 18+, and chapters in total.
type Title = (i64, &'static str, &'static str, &'static str, i64, bool, Option<i64>);

const TITLES: &[Title] = &[
    (1, "Frieren", "Kanehito Yamada", "MANGA", 90_000, false, None),
    (2, "Short Story", "Some One", "MANGA", 50, false, Some(10)),
    (3, "Night Things", "Some One", "MANGA", 5000, true, None),
    (4, "Spice and Wolf", "Isuna Hasekura", "NOVEL", 9000, false, None),
    (5, "Gone", "Some One", "MANGA", 5000, false, None),
];

impl Site {
    pub fn break_down(&self, down: bool) {
        *lock(&self.trouble) = down.then_some((500, "Internal Server Error"));
    }

    fn media(&self, t: &Title) -> Value {
        json!({ "id": t.0, "format": t.3, "isAdult": t.5, "chapters": t.6, "volumes": null, "popularity": t.4, "synonyms": [],
            "title": { "userPreferred": t.1, "romaji": t.1, "english": null, "native": null }, "coverImage": { "medium": null, "large": format!("https://covers.example/{}.jpg", t.0) }, "startDate": { "year": 2020 },
            "staff": { "edges": [{ "role": "Story", "node": { "name": { "full": t.2, "native": null } } }] }, "mediaListEntry": lock(&self.list).get(&t.0) })
    }

    fn answer(&self, head: &str, body: &str) -> (u16, Value) {
        if let Some((status, message)) = *lock(&self.trouble) {
            return (status, json!({ "data": null, "errors": [{ "message": message, "status": status }] }));
        }
        let request: Value = serde_json::from_str(body).unwrap();
        let (query, vars) = (request["query"].as_str().unwrap(), &request["variables"]);
        let looks_up = query.starts_with("query");
        let account = head.to_lowercase().contains("authorization: ");
        assert!(if account { head.to_lowercase().contains("bearer good.token") } else { looks_up });
        if !account {
            *lock(&self.asked_by_anyone) += 1;
        }
        let data = if query.contains("Viewer") {
            let picture = format!("http://{}/picture", head.lines().find_map(|l| l.to_lowercase().strip_prefix("host: ").map(String::from)).unwrap());
            json!({ "Viewer": { "id": *lock(&self.user) + 7, "name": "Reader", "siteUrl": "https://anilist.co/user/Reader", "avatar": { "large": picture },
                "statistics": { "manga": { "count": 12, "chaptersRead": 340, "volumesRead": 5 } } } })
        } else if query.contains("SaveMediaListEntry") {
            lock(&self.saves).push(vars.clone());
            let mut list = lock(&self.list);
            let entry = list.entry(vars["media"].as_i64().unwrap()).or_insert_with(|| json!({ "status": "CURRENT", "progress": 0, "progressVolumes": 0 }));
            for (from, to) in [("status", "status"), ("progress", "progress"), ("volumes", "progressVolumes")] {
                if !vars[from].is_null() {
                    entry[to] = vars[from].clone();
                }
            }
            json!({ "SaveMediaListEntry": { "id": 1 } })
        } else if query.contains("{ Page(") {
            let wanted = vars["text"].as_str().unwrap().to_lowercase();
            let formats = vars["formats"].to_string();
            let found: Vec<Value> = TITLES.iter().filter(|t| t.1.to_lowercase().contains(&wanted) && formats.contains(t.3)).map(|t| self.media(t)).collect();
            json!({ "Page": { "media": found } })
        } else {
            match TITLES.iter().find(|t| Some(t.0) == vars["id"].as_i64() && t.0 != 5) {
                Some(t) => json!({ "Media": self.media(t) }),
                None => return (404, json!({ "data": { "Media": null }, "errors": [{ "message": "Not Found.", "status": 404 }] })),
            }
        };
        (200, json!({ "data": data }))
    }
}

/// Reads one HTTP message: its head and body.
async fn read_message(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut data = Vec::new();
    loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).into_owned();
            let length = head.to_lowercase().lines().find_map(|l| l.strip_prefix("content-length: ")?.parse::<usize>().ok()).unwrap_or(0);
            if data.len() >= end + 4 + length {
                return Some((head, String::from_utf8_lossy(&data[end + 4..]).into_owned()));
            }
        }
        if stream.read_buf(&mut data).await.ok()? == 0 {
            return None;
        }
    }
}

async fn serve(site: Arc<Site>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let Some((head, body)) = read_message(&mut stream).await else { continue };
            let (status, kind, body) = if head.starts_with("GET /picture") {
                (200, "image/png", page_png(1, [200, 90, 90]))
            } else {
                let (status, answer) = site.answer(&head, &body);
                (status, "application/json", answer.to_string().into_bytes())
            };
            let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&body).await;
        }
    });
    address
}

#[derive(Default, Clone)]
struct MemoryVault(Arc<Mutex<Option<String>>>);

impl Vault for MemoryVault {
    fn read(&self) -> Result<Option<String>> {
        Ok(lock(&self.0).clone())
    }
    fn write(&self, token: Option<&str>) -> Result<()> {
        *lock(&self.0) = token.map(String::from);
        Ok(())
    }
}

struct Setup {
    t: TestLibrary,
    site: Arc<Site>,
    anilist: Arc<AniList>,
    vault: MemoryVault,
}

/// An AniList nobody has linked an account to.
pub(crate) async fn unlinked(lib: Arc<Library>) -> (Arc<AniList>, Arc<Site>) {
    let site = Arc::<Site>::default();
    let config = Config { api: serve(site.clone()).await, pause: Duration::ZERO, ..Config::new("42") };
    (Arc::new(AniList::new(lib, config, Box::new(MemoryVault::default()), || {})), site)
}

async fn setup() -> Setup {
    let t = library();
    let site = Arc::<Site>::default();
    let api = serve(site.clone()).await;
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let config = Config { client_id: "42".into(), api, site: "https://anilist.co".into(), port, pause: Duration::ZERO, retry: Duration::from_millis(20) };
    let lib = Arc::new(Library::open(&t.dir.path().join("data"), &t.dir.path().join("files")).unwrap());
    let vault = MemoryVault::default();
    let anilist = Arc::new(AniList::new(lib, config, Box::new(vault.clone()), || {}));
    let worker = anilist.clone();
    tokio::spawn(async move { worker.run().await });
    Setup { t, site, anilist, vault }
}

fn page() -> SignInPage {
    SignInPage { lang: "en".into(), rtl: false, done: "Linked".into(), failed: "Not <linked>".into() }
}

async fn send(port: u16, message: String) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(message.as_bytes()).await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    out
}

fn hand_over(port: u16, origin: &str, token: &str) -> String {
    format!("POST /token HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nContent-Length: {}\r\n\r\n{token}", token.len())
}

impl Setup {
    async fn link(&self) {
        let port = self.anilist.config.port;
        let anilist = self.anilist.clone();
        let linking = tokio::spawn(async move { anilist.link(page(), |_| Ok(())).await });
        self.until(|| std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()).await;
        send(port, hand_over(port, &format!("http://127.0.0.1:{port}"), "good.token")).await;
        assert!(linking.await.unwrap().unwrap());
    }

    fn add(&self, title: &str, author: &str) -> i64 {
        let id = self.t.lib.remember_manga("7", "Site", &format!("/{title}"), title).unwrap();
        self.t.lib.save_details(id, &crate::manga::MangaDetails { author: author.into(), ..Default::default() }).unwrap();
        let chapters: Vec<_> = (1..=30)
            .map(|n| ChapterDetails { key: format!("{n}"), name: format!("Chapter {n}"), number: Some(n as f64 + 0.5), ..Default::default() })
            .collect();
        self.t.lib.save_chapters(id, &chapters).unwrap();
        self.t.lib.set_in_library(id, true, false).unwrap();
        self.anilist.wake();
        id
    }

    /// Marks chapters up to this one as read.
    fn read(&self, manga: i64, chapter: usize) {
        let ids: Vec<i64> = self.t.lib.chapters(manga).unwrap().iter().take(chapter).map(|c| c.id).collect();
        self.t.lib.mark_read(&ids, true).unwrap();
        self.anilist.wake();
    }

    fn state(&self, manga: i64) -> String {
        self.anilist.listing(Some(manga), None).unwrap().map(|l| l.state).unwrap_or_default()
    }

    async fn until(&self, done: impl Fn() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it never happened; the list is {:?}", lock(&self.site.list));
    }

    /// Lets the worker finish whatever it might wrongly be doing.
    async fn settle(&self) {
        self.anilist.wake();
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    fn entry(&self, media: i64) -> Value {
        lock(&self.site.list).get(&media).cloned().unwrap_or(Value::Null)
    }
}

#[tokio::test]
async fn linking_shows_the_account_and_asks_before_sending_the_library() {
    let s = setup().await;
    let old = s.add("Frieren", "Yamada Kanehito");
    s.link().await;
    let status = s.anilist.status().unwrap();
    let account = status.account.unwrap();
    assert_eq!((account.name.as_str(), account.manga, account.chapters), ("Reader", 12, 340));
    assert!(s.t.lib.cover_bytes(&account.picture.unwrap()).is_ok());
    assert_eq!((status.off_manga, status.waiting, status.signed_out), (1, 0, false));
    assert_eq!(lock(&s.vault.0).as_deref(), Some("good.token"));
    assert!(!std::fs::read(s.t.dir.path().join("data/library.db")).unwrap().windows(10).any(|w| w == b"good.token"));

    s.read(old, 5);
    s.settle().await;
    assert!(lock(&s.site.saves).is_empty(), "nothing the reader had before is sent without asking");

    s.anilist.add_all().unwrap();
    s.until(|| s.state(old) == "on").await;
    assert_eq!(s.entry(1), json!({ "status": "CURRENT", "progress": 5, "progressVolumes": 0 }));
}

#[tokio::test]
async fn adding_and_reading_reach_the_list() {
    let s = setup().await;
    s.link().await;
    let id = s.add("Frieren", "Yamada Kanehito");
    s.until(|| s.state(id) == "on").await;
    assert_eq!(s.entry(1)["status"], "PLANNING");
    assert_eq!(s.anilist.listing(Some(id), None).unwrap().unwrap().url.unwrap(), "https://anilist.co/manga/1");

    s.read(id, 3);
    s.until(|| s.entry(1)["progress"] == 3).await;
    assert_eq!(s.entry(1)["status"], "CURRENT");

    // Reading ahead somewhere else is never undone, and neither is a removal here.
    lock(&s.site.list).insert(1, json!({ "status": "PAUSED", "progress": 20, "progressVolumes": 0 }));
    s.read(id, 8);
    s.settle().await;
    s.t.lib.mark_read(&[s.t.lib.chapters(id).unwrap()[0].id], false).unwrap();
    s.t.lib.set_in_library(id, false, false).unwrap();
    s.settle().await;
    assert_eq!(s.entry(1), json!({ "status": "PAUSED", "progress": 20, "progressVolumes": 0 }));

    // Adding it again puts it back if it was deleted there.
    lock(&s.site.list).clear();
    s.t.lib.set_in_library(id, true, false).unwrap();
    s.anilist.wake();
    s.until(|| s.entry(1)["progress"] == 8).await;
}

#[tokio::test]
async fn totals_and_adult_titles_are_respected() {
    let s = setup().await;
    s.link().await;
    let short = s.add("Short Story", "Some One");
    s.read(short, 14);
    s.until(|| s.entry(2)["progress"] == 10).await;
    let adult = s.add("Night Things", "Some One");
    s.until(|| s.state(adult) == "on").await;
    let private: Vec<_> = lock(&s.site.saves).iter().map(|v| (v["media"].as_i64().unwrap(), v["private"].clone())).collect();
    assert!(private.contains(&(3, json!(true))) && private.iter().all(|(id, p)| *id == 3 || p.is_null()));

    lock(&s.site.list).insert(3, json!({ "status": "COMPLETED", "progress": 0, "progressVolumes": 0 }));
    s.read(adult, 4);
    s.settle().await;
    assert_eq!(s.entry(3)["progress"], 0, "a finished series is left as the reader set it");
}

#[tokio::test]
async fn unknown_titles_wait_for_the_reader() {
    let s = setup().await;
    s.link().await;
    let id = s.add("Frieren (Fan Colored)", "Yamada Kanehito");
    s.until(|| s.state(id) == "unmatched").await;
    assert_eq!(s.anilist.status().unwrap().unmatched[0].manga_id, id);
    let found = s.anilist.search("frieren").await.unwrap();
    assert_eq!((found[0].id, found[0].author.as_str()), (1, "Kanehito Yamada"));
    s.anilist.choose(id, 1, "Frieren").unwrap();
    s.until(|| s.state(id) == "on").await;

    s.anilist.set_sending(id, false).unwrap();
    s.read(id, 9);
    s.settle().await;
    assert!(s.entry(1)["progress"].is_null() || s.entry(1)["progress"] == 0);

    let gone = s.add("Something", "");
    s.until(|| s.state(gone) == "unmatched").await;
    s.anilist.choose(gone, 5, "Gone").unwrap();
    s.until(|| s.state(gone) == "unmatched").await;
}

#[tokio::test]
async fn light_novels_count_volumes_and_other_books_stay_here() {
    let s = setup().await;
    s.link().await;
    let add = |hash: &str, title: &str, author: &str| {
        let db = s.t.lib.db();
        db.execute("INSERT INTO book (hash, file, title, author, added_at) VALUES (?1, ?1, ?2, ?3, 0)", [hash, title, author]).unwrap();
        db.last_insert_rowid()
    };
    let novel = add("a", "Spice and Wolf, Vol. 2 (light novel)", "Isuna Hasekura");
    let other = add("b", "Spice and Wolf", "A Cook");
    s.anilist.wake();
    let state = |id| s.anilist.listing(None, Some(id)).unwrap().map(|l| l.state).unwrap_or_default();
    s.until(|| state(novel) == "on" && state(other) == "unmatched").await;
    assert_eq!(s.entry(4)["status"], "PLANNING");
    assert!(s.anilist.status().unwrap().unmatched.is_empty());

    s.t.lib.save_book_progress(novel, 0, 0, 1.0, true).unwrap();
    s.anilist.wake();
    s.until(|| s.entry(4)["progressVolumes"] == 2).await;
    assert_eq!(s.entry(4)["status"], "CURRENT");
}

#[tokio::test]
async fn trouble_loses_nothing() {
    let s = setup().await;
    s.link().await;
    *lock(&s.site.trouble) = Some((500, "Internal Server Error"));
    let id = s.add("Frieren", "Yamada Kanehito");
    s.settle().await;
    assert_eq!(s.anilist.status().unwrap().waiting, 1);
    *lock(&s.site.trouble) = None;
    s.until(|| s.state(id) == "on").await;

    *lock(&s.site.trouble) = Some((400, "Invalid token"));
    s.read(id, 2);
    s.until(|| s.anilist.status().unwrap().signed_out).await;
    assert_eq!(*lock(&s.vault.0), None);
    assert!(matches!(s.anilist.search("x").await, Err(Error::AniListSignedOut)));

    // Signing in to the same account again carries on; a different one starts over.
    *lock(&s.site.trouble) = None;
    s.link().await;
    s.until(|| s.entry(1)["progress"] == 2).await;
    *lock(&s.site.user) = 1;
    s.link().await;
    assert_eq!(s.anilist.status().unwrap().off_manga, 1);

    s.anilist.unlink().unwrap();
    let status = s.anilist.status().unwrap();
    assert!(status.account.is_none() && !status.signed_out && status.off_manga == 0 && status.unmatched.is_empty());
    assert_eq!(*lock(&s.vault.0), None);
}

#[tokio::test]
async fn only_the_sign_in_page_can_hand_over_an_account() {
    let s = setup().await;
    let port = s.anilist.config.port;
    let anilist = s.anilist.clone();
    let opened = Arc::new(Mutex::new(String::new()));
    let linking = tokio::spawn({
        let opened = opened.clone();
        async move {
            let show = |url| {
                *lock(&opened) = url;
                Ok(())
            };
            anilist.link(page(), show).await
        }
    });
    s.until(|| !lock(&opened).is_empty()).await;
    assert_eq!(*lock(&opened), "https://anilist.co/api/v2/oauth/authorize?client_id=42&response_type=token");

    let _silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let get = |host: &str| format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let shown = send(port, get(&format!("127.0.0.1:{port}"))).await;
    assert!(shown.starts_with("HTTP/1.1 200") && shown.contains("Not &lt;linked&gt;"));
    assert!(send(port, get("evil.example")).await.starts_with("HTTP/1.1 404"));
    assert!(send(port, hand_over(port, "https://evil.example", "good.token")).await.starts_with("HTTP/1.1 404"));
    assert!(send(port, hand_over(port, &format!("http://127.0.0.1:{port}"), "<bad>")).await.starts_with("HTTP/1.1 400"));
    assert!(!linking.is_finished());

    s.anilist.cancel_link();
    assert!(!linking.await.unwrap().unwrap());
    assert!(s.anilist.status().unwrap().account.is_none());
    s.link().await;
}

/// Needs the internet: `cargo test -p shoka-core -- --ignored real_titles`. Only searches, which needs no account.
#[tokio::test]
#[ignore]
async fn real_titles_are_matched() {
    let client = Client::new(Config::new("").api, Duration::from_millis(2200));
    let cases = [
        (Kind::Manga, "Frieren: Beyond Journey's End", "YAMADA Kanehito, ABE Tsukasa", Some(118586)),
        (Kind::Manga, "One Piece", "ODA Eiichiro", Some(30013)),
        (Kind::Manga, "Solo Leveling", "Chugong", Some(105398)),
        (Kind::Manga, "Blue Box", "", Some(132182)),
        (Kind::Manga, "Monster", "Urasawa Naoki", Some(30001)),
        (Kind::Manga, "One Piece (Official Colored)", "ODA Eiichiro", None),
        (Kind::LightNovel, "Overlord", "Kugane Maruyama", Some(85976)),
        (Kind::LightNovel, "Overlord", "Max Hastings", None),
        (Kind::LightNovel, "Spice and Wolf", "Hasekura, Isuna", Some(39115)),
    ];
    for (kind, title, author, expected) in cases {
        client.turn().await;
        let found = client.search("", title, Some(kind)).await.unwrap();
        let best = matching::best(kind, title, author, &found);
        assert_eq!(best.as_ref().map(|m| m.id), expected, "{title} by {author}");
        assert!(best.is_none_or(|m| m.cover_image.large.is_some_and(|c| c.starts_with("https://"))), "a cover Discord can show");
    }
}
