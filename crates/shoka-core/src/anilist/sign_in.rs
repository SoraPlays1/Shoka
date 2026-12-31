//! Receives the reader's sign-in from their own browser. Shoka never sees their AniList password.
//!
//! AniList sends the browser to an address on this computer once the reader has agreed. The sign-in is in the part of that
//! address browsers keep to themselves, so a small page has to read it and hand it over.

use crate::error::{Error, Result};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

/// The text of that page, in the reader's language.
#[derive(Debug, Clone, Deserialize)]
pub struct Page {
    pub lang: String,
    pub rtl: bool,
    pub done: String,
    pub failed: String,
}

pub struct SignIn {
    listener: TcpListener,
    address: String,
}

impl SignIn {
    /// The port is fixed because AniList only sends people to an address registered beforehand.
    pub async fn listen(port: u16) -> Result<SignIn> {
        let address = format!("127.0.0.1:{port}");
        let mut attempt = 0;
        let listener = loop {
            match TcpListener::bind(&address).await {
                Ok(listener) => break listener,
                // An attempt that was just cancelled may still be letting go of it.
                Err(_) if attempt < 10 => attempt += 1,
                Err(e) => return Err(Error::AniListPort(e.to_string())),
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        Ok(SignIn { listener, address })
    }

    /// Waits for the browser to come back. `None` means the reader said no.
    pub async fn token(self, page: Page) -> Result<Option<String>> {
        let context = Arc::new((self.address, render(&page)));
        let (send, mut receive) = mpsc::channel(1);
        // Browsers open spare connections and leave them silent, so each gets a task of its own.
        let mut visits = JoinSet::new();
        loop {
            tokio::select! {
                visitor = self.listener.accept() => {
                    let (context, send) = (context.clone(), send.clone());
                    let stream = visitor?.0;
                    visits.spawn(async move {
                        if let Ok(Ok(Some(token))) = tokio::time::timeout(Duration::from_secs(10), answer(stream, &context.0, &context.1)).await {
                            let _ = send.send(token).await;
                        }
                    });
                }
                Some(token) = receive.recv() => return Ok(Some(token).filter(|t| !t.is_empty())),
            }
        }
    }
}

/// Answers one request. Returns the sign-in if that is what it brought, or an empty one if the reader refused.
async fn answer(mut stream: TcpStream, address: &str, page: &str) -> std::io::Result<Option<String>> {
    let mut data = Vec::new();
    let (head, body_at) = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&data[..end]).into_owned(), end + 4);
        }
        if data.len() > 32 * 1024 || stream.read_buf(&mut data).await? == 0 {
            return Ok(None);
        }
    };
    let header = |name: &str| head.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim());
    let request = head.lines().next().unwrap_or_default();
    // Only this page may hand over a sign-in, not some other website that happens to be open.
    let ours = header("Host") == Some(address);
    let from_page = header("Origin").and_then(|o| o.strip_prefix("http://")) == Some(address);

    if request.starts_with("GET / ") && ours {
        reply(&mut stream, "200 OK", page).await?;
    } else if request.starts_with("POST /token ") && ours && from_page {
        let length = header("Content-Length").and_then(|l| l.parse().ok()).unwrap_or(0).min(8 * 1024);
        while data.len() < body_at + length {
            if stream.read_buf(&mut data).await? == 0 {
                return Ok(None);
            }
        }
        let token = String::from_utf8_lossy(&data[body_at..body_at + length]).into_owned();
        if token.chars().all(|c| c.is_ascii_alphanumeric() || "._-~+/=".contains(c)) {
            reply(&mut stream, "200 OK", "").await?;
            return Ok(Some(token));
        }
        reply(&mut stream, "400 Bad Request", "").await?;
    } else {
        reply(&mut stream, "404 Not Found", "").await?;
    }
    Ok(None)
}

async fn reply(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
         connect-src 'self'; frame-ancestors 'none'; base-uri 'none'\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

fn render(page: &Page) -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    PAGE.replace("{lang}", &safe(&page.lang))
        .replace("{dir}", if page.rtl { "rtl" } else { "ltr" })
        .replace("{done}", &safe(&page.done))
        .replace("{failed}", &safe(&page.failed))
}

const PAGE: &str = r#"<!doctype html>
<html lang="{lang}" dir="{dir}">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>Shoka</title>
<style>
  :root { color-scheme: light dark; --bg: #f4f6f5; --ink: #17211f; }
  @media (prefers-color-scheme: dark) { :root { --bg: #121918; --ink: #e8eeeb; } }
  body { display: grid; place-content: center; min-height: 100vh; margin: 0; padding: 24px; box-sizing: border-box; background: var(--bg); color: var(--ink); font: 18px/1.5 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; text-align: center; }
  p { max-width: 32em; margin: 0; }
</style>
<p id="done" hidden>{done}</p>
<p id="failed" hidden>{failed}</p>
<script>
  const token = new URLSearchParams(location.hash.slice(1)).get("access_token") ?? "";
  history.replaceState(null, "", "/");
  const show = (id) => (document.getElementById(id).hidden = false);
  fetch("/token", { method: "POST", body: token }).then((r) => show(r.ok && token ? "done" : "failed"), () => show("failed"));
</script>
"#;
