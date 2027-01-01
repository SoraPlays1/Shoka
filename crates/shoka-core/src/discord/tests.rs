//! Runs against a stand-in for the Discord program, on a pipe of its own.

use super::*;
use crate::anilist::tests::{unlinked, Site};
use crate::files::FileKind;
use crate::library::testing::{library, TestLibrary};
use crate::manga::MangaDetails;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

struct Setup {
    t: TestLibrary,
    site: Arc<Site>,
    discord: Arc<Discord>,
    pipe: String,
}

/// One connection, as Discord sees it.
struct Heard(NamedPipeServer);

async fn within<T>(what: &str, work: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), work).await.unwrap_or_else(|_| panic!("took too long: {what}"))
}

async fn setup(name: &str) -> Setup {
    let t = library();
    t.lib.set_setting(SETTING, Some("yes")).unwrap();
    let lib = Arc::new(Library::open(&t.dir.path().join("data"), &t.dir.path().join("files")).unwrap());
    let (anilist, site) = unlinked(lib.clone()).await;
    let pipe = format!(r"\\.\pipe\shoka-test-{}-{name}-", std::process::id());
    let config = Config { client_id: "42".into(), pipe: pipe.clone(), pause: Duration::from_millis(300), retry: Duration::from_millis(50) };
    let discord = Arc::new(Discord::new(lib, anilist, config));
    let worker = discord.clone();
    tokio::spawn(async move { worker.run().await });
    Setup { t, site, discord, pipe }
}

impl Setup {
    /// Discord doesn't always get the first number, for example with a second one open.
    fn start_discord(&self) -> NamedPipeServer {
        ServerOptions::new().create(format!("{}2", self.pipe)).unwrap()
    }
    async fn accept(&self, pipe: NamedPipeServer) -> Heard {
        within("connecting", pipe.connect()).await.unwrap();
        let mut heard = Heard(pipe);
        assert_eq!(heard.next().await, (HELLO, json!({ "v": 1, "client_id": "42" })));
        heard.say(FRAME, json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } })).await;
        heard
    }
    fn manga(&self, title: &str, genres: &[&str]) -> i64 {
        let id = self.t.lib.remember_manga("7", "Site", &format!("/{title}"), title).unwrap();
        let genres = genres.iter().map(|g| g.to_string()).collect();
        self.t.lib.save_details(id, &MangaDetails { genres, ..Default::default() }).unwrap();
        id
    }
    fn read(&self, manga: i64, line: &str) {
        self.discord.show(Some(Reading { manga: Some(manga), line: line.into(), ..Default::default() })).unwrap();
    }
}

impl Heard {
    async fn next(&mut self) -> (u32, Value) {
        let (kind, body) = within("a message", read_frame(&mut self.0)).await.unwrap();
        (kind, serde_json::from_slice(&body).unwrap())
    }
    async fn activity(&mut self) -> Value {
        let (kind, mut message) = self.next().await;
        assert_eq!((kind, &message["cmd"], &message["args"]["pid"]), (FRAME, &json!("SET_ACTIVITY"), &json!(std::process::id())));
        message["args"]["activity"].take()
    }
    async fn say(&mut self, kind: u32, message: Value) {
        write_frame(&mut self.0, kind, message.to_string().as_bytes()).await.unwrap();
    }
    async fn hears_the_end(&mut self) {
        assert!(within("hanging up", read_frame(&mut self.0)).await.is_err());
    }
}

#[tokio::test]
async fn shows_title_place_and_cover() {
    let s = setup("shows").await;
    let pipe = s.start_discord();
    let before = now();
    let frieren = s.manga("Frieren", &["Adventure"]);
    s.read(frieren, "Chapter 1 · Page 1 of 20");
    let mut heard = s.accept(pipe).await;
    let first = heard.activity().await;
    assert_eq!((&first["details"], &first["state"]), (&json!("Frieren"), &json!("Chapter 1 · Page 1 of 20")));
    assert_eq!((&first["type"], &first["status_display_type"]), (&json!(3), &json!(2)));
    assert_eq!(first["assets"], json!({ "large_image": "https://covers.example/1.jpg", "large_text": "Frieren", "small_image": ICON, "small_text": "Shoka" }));
    let since = first["timestamps"]["start"].as_u64().unwrap();
    assert!((before..=now()).contains(&since));

    // Turning pages quickly only sends where it ends up, and the time keeps counting.
    let sent = Instant::now();
    for page in 2..=9 {
        s.read(frieren, &format!("Chapter 1 · Page {page} of 20"));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let second = heard.activity().await;
    assert!(sent.elapsed() >= Duration::from_millis(200));
    assert_eq!((&second["state"], second["timestamps"]["start"].as_u64()), (&json!("Chapter 1 · Page 9 of 20"), Some(since)));
    // The cover was only looked up once.
    assert_eq!(*s.site.asked_by_anyone.lock().unwrap(), 1);

    s.discord.show(None).unwrap();
    heard.hears_the_end().await;
}

#[tokio::test]
async fn stays_silent_when_turned_off() {
    let s = setup("off").await;
    let pipe = s.start_discord();
    let frieren = s.manga("Frieren", &[]);
    for value in [None, Some("no")] {
        s.t.lib.set_setting(SETTING, value).unwrap();
        s.read(frieren, "Chapter 1");
        assert!(tokio::time::timeout(Duration::from_millis(300), pipe.connect()).await.is_err());
    }
    assert_eq!(*s.site.asked_by_anyone.lock().unwrap(), 0);
}

#[tokio::test]
async fn keeps_adult_titles_to_itself() {
    let s = setup("adult").await;
    let pipe = s.start_discord();
    // One the source marks, and one only AniList knows about.
    s.read(s.manga("Some Title", &["Romance", "Hentai"]), "Chapter 1");
    let mut heard = s.accept(pipe).await;
    assert_eq!(heard.activity().await, Value::Null);
    assert_eq!(*s.site.asked_by_anyone.lock().unwrap(), 0);
    s.read(s.manga("Night Things", &[]), "Chapter 1");
    assert_eq!(heard.activity().await, Value::Null);
    // Another title straight after it is shown again.
    s.read(s.manga("Frieren", &[]), "Chapter 1");
    assert_eq!(heard.activity().await["details"], "Frieren");
}

#[tokio::test]
async fn waits_until_anilist_can_tell() {
    let s = setup("trouble").await;
    let pipe = s.start_discord();
    s.site.break_down(true);
    s.read(s.manga("Night Things", &[]), "Chapter 1");
    let mut heard = s.accept(pipe).await;
    assert!(tokio::time::timeout(Duration::from_millis(300), read_frame(&mut heard.0)).await.is_err());
    s.site.break_down(false);
    assert_eq!(heard.activity().await, Value::Null);
}

#[tokio::test]
async fn shows_the_icon_for_titles_anilist_does_not_have() {
    let s = setup("icon").await;
    let pipe = s.start_discord();
    s.read(s.manga("Moon Harbour", &[]), "");
    let activity = s.accept(pipe).await.activity().await;
    assert_eq!(activity["assets"], json!({ "large_image": ICON, "large_text": "Moon Harbour" }));
    assert!(activity.get("state").is_none());
}

#[tokio::test]
async fn finds_discord_again() {
    let s = setup("again").await;
    s.read(s.manga("Frieren", &[]), "Chapter 1");
    // Discord is opened later, asks whether Shoka is still there, and is closed and opened again.
    tokio::time::sleep(Duration::from_millis(120)).await;
    let mut heard = s.accept(s.start_discord()).await;
    assert_eq!(heard.activity().await["details"], "Frieren");
    heard.say(PING, json!({ "n": 5 })).await;
    assert_eq!(heard.next().await, (PONG, json!({ "n": 5 })));
    drop(heard);
    let mut heard = s.accept(s.start_discord()).await;
    assert_eq!(heard.activity().await["details"], "Frieren");
    heard.say(CLOSE, json!({ "code": 4000, "message": "Invalid Client ID" })).await;
    heard.hears_the_end().await;
}

#[tokio::test]
async fn shows_comics_by_their_series() {
    let s = setup("comics").await;
    let pipe = s.start_discord();
    let add = |name: &str, info: &str| {
        let path = s.t.dir.path().join(name);
        crate::samples::write_comic(&path, 2, [90, 90, 90], info);
        s.t.lib.add_files(FileKind::Comic, &[path], |_, _| {}).added[0]
    };
    let read = |comic: i64| s.discord.show(Some(Reading { comic: Some(comic), line: "Page 1 of 2".into(), ..Default::default() })).unwrap();
    read(add("Moon Harbour 01 (2016).cbz", ""));
    let mut heard = s.accept(pipe).await;
    let activity = heard.activity().await;
    assert_eq!((&activity["details"], &activity["state"]), (&json!("Moon Harbour"), &json!("Page 1 of 2")));
    assert_eq!(activity["assets"], json!({ "large_image": ICON, "large_text": "Moon Harbour" }));
    // What a comic says about itself is enough to keep it out, and so is AniList.
    let asked = *s.site.asked_by_anyone.lock().unwrap();
    read(add("Plain Name.cbz", "<ComicInfo><AgeRating>Adults Only 18+</AgeRating></ComicInfo>"));
    assert_eq!(heard.activity().await, Value::Null);
    assert_eq!(*s.site.asked_by_anyone.lock().unwrap(), asked);
    read(add("Night Things v01.cbz", "<ComicInfo/>"));
    assert_eq!(heard.activity().await, Value::Null);
}

#[test]
fn lines_fit() {
    assert_eq!(line(" Frieren "), "Frieren");
    assert_eq!(line("Reading \u{2068}Chapter 1\u{2069}"), "Reading Chapter 1");
    assert_eq!(line("X").encode_utf16().count(), 3);
    let long = line(&"👻".repeat(100));
    assert!(long.ends_with("👻…") && (127..=128).contains(&long.encode_utf16().count()));
    assert_eq!(line(&"a".repeat(128)), "a".repeat(128));
    assert_eq!(line(&"a".repeat(129)), format!("{}…", "a".repeat(127)));
}
