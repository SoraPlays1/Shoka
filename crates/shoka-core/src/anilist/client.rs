//! Talks to AniList's public API.

use crate::error::{Error, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

const MEDIA: &str = "id format isAdult chapters volumes popularity synonyms title { userPreferred romaji english native }
    coverImage { medium large } startDate { year } staff(perPage: 10, sort: RELEVANCE) { edges { role node { name { full native } } } }
    mediaListEntry { status progress progressVolumes }";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Media {
    pub id: i64,
    pub format: Option<String>,
    pub is_adult: Option<bool>,
    pub chapters: Option<i64>,
    pub volumes: Option<i64>,
    pub popularity: Option<i64>,
    pub synonyms: Vec<String>,
    pub title: Titles,
    pub cover_image: Cover,
    pub start_date: Date,
    pub staff: Staff,
    /// The reader's own entry for it, if it is on their list.
    pub media_list_entry: Option<Entry>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Titles {
    /// The one to show, following the language the reader chose on AniList.
    pub user_preferred: Option<String>,
    pub romaji: Option<String>,
    pub english: Option<String>,
    pub native: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Cover {
    pub medium: Option<String>,
    pub large: Option<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Date {
    pub year: Option<i64>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Staff {
    pub edges: Vec<StaffEdge>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StaffEdge {
    pub role: Option<String>,
    pub node: Person,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Person {
    pub name: Name,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Name {
    pub full: Option<String>,
    pub native: Option<String>,
}

impl Media {
    pub fn shown_title(&self) -> String {
        let t = &self.title;
        [&t.user_preferred, &t.english, &t.romaji, &t.native].into_iter().flatten().next().cloned().unwrap_or_default()
    }

    /// The people who made it, without translators and letterers.
    pub fn makers(&self) -> impl Iterator<Item = &Name> {
        let helper = |role: &str| ["translat", "letter", "touch-up", "editor", "design"].iter().any(|w| role.to_lowercase().contains(w));
        self.staff.edges.iter().filter(move |e| !e.role.as_deref().is_some_and(helper)).map(|e| &e.node.name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub status: Option<String>,
    pub progress: Option<i64>,
    pub progress_volumes: Option<i64>,
}

/// What to write to the reader's list. Anything left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub status: Option<&'static str>,
    pub progress: Option<i64>,
    pub volumes: Option<i64>,
    pub private: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Viewer {
    pub id: i64,
    pub name: String,
    pub site_url: Option<String>,
    pub avatar: Avatar,
    pub statistics: Statistics,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Avatar {
    pub large: Option<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Statistics {
    pub manga: MangaStatistics,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MangaStatistics {
    pub count: i64,
    pub chapters_read: i64,
    pub volumes_read: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Manga,
    /// Only ever looked up. Comics aren't put on anyone's list.
    Comic,
    LightNovel,
}

pub struct Client {
    http: reqwest::Client,
    api: String,
    pause: Duration,
    next: Mutex<Option<Instant>>,
}

impl Client {
    pub fn new(api: String, pause: Duration) -> Client {
        let http = reqwest::Client::builder().user_agent("Shoka").timeout(Duration::from_secs(20)).build().unwrap_or_default();
        Client { http, api, pause, next: Mutex::default() }
    }

    /// Waits its turn, so work in the background stays well inside AniList's limit of 30 requests a minute.
    pub async fn turn(&self) {
        let mut next = self.next.lock().await;
        if let Some(at) = *next {
            tokio::time::sleep_until(at).await;
        }
        *next = Some(Instant::now() + self.pause);
    }

    async fn ask<T: DeserializeOwned>(&self, token: &str, query: &str, variables: Value) -> Result<T> {
        let body = json!({ "query": query, "variables": variables });
        let request = self.http.post(&self.api);
        // Looking things up works without an account.
        let request = if token.is_empty() { request } else { request.bearer_auth(token) };
        let answer = request.header("Accept", "application/json").json(&body).send().await?;
        let status = answer.status();
        if status.as_u16() == 429 {
            let wait = answer.headers().get("Retry-After").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(60);
            return Err(Error::AniListBusy(wait));
        }
        let down = |what: String| Error::Network(format!("AniList answered {status}: {what}"));
        let mut body: Value = answer.json().await.map_err(|_| down("not the expected format".into()))?;
        if let Some(problem) = body["errors"].get(0) {
            let message = problem["message"].as_str().unwrap_or_default().to_string();
            let code = problem["status"].as_u64().unwrap_or(status.as_u16().into());
            return Err(match code {
                // A sign-in that has run out is reported as a bad request.
                401 => Error::AniListSignedOut,
                400 if message.eq_ignore_ascii_case("invalid token") => Error::AniListSignedOut,
                404 => Error::NotFound,
                429 => Error::AniListBusy(60),
                403 | 500.. => down(message),
                _ => Error::AniList(message),
            });
        }
        if !status.is_success() {
            return Err(down(String::new()));
        }
        serde_json::from_value(body["data"].take()).map_err(|e| Error::AniList(e.to_string()))
    }

    pub async fn viewer(&self, token: &str) -> Result<Viewer> {
        #[derive(Deserialize)]
        struct Data {
            #[serde(rename = "Viewer")]
            viewer: Viewer,
        }
        let query = "{ Viewer { id name siteUrl avatar { large } statistics { manga { count chaptersRead volumesRead } } } }";
        Ok(self.ask::<Data>(token, query, json!({})).await?.viewer)
    }

    pub async fn search(&self, token: &str, text: &str, kind: Option<Kind>) -> Result<Vec<Media>> {
        #[derive(Deserialize)]
        struct Data {
            #[serde(rename = "Page")]
            page: Page,
        }
        #[derive(Deserialize)]
        struct Page {
            media: Vec<Media>,
        }
        let formats = match kind {
            Some(Kind::Manga | Kind::Comic) => json!(["MANGA", "ONE_SHOT"]),
            Some(Kind::LightNovel) => json!(["NOVEL"]),
            None => json!(["MANGA", "ONE_SHOT", "NOVEL"]),
        };
        let query = format!(
            "query ($text: String, $formats: [MediaFormat]) {{ Page(perPage: 10) {{ media(search: $text, type: MANGA, format_in: $formats) {{ {MEDIA} }} }} }}"
        );
        Ok(self.ask::<Data>(token, &query, json!({ "text": text, "formats": formats })).await?.page.media)
    }

    pub async fn media(&self, token: &str, id: i64) -> Result<Media> {
        #[derive(Deserialize)]
        struct Data {
            #[serde(rename = "Media")]
            media: Media,
        }
        let query = format!("query ($id: Int) {{ Media(id: $id, type: MANGA) {{ {MEDIA} }} }}");
        Ok(self.ask::<Data>(token, &query, json!({ "id": id })).await?.media)
    }

    pub async fn save(&self, token: &str, media: i64, change: &Change) -> Result<()> {
        let mut variables = json!({ "media": media });
        let mut set = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                variables[name] = value;
            }
        };
        set("status", change.status.map(Into::into));
        set("progress", change.progress.map(Into::into));
        set("volumes", change.volumes.map(Into::into));
        set("private", change.private.map(Into::into));
        let query = "mutation ($media: Int, $status: MediaListStatus, $progress: Int, $volumes: Int, $private: Boolean) {
            SaveMediaListEntry(mediaId: $media, status: $status, progress: $progress, progressVolumes: $volumes, private: $private) { id } }";
        self.ask::<Value>(token, query, variables).await?;
        Ok(())
    }

    pub async fn picture(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self.http.get(url).send().await?.error_for_status()?.bytes().await?.to_vec())
    }
}
