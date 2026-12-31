//! Tells the reader when there is a newer Shoka. It never downloads or installs anything by itself.

use serde::{Deserialize, Serialize};
use shoka_core::Result;
use std::time::Duration;

/// `owner/name` on GitHub, set when building a release. Without it there is nowhere to look, so nothing is checked.
const REPO: Option<&str> = option_env!("SHOKA_RELEASE_REPO");

#[derive(Serialize)]
pub struct NewRelease {
    pub version: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    html_url: String,
}

pub async fn newer_than(current: &semver::Version) -> Result<Option<NewRelease>> {
    let Some(repo) = REPO.filter(|r| !r.is_empty()) else { return Ok(None) };
    let http = reqwest::Client::builder().user_agent("Shoka").timeout(Duration::from_secs(15)).build()?;
    let latest: Latest = http.get(format!("https://api.github.com/repos/{repo}/releases/latest")).send().await?.error_for_status()?.json().await?;
    let version = semver::Version::parse(latest.tag_name.trim_start_matches('v')).ok();
    let is_newer = version.as_ref().is_some_and(|v| v > current) && latest.html_url.starts_with("https://github.com/");
    Ok(version.filter(|_| is_newer).map(|v| NewRelease { version: v.to_string(), url: latest.html_url }))
}
