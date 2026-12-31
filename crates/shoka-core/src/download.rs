//! Downloads a file and makes sure it is the one that was meant.

use crate::error::{Error, Result};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// `progress` receives the bytes done so far. The file is only safe to use if this returns `Ok`.
pub async fn download(web: &reqwest::Client, url: &str, sha256: &str, to: &Path, progress: impl Fn(u64)) -> Result<()> {
    let response = web.get(url).send().await?.error_for_status()?;
    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(to).await?;
    let mut hasher = Sha256::new();
    let (mut done, mut told) = (0u64, Instant::now());
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), stream.next()).await.map_err(|_| Error::Network("the download stalled".into()))? {
        let chunk = chunk?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        if told.elapsed() > Duration::from_millis(150) {
            progress(done);
            told = Instant::now();
        }
    }
    file.sync_all().await?;
    progress(done);
    let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hash == sha256 {
        Ok(())
    } else {
        Err(Error::Checksum)
    }
}
