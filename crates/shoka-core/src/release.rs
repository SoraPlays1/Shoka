//! Finds a newer Shoka and fetches its installer. Shoka looks by itself, but only downloads and installs when the reader says so.

use crate::download::download;
use crate::error::{Error, Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// Where releases are published.
#[derive(Debug, Clone)]
pub struct Home {
    /// `owner/name` on GitHub.
    pub repo: String,
    pub api: String,
    pub site: String,
}

impl Home {
    pub fn github(repo: &str) -> Home {
        Home { repo: repo.into(), api: "https://api.github.com".into(), site: "https://github.com".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewRelease {
    pub version: String,
    /// The release's web page.
    pub url: String,
    /// Whether Shoka can fetch it by itself. If not, the reader has to get it from the web page.
    pub installable: bool,
}

pub struct Releases {
    /// Without it there is nowhere to look, so nothing is checked.
    home: Option<Home>,
    current: Version,
    dir: PathBuf,
    web: reqwest::Client,
    found: Mutex<Option<Installer>>,
    ready: Mutex<Option<PathBuf>>,
    downloading: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone)]
struct Installer {
    version: Version,
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

impl Releases {
    /// `dir` is a folder of Shoka's own, emptied here because an installer that has done its work is of no more use.
    pub fn new(home: Option<Home>, current: Version, dir: PathBuf) -> Releases {
        let _ = std::fs::remove_dir_all(&dir);
        let web = reqwest::Client::builder().user_agent("Shoka").connect_timeout(Duration::from_secs(20)).build().unwrap_or_default();
        Releases { home, current, dir, web, found: Mutex::default(), ready: Mutex::default(), downloading: Default::default() }
    }

    pub async fn newer(&self) -> Result<Option<NewRelease>> {
        let Some(home) = &self.home else { return Ok(None) };
        let address = format!("{}/repos/{}/releases/latest", home.api, home.repo);
        let latest: Latest = self.web.get(address).timeout(Duration::from_secs(15)).send().await?.error_for_status()?.json().await?;
        let Ok(version) = Version::parse(latest.tag_name.trim_start_matches('v')) else { return Ok(None) };
        if version <= self.current || !latest.html_url.starts_with(&format!("{}/", home.site)) {
            return Ok(None);
        }
        let installer = installer(home, &version, latest.assets);
        let release = NewRelease { version: version.to_string(), url: latest.html_url, installable: installer.is_some() };
        *self.found.lock().unwrap() = installer;
        Ok(Some(release))
    }

    /// Downloads what [`Releases::newer`] found. `progress` receives bytes done and bytes in total.
    pub async fn download(&self, progress: impl Fn(u64, u64)) -> Result<()> {
        let _one_at_a_time = self.downloading.lock().await;
        let installer = self.found.lock().unwrap().clone().ok_or(Error::NotFound)?;
        if self.ready.lock().unwrap().as_ref().is_some_and(|p| p.is_file()) {
            return Ok(());
        }
        tokio::fs::create_dir_all(&self.dir).await?;
        let file = self.dir.join(format!("Shoka-{}-setup.exe", installer.version));
        if let Err(e) = download(&self.web, &installer.url, &installer.sha256, &file, |n| progress(n, installer.size)).await {
            let _ = tokio::fs::remove_file(&file).await;
            return Err(e);
        }
        *self.ready.lock().unwrap() = Some(file);
        Ok(())
    }

    /// Opens the downloaded installer, which replaces this Shoka and starts the new one. Shoka has to close right after.
    pub fn install(&self) -> Result<()> {
        let file = self.ready.lock().unwrap().clone().ok_or(Error::NotFound)?;
        // Show only a progress bar, open Shoka afterwards, and leave shortcuts the way the reader has them.
        std::process::Command::new(file).args(["/P", "/R", "/UPDATE"]).current_dir(&self.dir).spawn()?;
        Ok(())
    }
}

/// The installer for this computer, if the release has one that can be checked after downloading.
fn installer(home: &Home, version: &Version, assets: Vec<Asset>) -> Option<Installer> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return None;
    }
    let from = format!("{}/{}/releases/download/", home.site, home.repo);
    let asset = assets.into_iter().find(|a| a.name.ends_with("_x64-setup.exe") && a.browser_download_url.starts_with(&from))?;
    let sha256 = asset.digest?.strip_prefix("sha256:")?.to_lowercase();
    (sha256.len() == 64).then_some(Installer { version: version.clone(), url: asset.browser_download_url, sha256, size: asset.size })
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// "installer" as a file, and its SHA-256.
    const FILE: &[u8] = b"installer";
    const SHA256: &str = "9c0d294c05fc1d88d698034609bb81c0c69196327594e4c69d2915c80fd9850c";

    /// A stand-in for GitHub that has one release.
    async fn stand_in(release: impl Fn(&str) -> Value) -> Home {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let release = release(&address).to_string().into_bytes();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = vec![0; 4096];
                let n = socket.read(&mut request).await.unwrap_or(0);
                let body = if request[..n].starts_with(b"GET /repos/me/shoka/releases/latest ") { &release } else { FILE };
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = socket.write_all(&[head.as_bytes(), body].concat()).await;
            }
        });
        Home { repo: "me/shoka".into(), api: address.clone(), site: address }
    }

    fn release(site: &str, tag: &str, digest: Value) -> Value {
        json!({ "tag_name": tag, "html_url": format!("{site}/me/shoka/releases/tag/{tag}"), "assets": [
            { "name": "notes.txt", "size": 1, "browser_download_url": format!("{site}/me/shoka/releases/download/{tag}/notes.txt"), "digest": null },
            { "name": "Shoka_x64-setup.exe", "size": FILE.len(), "browser_download_url": format!("{site}/me/shoka/releases/download/{tag}/Shoka_x64-setup.exe"), "digest": digest },
        ] })
    }

    fn releases(home: Home, dir: &tempfile::TempDir) -> Releases {
        Releases::new(Some(home), Version::new(0, 3, 0), dir.path().join("update"))
    }

    #[tokio::test]
    async fn a_newer_release_is_downloaded_and_checked() {
        let home = stand_in(|site| release(site, "v0.10.0", json!(format!("sha256:{SHA256}")))).await;
        let dir = tempfile::tempdir().unwrap();
        let releases = releases(home, &dir);
        assert!(matches!(releases.install(), Err(Error::NotFound)), "nothing to install yet");
        let found = releases.newer().await.unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.installable), ("0.10.0", true));

        let last = Mutex::new((0, 0));
        releases.download(|done, total| *last.lock().unwrap() = (done, total)).await.unwrap();
        assert_eq!(*last.lock().unwrap(), (FILE.len() as u64, FILE.len() as u64));
        assert_eq!(std::fs::read(dir.path().join("update/Shoka-0.10.0-setup.exe")).unwrap(), FILE);
    }

    #[tokio::test]
    async fn a_file_that_is_not_the_published_one_is_thrown_away() {
        let home = stand_in(|site| release(site, "v0.4.0", json!(format!("sha256:{}", "0".repeat(64))))).await;
        let dir = tempfile::tempdir().unwrap();
        let releases = releases(home, &dir);
        releases.newer().await.unwrap().unwrap();
        assert!(matches!(releases.download(|_, _| {}).await, Err(Error::Checksum)));
        assert!(matches!(releases.install(), Err(Error::NotFound)));
        assert_eq!(std::fs::read_dir(dir.path().join("update")).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_same_or_an_older_release_is_not_offered() {
        for tag in ["v0.3.0", "v0.2.9", "nightly"] {
            let home = stand_in(|site| release(site, tag, Value::Null)).await;
            assert_eq!(releases(home, &tempfile::tempdir().unwrap()).newer().await.unwrap(), None, "{tag}");
        }
    }

    #[tokio::test]
    async fn an_installer_that_cannot_be_trusted_is_left_to_the_web_page() {
        let dir = tempfile::tempdir().unwrap();
        let unchecked = stand_in(|site| release(site, "v0.4.0", Value::Null)).await;
        assert!(!releases(unchecked, &dir).newer().await.unwrap().unwrap().installable);
        let elsewhere = stand_in(|site| {
            let mut r = release(site, "v0.4.0", json!(format!("sha256:{SHA256}")));
            r["assets"][1]["browser_download_url"] = json!("https://example.com/Shoka_x64-setup.exe");
            r
        });
        let releases = releases(elsewhere.await, &dir);
        assert!(!releases.newer().await.unwrap().unwrap().installable);
        assert!(matches!(releases.download(|_, _| {}).await, Err(Error::NotFound)));
    }

    /// Asks the real GitHub, and only downloads: cargo test -p shoka-core -- --ignored real_release
    #[tokio::test]
    #[ignore]
    async fn the_real_release_can_be_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let releases = Releases::new(Some(Home::github("SoraPlays1/Shoka")), Version::new(0, 0, 1), dir.path().join("update"));
        assert!(releases.newer().await.unwrap().unwrap().installable);
        releases.download(|_, _| {}).await.unwrap();
    }
}
