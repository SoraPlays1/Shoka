//! Downloads, runs and talks to the engine: Suwayomi-Server on a private copy of Java (see ADRs 0001 and 0004).

mod filters;

use self::filters::Filters;
use crate::adult::{is_adult_site, is_adult_tag, is_adult_title};
use crate::download::download;
use crate::error::{Error, Result};
use crate::manga::{ChapterDetails, MangaDetails};
use crate::site_check::{self, Desk, SiteChecks};
use crate::sources::{BrowseItem, BrowseKind, BrowsePage, FetchedManga, Genres, MangaRef, Rating, Source, Sources};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::Child;
use tokio::sync::Mutex;

struct Package {
    url: &'static str,
    sha256: &'static str,
    size: u64,
}

/// Change these together, and only after testing the new pair.
const ENGINE_VERSION: &str = "v2.4.2373+jre21.0.13.1";
const ENGINE: Package = Package {
    url: "https://github.com/Suwayomi/Suwayomi-Server/releases/download/v2.4.2373/Suwayomi-Server-v2.4.2373.jar",
    sha256: "dd05d523cc785b7acf90c9feac0bc84c53d5fb3af5ab2a33653646e2076e5217",
    size: 182_957_524,
};
#[cfg(all(windows, target_arch = "x86_64"))]
const JAVA: Option<Package> = Some(Package {
    url: "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_x64_windows_hotspot_21.0.13.1_2.zip",
    sha256: "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
    size: 49_108_427,
});
#[cfg(not(all(windows, target_arch = "x86_64")))]
const JAVA: Option<Package> = None;

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub installed: bool,
    pub running: bool,
    pub download_bytes: u64,
    pub supported: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub version: String,
    pub icon: String,
    pub installed: bool,
    pub has_update: bool,
    pub rating: Rating,
    /// See [`Source::all_adult`].
    pub all_adult: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    pub url: String,
    pub name: String,
}

pub struct Engine {
    dir: PathBuf,
    shoka: PathBuf,
    web: reqwest::Client,
    running: Mutex<Option<Running>>,
    installing: Mutex<()>,
    pub checks: Arc<SiteChecks>,
}

struct Running {
    child: Child,
    client: Client,
    _desk: Desk,
    #[cfg(windows)]
    _job: Option<win32job::Job>,
}

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    password: String,
}

impl Engine {
    /// `shoka` is this program, or another that calls [`crate::java::run_if_asked`].
    pub fn new(dir: PathBuf, shoka: PathBuf) -> Engine {
        let web = reqwest::Client::builder().user_agent("Shoka").connect_timeout(Duration::from_secs(20)).build().unwrap_or_default();
        Engine { dir, shoka, web, running: Mutex::new(None), installing: Mutex::new(()), checks: Arc::default() }
    }

    pub fn is_installed(&self) -> bool {
        std::fs::read_to_string(self.dir.join("version")).is_ok_and(|v| v.trim() == ENGINE_VERSION)
    }

    pub async fn status(&self) -> EngineStatus {
        let running = match self.running.try_lock() {
            Ok(mut r) => r.as_mut().is_some_and(|r| matches!(r.child.try_wait(), Ok(None))),
            Err(_) => true,
        };
        EngineStatus { installed: self.is_installed(), running, download_bytes: ENGINE.size + JAVA.as_ref().map_or(0, |j| j.size), supported: JAVA.is_some() }
    }

    /// Downloads the engine and its Java. `progress` receives bytes done and bytes in total.
    pub async fn install(&self, progress: impl Fn(u64, u64) + Send + Sync) -> Result<()> {
        let _one_at_a_time = self.installing.lock().await;
        if self.is_installed() {
            return Ok(());
        }
        let java = JAVA.as_ref().ok_or_else(|| Error::Other("sources are only available on Windows for now".into()))?;
        self.stop().await;
        let _ = tokio::fs::remove_file(self.dir.join("version")).await;
        let temp = self.dir.join("download");
        let _ = tokio::fs::remove_dir_all(&temp).await;
        tokio::fs::create_dir_all(&temp).await?;

        let total = java.size + ENGINE.size;
        let zip = temp.join("java.zip");
        download(&self.web, java.url, java.sha256, &zip, |n| progress(n, total)).await?;
        let jar = temp.join("engine.jar");
        download(&self.web, ENGINE.url, ENGINE.sha256, &jar, |n| progress(java.size + n, total)).await?;

        let unpacked = temp.join("java");
        let into = unpacked.clone();
        tokio::task::spawn_blocking(move || unpack_java(&zip, &into)).await.map_err(|e| Error::Other(e.to_string()))??;
        let _ = tokio::fs::remove_dir_all(self.dir.join("java")).await;
        rename_with_retries(&unpacked, &self.dir.join("java")).await?;
        rename_with_retries(&jar, &self.dir.join("engine.jar")).await?;
        let _ = tokio::fs::remove_dir_all(&temp).await;
        tokio::fs::write(self.dir.join("version"), ENGINE_VERSION).await?;
        Ok(())
    }

    /// Starts the engine if it isn't running, and returns a way to talk to it.
    async fn client(&self) -> Result<Client> {
        let mut slot = self.running.lock().await;
        if let Some(r) = slot.as_mut() {
            if matches!(r.child.try_wait(), Ok(None)) {
                return Ok(r.client.clone());
            }
            tracing::warn!("the engine stopped by itself, starting it again");
            *slot = None;
        }
        if !self.is_installed() {
            return Err(Error::EngineMissing);
        }
        let running = self.start().await?;
        let client = running.client.clone();
        *slot = Some(running);
        Ok(client)
    }

    async fn start(&self) -> Result<Running> {
        let data = self.dir.join("data");
        std::fs::create_dir_all(&data)?;
        // The engine names covers by its own numbers. In the shared temp folder, every engine on this computer would mix them up.
        let temp = self.dir.join("temp");
        let _ = tokio::fs::remove_dir_all(&temp).await;
        std::fs::create_dir_all(&temp)?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let password = secret()?;
        let desk = Desk::open(self.checks.clone(), &secret()?).await?;
        let log = std::fs::File::create(self.dir.join("engine.log"))?;

        let mut command = crate::java::command(&self.dir.join("java"), &self.shoka);
        command.args(["-Xmx768m", "-Djava.awt.headless=true"]).env("TMP", &temp).env("TEMP", &temp);
        for (key, value) in [
            ("rootDir", data.to_string_lossy().as_ref()),
            // Without these the whole network could use the engine.
            ("ip", "127.0.0.1"),
            ("port", &port.to_string()),
            ("authMode", "basic_auth"),
            ("authUsername", "shoka"),
            ("authPassword", &password),
            // Shoka does these itself.
            ("webUIEnabled", "false"),
            ("initialOpenInBrowserEnabled", "false"),
            ("systemTrayEnabled", "false"),
            ("globalUpdateInterval", "0"),
            ("backupInterval", "0"),
            // Would download a whole browser, which only a few extensions need.
            ("kcefEnabled", "false"),
            // Sites that want to check for a person first. See site_check.rs.
            ("flareSolverrEnabled", "true"),
            ("flareSolverrUrl", &desk.address),
            ("flareSolverrTimeout", "30"),
            ("flareSolverrAsResponseFallback", "false"),
        ] {
            command.arg(format!("-Dsuwayomi.tachidesk.config.server.{key}={value}"));
        }
        command.arg("-jar").arg(self.dir.join("engine.jar"));
        command.current_dir(&data).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log).kill_on_drop(true);
        // A Java setting meant for other programs must not change how the engine runs.
        for var in ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS", "CLASSPATH"] {
            command.env_remove(var);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

        let mut child = command.spawn().map_err(|e| Error::EngineStart(e.to_string()))?;
        #[cfg(windows)]
        let job = tie_to_this_process(&child);

        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(120)).build()?;
        let client = Client { http, base: format!("http://127.0.0.1:{port}"), password };
        let started = Instant::now();
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(Error::EngineStart(format!("it closed with {status}")));
            }
            if client.query("{ aboutServer { version } }", json!({})).await.is_ok() {
                tracing::info!("the engine started in {:.1}s", started.elapsed().as_secs_f32());
                break;
            }
            if started.elapsed() > Duration::from_secs(90) {
                let _ = child.kill().await;
                return Err(Error::EngineStart("it took too long".into()));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(Running {
            child,
            client,
            _desk: desk,
            #[cfg(windows)]
            _job: job,
        })
    }

    pub async fn stop(&self) {
        if let Some(mut r) = self.running.lock().await.take() {
            let _ = r.child.kill().await;
        }
    }

    pub async fn repos(&self) -> Result<Vec<Repo>> {
        let data = self.client().await?.query("{ extensionStores { nodes { indexUrl name } } }", json!({})).await?;
        Ok(list(&data["extensionStores"]["nodes"]).map(|r| Repo { url: text(&r["indexUrl"]), name: text(&r["name"]) }).collect())
    }

    pub async fn add_repo(&self, address: &str) -> Result<()> {
        let url = match repo_address(address).ok_or_else(|| Error::Source("that is not a web address".into()))? {
            RepoAddress::Index(url) => url,
            RepoAddress::Page(page) => match self.repo_link_on(&page).await? {
                Some(url) => url,
                None => format!("{}/index.min.json", page.as_str().trim_end_matches('/')),
            },
        };
        let query = "mutation ($url: String!) { addExtensionStore(input: { indexUrl: $url }) { extensionStore { indexUrl } } }";
        self.client().await?.query(query, json!({ "url": url })).await?;
        Ok(())
    }

    /// Repos often have a web page with a button that adds them to Mihon. Returns the address behind that button.
    async fn repo_link_on(&self, page: &reqwest::Url) -> Result<Option<String>> {
        let response = self.web.get(page.clone()).timeout(Duration::from_secs(20)).send().await?;
        if !response.status().is_success() {
            return Ok(None);
        }
        let mut html = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            html.extend_from_slice(&chunk?);
            if html.len() > 4_000_000 {
                break;
            }
        }
        Ok(find_repo_link(&String::from_utf8_lossy(&html)))
    }

    /// Extensions already installed from the repo stay installed.
    pub async fn remove_repo(&self, url: &str) -> Result<()> {
        let query = "mutation ($url: String!) { removeExtensionStore(input: { indexUrl: $url }) { clientMutationId } }";
        self.client().await?.query(query, json!({ "url": url })).await?;
        Ok(())
    }

    pub async fn extensions(&self) -> Result<Vec<Extension>> {
        let query = "mutation { fetchExtensions(input: {}) { extensions { pkgName name lang versionName iconUrl isInstalled hasUpdate contentWarning } } }";
        let data = self.client().await?.query(query, json!({})).await?;
        let mut out: Vec<Extension> = list(&data["fetchExtensions"]["extensions"])
            .map(|e| Extension {
                id: text(&e["pkgName"]),
                name: text(&e["name"]),
                lang: text(&e["lang"]),
                version: text(&e["versionName"]),
                icon: text(&e["iconUrl"]),
                installed: e["isInstalled"] == true,
                has_update: e["hasUpdate"] == true,
                rating: rating(e),
                all_adult: rating(e) == Rating::Adult || is_adult_site(&text(&e["name"])),
            })
            .collect();
        out.sort_by_key(|e| (!e.has_update, !e.installed, e.name.to_lowercase()));
        Ok(out)
    }

    /// `action` is `install`, `update` or `uninstall`.
    pub async fn change_extensions(&self, ids: &[String], action: &str) -> Result<()> {
        if !matches!(action, "install" | "update" | "uninstall") {
            return Err(Error::Other("unknown action".into()));
        }
        let query = "mutation ($ids: [String!]!, $patch: UpdateExtensionPatchInput!) { updateExtensions(input: { ids: $ids, patch: $patch }) { extensions { pkgName } } }";
        self.client().await?.query(query, json!({ "ids": ids, "patch": { action: true } })).await?;
        Ok(())
    }

    async fn filters(&self, client: &Client, source: &str) -> Result<Filters> {
        Ok(Filters::read(&client.query(filters::QUERY, json!({ "id": source })).await?["source"]["filters"]))
    }

    /// The engine's own number for a manga, which changes if the engine is reinstalled.
    async fn manga_id(&self, client: &Client, manga: &MangaRef) -> Result<i64> {
        let query = "query ($source: LongString!, $url: String!) { mangas(condition: { sourceId: $source, url: $url }) { nodes { id } } }";
        let data = client.query(query, json!({ "source": manga.source_id, "url": manga.key })).await?;
        if let Some(id) = data["mangas"]["nodes"][0]["id"].as_i64() {
            return Ok(id);
        }
        // The engine only learns about manga by browsing, so look for it the way a reader would.
        let query = "mutation ($source: LongString!, $title: String!) { fetchSourceManga(input: { source: $source, type: SEARCH, query: $title, page: 1 }) { mangas { id url } } }";
        let data = client.query(query, json!({ "source": manga.source_id, "title": manga.title })).await?;
        let id = list(&data["fetchSourceManga"]["mangas"]).find(|m| m["url"] == manga.key.as_str()).and_then(|m| m["id"].as_i64());
        id.ok_or(Error::NotFound)
    }
}

#[async_trait]
impl Sources for Engine {
    async fn list(&self) -> Result<Vec<Source>> {
        let query = "{ sources { nodes { id displayName lang contentWarning supportsLatest iconUrl homeUrl } } }";
        let data = self.client().await?.query(query, json!({})).await?;
        let mut out: Vec<Source> = list(&data["sources"]["nodes"])
            // Shoka reads local manga itself.
            .filter(|s| s["id"] != "0")
            .map(|s| Source {
                id: text(&s["id"]),
                name: text(&s["displayName"]),
                lang: text(&s["lang"]),
                rating: rating(s),
                all_adult: rating(s) == Rating::Adult || is_adult_site(&text(&s["displayName"])) || is_adult_site(&host(&s["homeUrl"])),
                has_latest: s["supportsLatest"] == true,
                icon: text(&s["iconUrl"]),
            })
            .collect();
        out.sort_by_key(|s| s.name.to_lowercase());
        Ok(out)
    }

    async fn genres(&self, source: &str) -> Result<Genres> {
        Ok(self.filters(&self.client().await?, source).await?.genres())
    }

    async fn browse(&self, source: &str, kind: BrowseKind, search: &str, genre: Option<&str>, page: u32, clean: bool) -> Result<BrowsePage> {
        let client = self.client().await?;
        let query = "mutation ($input: FetchSourceMangaInput!) { fetchSourceManga(input: $input) { hasNextPage mangas { url title thumbnailUrl genre } } }";
        let mut filters = Filters::default();
        if genre.is_some() {
            filters = self.filters(&client, source).await?;
            if filters.genres().groups.is_empty() {
                // Some only find out what genres their site has while fetching something from it.
                client.query(query, json!({ "input": { "source": source, "type": "POPULAR", "page": 1 } })).await?;
                filters = self.filters(&client, source).await?;
            }
        } else if clean {
            // Without an answer, each title is looked at instead.
            filters = self.filters(&client, source).await.unwrap_or_default();
        }
        let ask = filters.ask(kind, search, genre, clean)?;
        let clean = ask.as_ref().is_some_and(|a| a.clean);
        let input = match (ask, kind) {
            (Some(ask), _) => json!({ "source": source, "type": "SEARCH", "query": ask.search, "page": page, "filters": ask.changes }),
            (None, BrowseKind::Popular) => json!({ "source": source, "type": "POPULAR", "page": page }),
            (None, BrowseKind::Latest) => json!({ "source": source, "type": "LATEST", "page": page }),
            (None, BrowseKind::Search) => json!({ "source": source, "type": "SEARCH", "query": search, "page": page }),
        };
        let data = client.query(query, json!({ "input": input })).await?;
        let result = &data["fetchSourceManga"];
        Ok(BrowsePage {
            items: list(&result["mangas"])
                .map(|m| BrowseItem {
                    key: text(&m["url"]),
                    title: text(&m["title"]),
                    thumbnail: m["thumbnailUrl"].as_str().map(str::to_string),
                    adult: is_adult_title(&text(&m["title"])) || list(&m["genre"]).any(|g| is_adult_tag(&text(g))),
                })
                .collect(),
            has_next: result["hasNextPage"] == true,
            clean,
        })
    }

    async fn tags(&self, manga: &MangaRef) -> Result<Vec<String>> {
        let client = self.client().await?;
        let id = self.manga_id(&client, manga).await?;
        let data = client.query("mutation ($id: Int!) { fetchManga(input: { id: $id }) { manga { genre } } }", json!({ "id": id })).await?;
        Ok(list(&data["fetchManga"]["manga"]["genre"]).map(text).filter(|g| !g.is_empty()).collect())
    }

    async fn fetch(&self, manga: &MangaRef) -> Result<FetchedManga> {
        let client = self.client().await?;
        let id = self.manga_id(&client, manga).await?;
        let query = "mutation ($id: Int!, $chapters: Boolean!) { fetchMangaAndChapters(input: { id: $id, fetchManga: true, fetchChapters: $chapters }) {
            manga { title author artist description status genre thumbnailUrl }
            chapters { url name chapterNumber scanlator uploadDate sourceOrder } } }";
        let data = match client.query(query, json!({ "id": id, "chapters": true })).await {
            // To the engine this is a failure, and then it doesn't tell the rest either.
            Err(Error::Source(e)) if e == "No chapters found" => client.query(query, json!({ "id": id, "chapters": false })).await?,
            answer => answer?,
        };
        let m = &data["fetchMangaAndChapters"]["manga"];
        let mut chapters: Vec<&Value> = list(&data["fetchMangaAndChapters"]["chapters"]).collect();
        chapters.sort_by_key(|c| c["sourceOrder"].as_i64());
        let author = text(&m["author"]);
        Ok(FetchedManga {
            details: MangaDetails {
                title: text(&m["title"]),
                author: if author.is_empty() { text(&m["artist"]) } else { author },
                description: text(&m["description"]),
                status: text(&m["status"]).to_lowercase(),
                genres: list(&m["genre"]).map(text).filter(|g| !g.is_empty()).collect(),
            },
            chapters: chapters
                .into_iter()
                .map(|c| ChapterDetails {
                    key: text(&c["url"]),
                    name: text(&c["name"]),
                    number: c["chapterNumber"].as_f64().filter(|n| *n >= 0.0),
                    scanlator: text(&c["scanlator"]),
                    uploaded_at: c["uploadDate"].as_str().and_then(|d| d.parse::<i64>().ok()).filter(|d| *d > 0).map(|ms| ms / 1000),
                })
                .collect(),
            thumbnail: m["thumbnailUrl"].as_str().map(str::to_string),
        })
    }

    async fn pages(&self, manga: &MangaRef, chapter_key: &str) -> Result<Vec<String>> {
        let client = self.client().await?;
        let manga_id = self.manga_id(&client, manga).await?;
        let find = "query ($manga: Int!, $url: String!) { chapters(condition: { mangaId: $manga, url: $url }) { nodes { id } } }";
        let vars = json!({ "manga": manga_id, "url": chapter_key });
        let mut found = client.query(find, vars.clone()).await?["chapters"]["nodes"][0]["id"].as_i64();
        if found.is_none() {
            let refresh = "mutation ($id: Int!) { fetchMangaAndChapters(input: { id: $id, fetchManga: false, fetchChapters: true }) { chapters { id } } }";
            client.query(refresh, json!({ "id": manga_id })).await?;
            found = client.query(find, vars).await?["chapters"]["nodes"][0]["id"].as_i64();
        }
        let query = "mutation ($id: Int!) { fetchChapterPages(input: { chapterId: $id }) { pages } }";
        let data = client.query(query, json!({ "id": found.ok_or(Error::NotFound)? })).await?;
        Ok(list(&data["fetchChapterPages"]["pages"]).map(text).collect())
    }

    async fn image(&self, reference: &str) -> Result<Vec<u8>> {
        // References come back from the interface, so never let one point anywhere but the engine's images.
        if !reference.starts_with("/api/v1/") || reference.contains("..") {
            return Err(Error::NotFound);
        }
        let client = self.client().await?;
        let request = client.http.get(format!("{}{reference}", client.base)).basic_auth("shoka", Some(&client.password));
        let response = request.send().await?;
        if !response.status().is_success() {
            return Err(Error::Source(format!("the image could not be loaded ({})", response.status())));
        }
        Ok(response.bytes().await?.to_vec())
    }
}

impl Client {
    async fn query(&self, query: &str, variables: Value) -> Result<Value> {
        let request = self.http.post(format!("{}/api/graphql", self.base)).basic_auth("shoka", Some(&self.password));
        let mut body: Value = request.json(&json!({ "query": query, "variables": variables })).send().await?.error_for_status()?.json().await?;
        if let Some(message) = body["errors"][0]["message"].as_str() {
            if let Some(e) = site_check::error_in(message) {
                tracing::info!("{e}");
                return Err(e);
            }
            tracing::warn!("engine error: {message}");
            return Err(Error::Source(readable(message)));
        }
        Ok(body["data"].take())
    }
}

/// The engine reports whole stack traces. Keep the part a person can use.
fn readable(message: &str) -> String {
    let line = message.lines().next().unwrap_or("").trim();
    let line = line.strip_prefix("Exception while fetching data").and_then(|l| l.split_once(" : ")).map_or(line, |(_, rest)| rest);
    line.chars().take(200).collect()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().map(Vec::as_slice).unwrap_or_default().iter()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_string()
}

fn host(address: &Value) -> String {
    reqwest::Url::parse(&text(address)).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

fn secret() -> Result<String> {
    let mut secret = [0u8; 24];
    getrandom::fill(&mut secret).map_err(|e| Error::Other(e.to_string()))?;
    Ok(secret.iter().map(|b| format!("{b:02x}")).collect())
}

fn rating(value: &Value) -> Rating {
    match value["contentWarning"].as_str() {
        Some("NSFW") => Rating::Adult,
        Some("MIXED") => Rating::Mixed,
        _ => Rating::Everyone,
    }
}

enum RepoAddress {
    Index(String),
    /// A folder or a web page, which has to be looked at first.
    Page(reqwest::Url),
}

/// Accepts what people paste: the index file, the folder it is in, the repo's web page, or its "add to Mihon" link.
fn repo_address(address: &str) -> Option<RepoAddress> {
    let address = address.trim();
    if let Some(url) = find_repo_link(address) {
        return Some(RepoAddress::Index(url));
    }
    let mut url = web_url(address)?;
    let last = url.path().rsplit('/').next().unwrap_or("");
    if last.ends_with(".json") || last.ends_with(".pb") || last.ends_with(".gz") {
        return Some(RepoAddress::Index(address.to_string()));
    }
    url.set_fragment(None);
    Some(RepoAddress::Page(url))
}

fn web_url(address: &str) -> Option<reqwest::Url> {
    reqwest::Url::parse(address).ok().filter(|u| matches!(u.scheme(), "https" | "http") && u.has_host())
}

/// Finds the first link like `mihon://extension-store?url=…`, or the older `tachiyomi://add-repo?url=…`, and returns the address inside it.
fn find_repo_link(text: &str) -> Option<String> {
    ["://extension-store?", "://add-repo?"].iter().find_map(|kind| {
        text.match_indices(kind).find_map(|(at, _)| {
            let scheme = text[..at].rfind(|c: char| !c.is_ascii_alphabetic()).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
            let end = text[at..].find(|c: char| c.is_whitespace() || "\"'<>".contains(c)).map_or(text.len(), |i| at + i);
            let link = reqwest::Url::parse(&text[scheme..end].replace("&amp;", "&")).ok()?;
            let inside = link.query_pairs().find(|(name, _)| name == "url")?.1;
            web_url(&inside).map(|_| inside.into_owned())
        })
    })
}

/// Unpacks Java without the version-named folder everything inside the archive sits in.
fn unpack_java(zip: &Path, into: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(name) = entry.enclosed_name() else { return Err(Error::BadArchive("it has an unsafe path".into())) };
        let inner: PathBuf = name.components().skip(1).collect();
        if inner.as_os_str().is_empty() {
            continue;
        }
        let target = into.join(inner);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            std::fs::create_dir_all(target.parent().unwrap_or(into))?;
            std::io::copy(&mut entry, &mut std::fs::File::create(&target)?)?;
        }
    }
    Ok(())
}

/// Antivirus scanners briefly hold on to files that have just been written, which makes Windows refuse to move them.
async fn rename_with_retries(from: &Path, to: &Path) -> Result<()> {
    for attempt in 0.. {
        match tokio::fs::rename(from, to).await {
            Ok(()) => break,
            Err(e) if attempt >= 20 => return Err(e.into()),
            Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
        }
    }
    Ok(())
}

/// Makes Windows close the engine if Shoka crashes or is ended from Task Manager.
#[cfg(windows)]
fn tie_to_this_process(child: &Child) -> Option<win32job::Job> {
    let mut limits = win32job::ExtendedLimitInfo::new();
    limits.limit_kill_on_job_close();
    let job = win32job::Job::create_with_limit_info(&limits).ok()?;
    job.assign_process(child.raw_handle()? as isize).ok()?;
    Some(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_repo_addresses_people_paste() {
        let index = |address: &str| match repo_address(address) {
            Some(RepoAddress::Index(url)) => url,
            _ => panic!("{address} was not taken as an index"),
        };
        assert_eq!(index(" https://example.org/repo/index.min.json "), "https://example.org/repo/index.min.json");
        assert_eq!(index("https://example.org/index.pb"), "https://example.org/index.pb");
        assert_eq!(index("mihon://extension-store?url=https%3A%2F%2Fexample.org%2Findex.pb"), "https://example.org/index.pb");
        assert!(matches!(repo_address("https://example.org/repo/#list"), Some(RepoAddress::Page(u)) if u.as_str() == "https://example.org/repo/"));
        for bad in ["file:///C:/x.json", "hello", "", "mihon://extension-store?url=file%3A%2F%2F%2FC%3A%2Fx.json"] {
            assert!(repo_address(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn finds_the_repo_behind_a_web_page() {
        let link = |html: &str| find_repo_link(html);
        let found = Some("https://example.org/r/index.pb".to_string());
        assert_eq!(link(r#"<p>é</p><a class="b" href="mihon://extension-store?url=https%3A%2F%2Fexample.org%2Fr%2Findex.pb">Add</a>"#), found);
        assert_eq!(link(r#"<a href='tachiyomi://add-repo?name=x&amp;url=https://example.org/r/index.pb'>Add</a>"#), found);
        assert_eq!(link(r#"<a href="mihon://extension-store?url=javascript%3Aalert(1)">Add</a>"#), None);
        assert_eq!(link("<a href=\"https://example.org/index.pb\">just a link</a>"), None);
    }

    #[test]
    fn general_sites_are_not_rated_adult() {
        assert_eq!(rating(&json!({ "contentWarning": "MIXED" })), Rating::Mixed);
        assert_eq!(rating(&json!({ "contentWarning": "NSFW" })), Rating::Adult);
        assert_eq!(rating(&json!({ "contentWarning": "SAFE" })), Rating::Everyone);
    }

    #[test]
    fn shortens_engine_errors() {
        let long = "Exception while fetching data (/addExtensionStore) : HTTP error 404\r\n\r\neu.kanade.HttpException: HTTP error 404\r\n\tat x";
        assert_eq!(readable(long), "HTTP error 404");
        assert_eq!(readable("Plain"), "Plain");
    }

    #[tokio::test]
    async fn needs_downloading_first_and_guards_image_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(dir.path().into(), "shoka.exe".into());
        assert!(matches!(engine.list().await, Err(Error::EngineMissing)));
        assert!(matches!(engine.image("http://example.org/a.png").await, Err(Error::NotFound)));
        assert!(matches!(engine.image("/api/v1/../graphql").await, Err(Error::NotFound)));
    }

    /// Refuses everyone until somebody comes with the pass and the browser it was given to.
    async fn guarded_site(site: tokio::net::TcpListener) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let mut stream = site.accept().await.unwrap().0;
            let mut head = vec![0; 16 * 1024];
            let n = stream.read(&mut head).await.unwrap();
            let head = String::from_utf8_lossy(&head[..n]).into_owned();
            let welcome = head.contains("cf_clearance=good") && head.contains("User-Agent: The reader's browser");
            let answer = if welcome { "200 OK\r\nContent-Length: 2\r\n\r\n{}" } else { "403 Forbidden\r\nServer: cloudflare\r\nContent-Length: 0\r\n\r\n" };
            stream.write_all(format!("HTTP/1.1 {}", answer.replacen("\r\n", "\r\nConnection: close\r\n", 1)).as_bytes()).await.unwrap();
            let _ = stream.shutdown().await;
            if welcome {
                return;
            }
        }
    }

    /// Runs the real engine. Point SHOKA_ENGINE_DIR at an installed copy, and SHOKA_EXE at a built Shoka if
    /// that copy is in a folder with letters other than a to z. Then: cargo test -p shoka-core -- --ignored
    #[tokio::test]
    #[ignore]
    async fn real_engine_browses_and_reads() {
        let dir = PathBuf::from(std::env::var("SHOKA_ENGINE_DIR").expect("SHOKA_ENGINE_DIR is not set"));
        let chapter = dir.join("data/local/Test Manga/Chapter 1");
        std::fs::create_dir_all(&chapter).unwrap();
        std::fs::write(chapter.join("1.png"), crate::samples::page_png(1, [90, 90, 90])).unwrap();
        std::fs::write(chapter.join("2.png"), crate::samples::page_png(2, [90, 90, 90])).unwrap();

        let engine = Engine::new(dir, std::env::var_os("SHOKA_EXE").unwrap_or_default().into());
        let page = engine.browse("0", BrowseKind::Popular, "", None, 1, false).await.unwrap();
        let item = page.items.iter().find(|i| i.title == "Test Manga").unwrap();
        let manga = MangaRef { source_id: "0".into(), key: item.key.clone(), title: item.title.clone() };
        let fetched = engine.fetch(&manga).await.unwrap();
        assert_eq!(fetched.chapters[0].name, "Chapter 1");
        let pages = engine.pages(&manga, &fetched.chapters[0].key).await.unwrap();
        assert_eq!(engine.image(&pages[1]).await.unwrap(), crate::samples::page_png(2, [90, 90, 90]));
        assert!(engine.dir.join("temp/Tachidesk").exists(), "the engine must not share its covers with others");
        assert!(engine.extensions().await.unwrap().is_empty());
        // Shoka looks at a page itself, while the engine fetches an index.
        assert_eq!(engine.add_repo("http://127.0.0.1:9/none").await.unwrap_err().code(), "network");
        assert_eq!(engine.add_repo("http://127.0.0.1:9/index.json").await.unwrap_err().code(), "source");
        assert_eq!(engine.tags(&manga).await.unwrap(), Vec::<String>::new());
        assert!(engine.genres("0").await.unwrap().groups.is_empty());
        assert_eq!(engine.browse("0", BrowseKind::Popular, "", Some("Action"), 1, false).await.unwrap_err().code(), "no_genre");

        // A site that wants its check first, the way Cloudflare does it.
        let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://127.0.0.1:{}/index.json", site.local_addr().unwrap().port());
        let guard = tokio::spawn(guarded_site(site));
        assert!(matches!(engine.add_repo(&address).await, Err(Error::SiteCheck(site)) if site == "127.0.0.1"));
        assert_eq!(engine.checks.page("127.0.0.1").unwrap().as_str(), address);
        let cookie = |value: &str| site_check::SiteCookie {
            name: site_check::CLEARANCE.into(),
            value: value.into(),
            domain: "127.0.0.1".into(),
            path: "/".into(),
            http_only: true,
            secure: false,
        };
        assert!(engine.checks.passed("The reader's browser", vec![cookie("good")]));
        // It gets in, and only then finds out that this is no repo.
        let error = engine.add_repo(&address).await.unwrap_err();
        assert!(matches!(&error, Error::Source(e) if !e.contains("403")), "{error}");
        assert!(guard.is_finished(), "the site has seen the pass");

        assert!(engine.status().await.running);
        engine.stop().await;
        assert!(!engine.status().await.running);
    }
}
