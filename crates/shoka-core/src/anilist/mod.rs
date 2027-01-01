//! Links the reader's AniList account and keeps their list there up to date with what they add and read.
//!
//! The database remembers what was last sent, and [`AniList::run`] sends whatever differs. Being offline or closing the app
//! therefore loses nothing. Nothing is ever taken off the reader's list, and progress on it never goes down.

mod client;
mod matching;
mod sign_in;

pub use sign_in::Page as SignInPage;

use crate::error::{Error, Result};
use crate::library::Library;
use crate::manga::LOCAL;
use crate::util::{is_volume, volume_number, without_volume};
pub(crate) use client::Kind;
use client::{Change, Client, Entry, Media, Viewer};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{oneshot, Notify};

const ACCOUNT: &str = "anilist_account";
const LONGEST_RETRY: Duration = Duration::from_secs(15 * 60);

pub struct Config {
    /// The number AniList gave Shoka. Without one there is nothing to link to, and the interface hides all of this.
    pub client_id: String,
    pub api: String,
    pub site: String,
    /// Where the browser returns to after signing in. Has to match what is registered at AniList.
    pub port: u16,
    /// Time between requests in the background.
    pub pause: Duration,
    /// Time before trying again when AniList can't be reached. Doubles each time.
    pub retry: Duration,
}

impl Config {
    pub fn new(client_id: &str) -> Config {
        Config {
            client_id: client_id.into(),
            api: "https://graphql.anilist.co".into(),
            site: "https://anilist.co".into(),
            port: 47615,
            pause: Duration::from_millis(2200),
            retry: Duration::from_secs(30),
        }
    }
}

/// Keeps the sign-in, which gives nearly full access to the reader's account.
pub trait Vault: Send + Sync {
    fn read(&self) -> Result<Option<String>>;
    fn write(&self, token: Option<&str>) -> Result<()>;
}

/// The system's own password store: Credential Manager on Windows.
pub struct SystemVault(pub String);

impl SystemVault {
    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new("Shoka", &self.0).map_err(vault_error)
    }
}

fn vault_error(e: keyring::Error) -> Error {
    Error::Other(format!("the system's password store failed: {e}"))
}

impl Vault for SystemVault {
    fn read(&self) -> Result<Option<String>> {
        match self.entry()?.get_secret() {
            Ok(secret) => Ok(String::from_utf8(secret).ok()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(vault_error(e)),
        }
    }
    fn write(&self, token: Option<&str>) -> Result<()> {
        let entry = self.entry()?;
        match token {
            // As bytes, because as text a sign-in could be too long for Windows.
            Some(token) => entry.set_secret(token.as_bytes()).map_err(vault_error),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(vault_error(e)),
            },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub url: String,
    /// The profile picture, saved the way covers are.
    pub picture: Option<String>,
    picture_url: Option<String>,
    pub manga: i64,
    pub chapters: i64,
    pub volumes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub available: bool,
    pub account: Option<Account>,
    /// AniList stopped accepting the sign-in, which happens after a year or when the reader takes access away there.
    pub signed_out: bool,
    /// Still to be sent.
    pub waiting: i64,
    /// In the library since before linking, and not asked for.
    pub off_manga: i64,
    pub off_books: i64,
    pub unmatched: Vec<Unmatched>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Unmatched {
    pub manga_id: i64,
    pub title: String,
    pub cover: Option<String>,
}

/// How one manga or book stands with AniList.
#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    pub state: String,
    pub title: String,
    pub url: Option<String>,
}

/// A title to choose from when Shoka can't tell by itself.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub other_title: String,
    pub author: String,
    pub year: Option<i64>,
    pub format: String,
    pub cover: Option<String>,
    pub adult: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Reading {
    started: bool,
    chapters: i64,
    volumes: i64,
}

impl Reading {
    fn is_past(&self, sent: &Reading) -> bool {
        (self.started && !sent.started) || self.chapters > sent.chapters || self.volumes > sent.volumes
    }
}

/// A manga or book, as far as finding it on AniList goes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Work {
    kind: Kind,
    /// Its number there, if that is already known.
    media_id: Option<i64>,
    pub title: String,
    series: String,
    author: String,
}

impl Work {
    pub fn new(kind: Kind, media_id: Option<i64>, title: String, series: String, author: String) -> Work {
        Work { kind, media_id, title, series, author }
    }
}

/// What AniList tells anyone about a work.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Public {
    pub cover: Option<String>,
    pub adult: bool,
}

/// Something whose AniList entry is behind.
#[derive(Debug, Clone)]
struct Item {
    id: i64,
    work: Work,
    reading: Reading,
}

pub struct AniList {
    lib: Arc<Library>,
    config: Config,
    client: Client,
    vault: Box<dyn Vault>,
    token: Mutex<Option<String>>,
    wake: Notify,
    linking: Mutex<Option<oneshot::Sender<()>>>,
    notify: Box<dyn Fn() + Send + Sync>,
}

impl AniList {
    /// `notify` is called whenever [`AniList::status`] may have changed.
    pub fn new(lib: Arc<Library>, config: Config, vault: Box<dyn Vault>, notify: impl Fn() + Send + Sync + 'static) -> AniList {
        let linked = matches!(lib.setting(ACCOUNT), Ok(Some(_)));
        let token = if linked { vault.read() } else { Ok(None) };
        let token = token.unwrap_or_else(|e| {
            tracing::error!("could not read the AniList sign-in: {e}");
            None
        });
        let client = Client::new(config.api.clone(), config.pause);
        AniList { lib, config, client, vault, token: Mutex::new(token), wake: Notify::new(), linking: Mutex::default(), notify: Box::new(notify) }
    }

    fn token(&self) -> Option<String> {
        lock(&self.token).clone()
    }

    fn account(&self) -> Result<Option<Account>> {
        Ok(self.lib.setting(ACCOUNT)?.and_then(|a| serde_json::from_str(&a).ok()))
    }

    fn save_account(&self, account: &Account) -> Result<()> {
        self.lib.set_setting(ACCOUNT, Some(&serde_json::to_string(account).map_err(|e| Error::Other(e.to_string()))?))
    }

    pub fn status(&self) -> Result<Status> {
        let account = self.account()?;
        let (waiting, off_manga, off_books) = self.lib.anilist_counts()?;
        Ok(Status {
            available: !self.config.client_id.is_empty(),
            signed_out: account.is_some() && self.token().is_none(),
            account,
            waiting,
            off_manga,
            off_books,
            unmatched: self.lib.anilist_unmatched()?,
        })
    }

    /// Has the reader sign in through their browser, which `open` should show the given address in.
    /// Returns whether an account was linked: they can also say no, or start over.
    pub async fn link(&self, page: SignInPage, open: impl FnOnce(String) -> Result<()>) -> Result<bool> {
        if self.config.client_id.is_empty() {
            return Err(Error::NotFound);
        }
        let (cancel, cancelled) = oneshot::channel();
        // Replacing the previous attempt ends it.
        *lock(&self.linking) = Some(cancel);
        let sign_in = sign_in::SignIn::listen(self.config.port).await?;
        open(format!("{}/api/v2/oauth/authorize?client_id={}&response_type=token", self.config.site, self.config.client_id))?;
        let token = tokio::select! {
            token = sign_in.token(page) => token?,
            _ = cancelled => None,
            _ = tokio::time::sleep(Duration::from_secs(15 * 60)) => None,
        };
        let Some(token) = token else { return Ok(false) };

        let viewer = self.client.viewer(&token).await?;
        let known = self.account()?.filter(|a| a.id == viewer.id);
        if known.is_none() {
            // Before the sign-in is in place, so that nothing the reader already had is sent without asking.
            self.lib.anilist_start_over(true)?;
        }
        self.vault.write(Some(&token))?;
        self.update_account(known.unwrap_or_default(), viewer).await?;
        *lock(&self.token) = Some(token);
        self.wake();
        (self.notify)();
        Ok(true)
    }

    pub fn cancel_link(&self) {
        lock(&self.linking).take();
    }

    /// Forgets the account. The reader's list on AniList stays as it is.
    pub fn unlink(&self) -> Result<()> {
        *lock(&self.token) = None;
        self.vault.write(None)?;
        if let Some(account) = self.account()? {
            self.lib.delete_cover(account.picture);
        }
        self.lib.set_setting(ACCOUNT, None)?;
        self.lib.anilist_start_over(false)?;
        (self.notify)();
        Ok(())
    }

    /// Fetches the reader's name, picture and numbers again.
    pub async fn refresh_account(&self) -> Result<()> {
        let (Some(token), Some(account)) = (self.token(), self.account()?) else { return Ok(()) };
        match self.client.viewer(&token).await {
            Ok(viewer) if viewer.id == account.id && self.token().is_some() => self.update_account(account, viewer).await?,
            Ok(_) => return Ok(()),
            Err(Error::AniListSignedOut) => self.sign_out(),
            Err(e) => return Err(e),
        }
        (self.notify)();
        Ok(())
    }

    async fn update_account(&self, before: Account, viewer: Viewer) -> Result<()> {
        let numbers = viewer.statistics.manga;
        let mut account = Account {
            id: viewer.id,
            url: viewer.site_url.filter(|u| u.starts_with("https://")).unwrap_or_else(|| format!("{}/user/{}", self.config.site, viewer.id)),
            name: viewer.name,
            picture: before.picture,
            picture_url: before.picture_url,
            manga: numbers.count,
            chapters: numbers.chapters_read,
            volumes: numbers.volumes_read,
        };
        if let Some(url) = viewer.avatar.large.filter(|u| account.picture.is_none() || account.picture_url.as_ref() != Some(u)) {
            // Being without the picture is no reason to fail.
            match self.client.picture(&url).await {
                Ok(bytes) => {
                    if let Some(new) = self.lib.save_cover("anilist", &bytes, "") {
                        self.lib.delete_cover(account.picture.replace(new));
                        account.picture_url = Some(url);
                    }
                }
                Err(e) => tracing::warn!("no AniList profile picture: {e}"),
            }
        }
        self.save_account(&account)
    }

    fn sign_out(&self) {
        tracing::warn!("AniList no longer accepts the sign-in");
        *lock(&self.token) = None;
        if let Err(e) = self.vault.write(None) {
            tracing::error!("could not remove the old AniList sign-in: {e}");
        }
    }

    /// Call after the library or the reading progress has changed.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Sends changes for as long as the app is open.
    pub async fn run(&self) {
        let mut retry = self.config.retry;
        // What AniList refused is left alone until the app is opened again, so it can't hold up the rest.
        let mut refused = HashSet::new();
        let mut sent = false;
        loop {
            let wait = match self.send_next(&mut refused).await {
                Ok(true) => {
                    retry = self.config.retry;
                    sent = true;
                    (self.notify)();
                    continue;
                }
                Ok(false) => {
                    // The numbers on the profile have changed with the list.
                    if std::mem::take(&mut sent) {
                        self.client.turn().await;
                        if let Err(e) = self.refresh_account().await {
                            tracing::warn!("could not refresh the AniList profile: {e}");
                        }
                    }
                    self.wake.notified().await;
                    continue;
                }
                Err(Error::AniListBusy(seconds)) => {
                    // Asking again any sooner could get the reader blocked.
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                    continue;
                }
                Err(Error::AniListSignedOut) => {
                    self.sign_out();
                    (self.notify)();
                    continue;
                }
                Err(e) => {
                    tracing::warn!("AniList is behind and will be tried again in {} s: {e}", retry.as_secs());
                    let wait = retry;
                    retry = (retry * 2).min(LONGEST_RETRY);
                    wait
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// Brings one entry up to date. Returns false when there was nothing to do.
    async fn send_next(&self, refused: &mut HashSet<i64>) -> Result<bool> {
        let Some(token) = self.token() else { return Ok(false) };
        self.lib.anilist_notice_new()?;
        let Some(item) = self.lib.anilist_next(refused)? else { return Ok(false) };
        match self.send(&token, &item).await {
            Ok(Some(media)) => self.lib.anilist_sent(&item, &media)?,
            // Either there is no sure match, or the title has since been taken off AniList.
            Ok(None) | Err(Error::NotFound) => self.lib.anilist_no_match(&item)?,
            Err(Error::AniList(problem)) => {
                tracing::warn!("AniList refused \"{}\": {problem}", item.work.title);
                refused.insert(item.id);
            }
            Err(e) => return Err(e),
        }
        Ok(true)
    }

    async fn send(&self, token: &str, item: &Item) -> Result<Option<Media>> {
        let media = match item.work.media_id {
            Some(id) => {
                self.client.turn().await;
                Some(self.client.media(token, id).await?)
            }
            None => self.find(token, &item.work).await?,
        };
        let Some(media) = media else { return Ok(None) };
        if let Some(change) = change_for(&media, &item.reading) {
            self.client.turn().await;
            self.client.save(token, media.id, &change).await?;
        }
        Ok(Some(media))
    }

    async fn find(&self, token: &str, work: &Work) -> Result<Option<Media>> {
        let titles = match work.kind {
            Kind::Manga => vec![work.title.clone()],
            Kind::Comic => vec![without_volume(&work.title)],
            Kind::LightNovel if work.author.is_empty() => vec![],
            Kind::LightNovel => matching::book_titles(&work.title, &work.series),
        };
        for title in titles {
            self.client.turn().await;
            let found = self.client.search(token, &title, Some(work.kind)).await?;
            if let Some(media) = matching::best(work.kind, &title, &work.author, &found) {
                return Ok(Some(media));
            }
        }
        Ok(None)
    }

    /// Works without an account, and never uses the reader's.
    pub(crate) async fn look_up(&self, work: &Work) -> Result<Public> {
        let media = match work.media_id {
            Some(id) => {
                self.client.turn().await;
                match self.client.media("", id).await {
                    Err(Error::NotFound) => None,
                    media => Some(media?),
                }
            }
            None => self.find("", work).await?,
        };
        Ok(media.map(|m| Public { cover: m.cover_image.large, adult: m.is_adult == Some(true) }).unwrap_or_default())
    }

    pub fn listing(&self, manga: Option<i64>, book: Option<i64>) -> Result<Option<Listing>> {
        let row = self.lib.anilist_row(manga, book)?;
        Ok(row.map(|(state, media, title)| Listing { state, title, url: media.map(|id| format!("{}/manga/{id}", self.config.site)) }))
    }

    pub async fn search(&self, text: &str) -> Result<Vec<Candidate>> {
        let token = self.token().ok_or(Error::AniListSignedOut)?;
        let found = self.client.search(&token, text.trim(), None).await?;
        let candidate = |m: Media| {
            let title = m.shown_title();
            let other = [&m.title.english, &m.title.romaji].into_iter().flatten().find(|t| !t.eq_ignore_ascii_case(&title)).cloned();
            let mut author: Vec<String> = m.makers().filter_map(|n| Some(n.full.as_ref()?.trim().to_string())).collect();
            author.dedup();
            author.truncate(2);
            Candidate {
                id: m.id,
                other_title: other.unwrap_or_default(),
                author: author.join(", "),
                year: m.start_date.year,
                format: m.format.unwrap_or_default().to_lowercase(),
                cover: m.cover_image.medium,
                adult: m.is_adult == Some(true),
                title,
            }
        };
        Ok(found.into_iter().map(candidate).collect())
    }

    /// Uses the title the reader picked for a manga.
    pub fn choose(&self, manga: i64, media: i64, title: &str) -> Result<()> {
        self.lib.anilist_choose(manga, media, title)?;
        self.wake();
        (self.notify)();
        Ok(())
    }

    /// Starts or stops keeping one manga up to date. Stopping leaves it on the reader's list.
    pub fn set_sending(&self, manga: i64, on: bool) -> Result<()> {
        self.lib.anilist_set_sending(manga, on)?;
        self.wake();
        (self.notify)();
        Ok(())
    }

    /// Sends everything that was in the library before linking.
    pub fn add_all(&self) -> Result<()> {
        self.lib.anilist_add_all()?;
        self.wake();
        (self.notify)();
        Ok(())
    }
}

/// What has to change on the reader's list, if anything.
fn change_for(media: &Media, reading: &Reading) -> Option<Change> {
    // Sources count extras AniList doesn't, so stay within its own total.
    let within = |n: i64, total: Option<i64>| total.filter(|t| *t > 0).map_or(n, |t| n.min(t));
    let chapters = within(reading.chapters, media.chapters);
    let volumes = within(reading.volumes, media.volumes);
    let Some(entry) = &media.media_list_entry else {
        return Some(Change {
            status: Some(if reading.started { "CURRENT" } else { "PLANNING" }),
            progress: (chapters > 0).then_some(chapters),
            volumes: (volumes > 0).then_some(volumes),
            // Lists are public. 18+ titles go on it without telling everyone.
            private: media.is_adult.filter(|adult| *adult),
        });
    };
    // Someone who finished a series or is reading it again keeps their own count.
    if matches!(entry.status.as_deref(), Some("COMPLETED" | "REPEATING")) {
        return None;
    }
    let Entry { status, progress, progress_volumes } = entry;
    let change = Change {
        status: (reading.started && status.as_deref() == Some("PLANNING")).then_some("CURRENT"),
        progress: Some(chapters).filter(|c| *c > progress.unwrap_or(0)),
        volumes: Some(volumes).filter(|v| *v > progress_volumes.unwrap_or(0)),
        private: None,
    };
    (change != Change::default()).then_some(change)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Manga rows that count: in the library, and with their files present.
const MANGA_HERE: &str = "(SELECT in_library AND NOT missing FROM manga m WHERE m.id = a.manga_id)";

impl Library {
    /// Forgets everything about AniList. With `keep_out`, what is in the library now stays off the list until the reader asks.
    fn anilist_start_over(&self, keep_out: bool) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM anilist", [])?;
        if keep_out {
            tx.execute("INSERT INTO anilist (manga_id, state) SELECT id, 'off' FROM manga WHERE in_library", [])?;
            tx.execute("INSERT INTO anilist (book_id, state) SELECT id, 'off' FROM book", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Lists what was added since the last time.
    fn anilist_notice_new(&self) -> Result<()> {
        let db = self.db();
        db.execute(
            "INSERT INTO anilist (manga_id, state) SELECT id, 'new' FROM manga m
             WHERE in_library AND NOT missing AND NOT EXISTS (SELECT 1 FROM anilist a WHERE a.manga_id = m.id)",
            [],
        )?;
        db.execute("INSERT INTO anilist (book_id, state) SELECT id, 'new' FROM book b WHERE NOT EXISTS (SELECT 1 FROM anilist a WHERE a.book_id = b.id)", [])?;
        Ok(())
    }

    /// The next entry to bring up to date: reading first, since the reader is in the middle of it, then the latest additions.
    fn anilist_next(&self, skip: &HashSet<i64>) -> Result<Option<Item>> {
        struct Row {
            item: Item,
            new: bool,
            sent: Reading,
            manga: Option<(i64, bool)>,
        }
        let db = self.db();
        let mut q = db.prepare_cached(&format!(
            "SELECT a.id, a.state = 'new', a.media_id, a.started, a.chapters, a.volumes, m.id, m.source_id = ?1,
                    COALESCE(m.title, b.title), COALESCE(m.author, b.author), COALESCE(b.series, ''), b.series_index, b.percent, b.finished
             FROM anilist a LEFT JOIN manga m ON m.id = a.manga_id LEFT JOIN book b ON b.id = a.book_id
             WHERE a.state IN ('new', 'on') AND (a.book_id IS NOT NULL OR {MANGA_HERE}) ORDER BY a.state = 'new', a.id DESC"
        ))?;
        let rows = q.query_map([LOCAL], |r| {
            let manga: Option<i64> = r.get(6)?;
            let title: String = r.get(8)?;
            let reading = if manga.is_some() {
                Reading::default()
            } else {
                let (index, percent, finished): (Option<f64>, f64, bool) = (r.get(11)?, r.get(12)?, r.get(13)?);
                let volume = if finished { index.or_else(|| volume_number(&title)).unwrap_or(0.0) } else { 0.0 };
                Reading { started: finished || percent > 0.0, chapters: 0, volumes: volume as i64 }
            };
            let kind = if manga.is_some() { Kind::Manga } else { Kind::LightNovel };
            let work = Work::new(kind, r.get(2)?, title, r.get(10)?, r.get(9)?);
            Ok(Row {
                item: Item { id: r.get(0)?, work, reading },
                new: r.get(1)?,
                sent: Reading { started: r.get(3)?, chapters: r.get(4)?, volumes: r.get(5)? },
                manga: manga.map(|id| Ok::<_, rusqlite::Error>((id, r.get(7)?))).transpose()?,
            })
        })?;
        let mut read = db.prepare_cached("SELECT name, COALESCE(number, 0) FROM chapter WHERE manga_id = ? AND read")?;
        for row in rows {
            let mut row = row?;
            if skip.contains(&row.item.id) {
                continue;
            }
            if let Some((manga, local)) = row.manga {
                let reading = &mut row.item.reading;
                for chapter in read.query_map([manga], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))? {
                    let (name, number) = chapter?;
                    reading.started = true;
                    // Files on the computer are often whole volumes, which AniList counts apart from chapters.
                    let counted = if local && is_volume(&name) { &mut reading.volumes } else { &mut reading.chapters };
                    *counted = (*counted).max(number.clamp(0.0, 100_000.0) as i64);
                }
            }
            if row.new || row.item.reading.is_past(&row.sent) {
                return Ok(Some(row.item));
            }
        }
        Ok(None)
    }

    /// Records what was sent, unless the reader picked another title in the meantime.
    fn anilist_sent(&self, item: &Item, media: &Media) -> Result<()> {
        let r = &item.reading;
        self.db().execute(
            "UPDATE anilist SET state = 'on', media_id = ?, title = ?, started = ?, chapters = ?, volumes = ? WHERE id = ? AND media_id IS ? AND state <> 'off'",
            params![media.id, media.shown_title(), r.started, r.chapters, r.volumes, item.id, item.work.media_id],
        )?;
        Ok(())
    }

    fn anilist_no_match(&self, item: &Item) -> Result<()> {
        self.db().execute(
            "UPDATE anilist SET state = 'unmatched', media_id = NULL, title = '' WHERE id = ? AND media_id IS ? AND state <> 'off'",
            params![item.id, item.work.media_id],
        )?;
        Ok(())
    }

    /// How many are waiting to be sent, and how many manga and books are being kept out.
    fn anilist_counts(&self) -> Result<(i64, i64, i64)> {
        Ok(self.db().query_row(
            &format!(
                "SELECT COUNT(*) FILTER (WHERE state = 'new' AND (book_id IS NOT NULL OR {MANGA_HERE})),
                        COUNT(*) FILTER (WHERE state = 'off' AND manga_id IS NOT NULL AND {MANGA_HERE}),
                        COUNT(*) FILTER (WHERE state = 'off' AND book_id IS NOT NULL) FROM anilist a"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    /// Only manga: most books are not light novels, so not finding one is nothing to bring up.
    fn anilist_unmatched(&self) -> Result<Vec<Unmatched>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT m.id, m.title, m.cover FROM anilist a JOIN manga m ON m.id = a.manga_id
             WHERE a.state = 'unmatched' AND m.in_library AND NOT m.missing ORDER BY m.title COLLATE NOCASE",
        )?;
        let rows = q.query_map([], |r| Ok(Unmatched { manga_id: r.get(0)?, title: r.get(1)?, cover: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn anilist_row(&self, manga: Option<i64>, book: Option<i64>) -> Result<Option<(String, Option<i64>, String)>> {
        let db = self.db();
        let mut q = db.prepare("SELECT state, media_id, title FROM anilist WHERE manga_id = ? OR book_id = ?")?;
        Ok(q.query_row(params![manga, book], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
    }

    fn anilist_choose(&self, manga: i64, media: i64, title: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO anilist (manga_id, state, media_id, title) VALUES (?1, 'new', ?2, ?3)
             ON CONFLICT (manga_id) DO UPDATE SET state = 'new', media_id = ?2, title = ?3, started = 0, chapters = 0, volumes = 0",
            params![manga, media, title],
        )?;
        Ok(())
    }

    fn anilist_set_sending(&self, manga: i64, on: bool) -> Result<()> {
        self.db().execute("UPDATE anilist SET state = ? WHERE manga_id = ?", params![if on { "new" } else { "off" }, manga])?;
        Ok(())
    }

    fn anilist_add_all(&self) -> Result<()> {
        self.db().execute("UPDATE anilist SET state = 'new' WHERE state = 'off'", [])?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
