//! Shows on the reader's Discord profile what they are reading, if they turned that on.
//!
//! Discord's own program listens on this computer, so nobody has to sign in. It only takes pictures from public addresses,
//! which is why covers come from AniList and not from the library.

use crate::adult::{is_adult_tag, is_adult_title};
use crate::anilist::{AniList, Kind, Public, Work};
use crate::error::{Error, Result};
use crate::library::Library;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

const SETTING: &str = "discord";
const ICON: &str = "https://raw.githubusercontent.com/SoraPlays1/Shoka/main/src-tauri/icons/icon.png";
/// How much text Discord takes in one line.
const LONGEST_LINE: usize = 128;
const LONGEST_FRAME: u32 = 1 << 20;

/// The kinds of messages.
const HELLO: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// "Watching", because Discord has nothing for reading.
const WATCHING: u8 = 3;
/// In the list of friends it then says "Watching" and the title, not "Watching Shoka".
const NAMED_BY_TITLE: u8 = 2;

pub struct Config {
    /// The number Discord gave Shoka.
    pub client_id: String,
    /// The start of the pipe's name. Each Discord that is open adds a digit.
    pub pipe: String,
    /// Time between changes. Discord takes five in 20 seconds.
    pub pause: Duration,
    /// Time before looking for Discord again. AniList gets four times as long.
    pub retry: Duration,
}

impl Config {
    pub fn new(client_id: &str) -> Config {
        Config { client_id: client_id.into(), pipe: r"\\.\pipe\discord-ipc-".into(), pause: Duration::from_secs(5), retry: Duration::from_secs(15) }
    }
}

/// What is open in the reader.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Reading {
    #[serde(default)]
    pub manga: Option<i64>,
    #[serde(default)]
    pub book: Option<i64>,
    #[serde(default)]
    pub comic: Option<i64>,
    /// How far they are, in the reader's language.
    pub line: String,
}

impl Reading {
    fn is_same_work(&self, other: &Reading) -> bool {
        (self.manga, self.book, self.comic) == (other.manga, other.book, other.comic)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Shown {
    reading: Reading,
    /// When they started, in milliseconds. Going on to the next chapter doesn't count as starting.
    since: u64,
}

pub struct Discord {
    lib: Arc<Library>,
    anilist: Arc<AniList>,
    config: Config,
    shown: watch::Sender<Option<Shown>>,
}

impl Discord {
    pub fn new(lib: Arc<Library>, anilist: Arc<AniList>, config: Config) -> Discord {
        Discord { lib, anilist, config, shown: watch::Sender::new(None) }
    }

    /// Call with every change in the reader, and with nothing when it closes.
    pub fn show(&self, reading: Option<Reading>) -> Result<()> {
        let on = !self.config.client_id.is_empty() && self.lib.setting(SETTING)?.as_deref() == Some("yes");
        self.shown.send_if_modified(|shown| {
            let new = reading.filter(|_| on).map(|reading| {
                let same = shown.as_ref().filter(|s| s.reading.is_same_work(&reading));
                Shown { since: same.map_or_else(now, |s| s.since), reading }
            });
            let changed = *shown != new;
            *shown = new;
            changed
        });
        Ok(())
    }

    /// Keeps Discord up to date for as long as the app is open.
    pub async fn run(&self) {
        let mut shown = self.shown.subscribe();
        let mut known = HashMap::new();
        let mut next = Instant::now();
        let mut told = false;
        while shown.wait_for(Option::is_some).await.is_ok() {
            match self.keep_showing(&mut shown, &mut known, &mut next).await {
                Ok(()) => told = false,
                Err(e) => {
                    // Discord not being open is nothing to write down, and nor is the same trouble every few seconds.
                    let closed = matches!(&e, Error::Io(io) if io.kind() == std::io::ErrorKind::NotFound);
                    if !closed && !std::mem::replace(&mut told, true) {
                        tracing::warn!("Discord doesn't show what is being read: {e}");
                    }
                    tokio::time::sleep(self.config.retry).await;
                }
            }
        }
    }

    /// Returns when nothing is being read any more. Discord stops showing it once the connection is gone.
    async fn keep_showing(&self, shown: &mut watch::Receiver<Option<Shown>>, known: &mut HashMap<Work, Public>, next: &mut Instant) -> Result<()> {
        let (mut from, mut to) = tokio::io::split(self.open()?);
        let hello = json!({ "v": 1, "client_id": self.config.client_id }).to_string();
        write_frame(&mut to, HELLO, hello.as_bytes()).await?;
        let ready = tokio::time::timeout(Duration::from_secs(10), read_frame(&mut from)).await;
        answer(ready.map_err(|_| Error::Other("it didn't answer".into()))??)?;

        // Reading a message can't be interrupted halfway, so it happens apart from the rest.
        let (pass_on, mut pings) = mpsc::unbounded_channel();
        let listen = async {
            loop {
                if let Some(ping) = answer(read_frame(&mut from).await?)? {
                    let _ = pass_on.send(ping);
                }
            }
        };
        let tell = async {
            let mut behind = true;
            loop {
                tokio::select! {
                    Some(ping) = pings.recv() => write_frame(&mut to, PONG, &ping).await?,
                    changed = shown.changed() => {
                        if changed.is_err() || shown.borrow().is_none() {
                            return Ok(());
                        }
                        behind = true;
                    }
                    _ = tokio::time::sleep_until(*next), if behind => {
                        let Some(now) = shown.borrow_and_update().clone() else { return Ok(()) };
                        let activity = match self.activity(&now, known).await {
                            Ok(activity) => activity,
                            Err(e) => {
                                // It could be an 18+ title, so it isn't shown until that is known.
                                tracing::warn!("no answer yet about what Discord may show: {e}");
                                *next = Instant::now()
                                    + match e {
                                        Error::AniListBusy(seconds) => Duration::from_secs(seconds),
                                        _ => self.config.retry * 4,
                                    };
                                continue;
                            }
                        };
                        if shown.has_changed().unwrap_or(true) {
                            continue;
                        }
                        let message = json!({ "cmd": "SET_ACTIVITY", "nonce": now.since.to_string(), "args": { "pid": std::process::id(), "activity": activity } });
                        write_frame(&mut to, FRAME, message.to_string().as_bytes()).await?;
                        *next = Instant::now() + self.config.pause;
                        behind = false;
                    }
                }
            }
        };
        tokio::select! {
            end = listen => end,
            end = tell => end,
        }
    }

    #[cfg(windows)]
    fn open(&self) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
        use tokio::net::windows::named_pipe::ClientOptions;
        let mut problem = std::io::Error::from(std::io::ErrorKind::NotFound);
        for n in 0..10 {
            match ClientOptions::new().open(format!("{}{n}", self.config.pipe)) {
                Ok(pipe) => return Ok(pipe),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => problem = e,
            }
        }
        Err(problem.into())
    }
    #[cfg(not(windows))]
    fn open(&self) -> Result<tokio::io::DuplexStream> {
        Err(std::io::Error::from(std::io::ErrorKind::NotFound).into())
    }

    /// What Discord is told, which is nothing for 18+ titles.
    async fn activity(&self, shown: &Shown, known: &mut HashMap<Work, Public>) -> Result<Value> {
        let (work, adult) = self.lib.work(&shown.reading)?;
        if adult {
            return Ok(Value::Null);
        }
        let public = match known.get(&work) {
            Some(public) => public.clone(),
            None => {
                let public = self.anilist.look_up(&work).await?;
                known.insert(work.clone(), public.clone());
                public
            }
        };
        if public.adult {
            return Ok(Value::Null);
        }
        let title = line(&work.title);
        let mut assets = json!({ "large_image": ICON, "large_text": title });
        if let Some(cover) = public.cover.filter(|c| c.starts_with("https://")) {
            assets = json!({ "large_image": cover, "large_text": title, "small_image": ICON, "small_text": "Shoka" });
        }
        let mut activity =
            json!({ "type": WATCHING, "status_display_type": NAMED_BY_TITLE, "details": title, "timestamps": { "start": shown.since }, "assets": assets });
        if !shown.reading.line.trim().is_empty() {
            activity["state"] = line(&shown.reading.line).into();
        }
        Ok(activity)
    }
}

impl Library {
    /// What to look for on AniList, and whether it's already known to be 18+. A comic goes by its series, as a manga does.
    fn work(&self, reading: &Reading) -> Result<(Work, bool)> {
        let db = self.db();
        let mut q = db.prepare_cached(
            "SELECT m.title, m.author, '', a.media_id, m.genres, 0 FROM manga m LEFT JOIN anilist a ON a.manga_id = m.id WHERE m.id = ?1
             UNION ALL
             SELECT b.title, b.author, b.series, a.media_id, '[]', 0 FROM book b LEFT JOIN anilist a ON a.book_id = b.id WHERE b.id = ?2
             UNION ALL
             SELECT CASE WHEN c.series <> '' THEN c.series ELSE c.title END, c.author, '', NULL, '[]', c.adult FROM comic c WHERE c.id = ?3",
        )?;
        let kind = match reading {
            Reading { manga: Some(_), .. } => Kind::Manga,
            Reading { comic: Some(_), .. } => Kind::Comic,
            _ => Kind::LightNovel,
        };
        let row = q.query_row([reading.manga, reading.book, reading.comic], |r| {
            let work = Work::new(kind, r.get(3)?, r.get(0)?, r.get(2)?, r.get(1)?);
            Ok((work, r.get::<_, String>(4)?, r.get::<_, bool>(5)?))
        });
        let (work, genres, adult) = row.map_err(|e| if e == rusqlite::Error::QueryReturnedNoRows { Error::NotFound } else { e.into() })?;
        let genres: Vec<String> = serde_json::from_str(&genres).unwrap_or_default();
        let adult = adult || is_adult_title(&work.title) || genres.iter().any(|g| is_adult_tag(g));
        Ok((work, adult))
    }
}

/// Text as Discord takes it: not too long, counted the way JavaScript does, and at least two characters. The invisible marks that
/// keep Arabic and English apart on Shoka's own pages stay behind.
fn line(text: &str) -> String {
    let text = text.replace(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'], "");
    let text = text.trim();
    let length = |t: &str| t.encode_utf16().count();
    if length(text) < 2 {
        return format!("{text}\u{200b}\u{200b}");
    }
    if length(text) <= LONGEST_LINE {
        return text.into();
    }
    let mut short = String::new();
    for c in text.chars() {
        if length(&short) + c.len_utf16() >= LONGEST_LINE {
            break;
        }
        short.push(c);
    }
    format!("{}…", short.trim_end())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Returns what to send back, if this was a ping.
fn answer((kind, body): (u32, Vec<u8>)) -> Result<Option<Vec<u8>>> {
    let message = || serde_json::from_slice::<Value>(&body).unwrap_or_default();
    match kind {
        PING => return Ok(Some(body)),
        CLOSE => return Err(Error::Other(format!("it hung up: {}", message()["message"]))),
        _ => {
            let message = message();
            if message["evt"] == "ERROR" {
                tracing::warn!("Discord refused a message: {}", message["data"]["message"]);
            }
        }
    }
    Ok(None)
}

/// Each message is its kind and length, four bytes each, and then JSON.
async fn read_frame(from: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Vec<u8>)> {
    let kind = from.read_u32_le().await?;
    let length = from.read_u32_le().await?;
    if length > LONGEST_FRAME {
        return Err(Error::Other("not the expected format".into()));
    }
    let mut body = vec![0; length as usize];
    from.read_exact(&mut body).await?;
    Ok((kind, body))
}

async fn write_frame(to: &mut (impl AsyncWrite + Unpin), kind: u32, body: &[u8]) -> Result<()> {
    // In one piece, because Discord expects a whole message at once.
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(kind.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body);
    to.write_all(&frame).await?;
    Ok(to.flush().await?)
}

#[cfg(all(test, windows))]
mod tests;
