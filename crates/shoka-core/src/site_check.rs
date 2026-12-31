//! Some sites sit behind Cloudflare, which now and then wants to see that a person is there. Shoka doesn't get around that: the reader
//! passes the check on the site's own page, in a window of Shoka's, and what the site hands out afterwards is passed on to the engine.
//!
//! The engine asks for it over HTTP, the way it would ask a program called FlareSolverr. Only the engine knows the address.

use crate::error::{Error, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

/// What Cloudflare gives a browser once its check is passed.
pub const CLEARANCE: &str = "cf_clearance";
/// These end up in the engine's error message, which is the only way to hear which site it was.
const WANTS_CHECK: &str = "shoka-site-check:";
const REFUSES: &str = "shoka-site-refuses:";
/// Requests that were on their way before the engine had the pass still ask for it.
const SETTLING: Duration = Duration::from_secs(10);
/// A pass that stops working this soon never worked. After that, it has simply run out.
const NEVER_WORKED: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub http_only: bool,
    pub secure: bool,
}

/// The browser that passed the check, and what it got for it. The site accepts one only together with the other.
#[derive(Debug, Clone)]
struct Pass {
    user_agent: String,
    cookies: Vec<SiteCookie>,
    given: Option<Instant>,
}

#[derive(Default)]
pub struct SiteChecks(Mutex<State>);

#[derive(Default)]
struct State {
    /// By the domain the site gave it out for.
    passes: HashMap<String, Pass>,
    /// The page each site refused, which is where its check is.
    pages: HashMap<String, String>,
}

impl SiteChecks {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The page with the check of a site the engine has been refused by.
    pub fn page(&self, site: &str) -> Option<reqwest::Url> {
        reqwest::Url::parse(self.state().pages.get(site)?).ok()
    }

    /// Keeps what a site gave the reader's browser. Returns whether there was a pass in it.
    pub fn passed(&self, user_agent: &str, cookies: Vec<SiteCookie>) -> bool {
        let Some(domain) = cookies.iter().find(|c| c.name == CLEARANCE && !c.value.is_empty()).map(|c| bare(&c.domain)) else { return false };
        self.state().passes.insert(domain, Pass { user_agent: user_agent.into(), cookies, given: None });
        true
    }

    /// What the engine is told about a page it was refused.
    fn answer(&self, page: &str, method: &str, now: Instant) -> Option<Value> {
        let url = reqwest::Url::parse(page).ok().filter(|u| matches!(u.scheme(), "https" | "http"))?;
        let site = url.host_str()?.to_lowercase();
        let mut state = self.state();
        let mut word = WANTS_CHECK;
        let domain = state.passes.keys().find(|d| site == **d || site.strip_suffix(d.as_str()).is_some_and(|rest| rest.ends_with('.'))).cloned();
        if let Some(pass) = domain.as_ref().and_then(|d| state.passes.get_mut(d)) {
            let age = now.duration_since(*pass.given.get_or_insert(now));
            if age < SETTLING {
                return Some(json!({
                    "status": "ok", "message": "Challenge solved!", "version": "Shoka", "startTimestamp": 0, "endTimestamp": 0,
                    "solution": { "url": page, "status": 200, "userAgent": pass.user_agent, "cookies": pass.cookies },
                }));
            }
            if age < NEVER_WORKED {
                word = REFUSES;
            }
        }
        if let Some(domain) = domain {
            state.passes.remove(&domain);
        }
        // Only a page that was asked for the way a browser does can be opened in one.
        let page = if method == "request.get" { url.to_string() } else { url.origin().ascii_serialization() };
        state.pages.insert(site.clone(), page);
        // The engine can't read this as a time, and says so with the text in it. It would shorten a long answer.
        Some(json!({ "startTimestamp": format!("{word}{site}") }))
    }
}

fn bare(domain: &str) -> String {
    domain.trim_start_matches('.').to_lowercase()
}

/// Finds out whether an error of the engine is really a site wanting its check.
pub fn error_in(message: &str) -> Option<Error> {
    let site = |word: &str| {
        let rest = &message[message.find(word)? + word.len()..];
        let site: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
        Some(site).filter(|s| !s.is_empty())
    };
    site(WANTS_CHECK).map(Error::SiteCheck).or_else(|| site(REFUSES).map(Error::SiteRefuses))
}

/// Where the engine asks. Stops when dropped.
pub struct Desk {
    pub address: String,
    task: JoinHandle<()>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Desk {
    /// `secret` keeps other programs, and websites open in a browser, from asking.
    pub async fn open(checks: Arc<SiteChecks>, secret: &str) -> Result<Desk> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = format!("http://{}/{secret}", listener.local_addr()?);
        let expected = format!("POST /{secret}/v1 ");
        let task = tokio::spawn(async move {
            let mut visits = JoinSet::new();
            loop {
                while visits.try_join_next().is_some() {}
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let (checks, expected) = (checks.clone(), expected.clone());
                        visits.spawn(async move {
                            let _ = tokio::time::timeout(Duration::from_secs(10), serve(stream, &checks, &expected)).await;
                        });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
                }
            }
        });
        Ok(Desk { address, task })
    }
}

async fn serve(mut stream: TcpStream, checks: &SiteChecks, expected: &str) -> std::io::Result<()> {
    let mut data = Vec::new();
    let (head, body_at) = loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&data[..end]).into_owned(), end + 4);
        }
        if data.len() > 32 * 1024 || stream.read_buf(&mut data).await? == 0 {
            return Ok(());
        }
    };
    let length =
        head.lines().filter_map(|l| l.split_once(':')).find(|(n, _)| n.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok());
    let mut answer = None;
    if let Some(length) = length.filter(|l: &usize| *l <= 1024 * 1024 && head.starts_with(expected)) {
        while data.len() < body_at + length {
            if stream.read_buf(&mut data).await? == 0 {
                return Ok(());
            }
        }
        let asked: Value = serde_json::from_slice(&data[body_at..body_at + length]).unwrap_or_default();
        answer = checks.answer(asked["url"].as_str().unwrap_or_default(), asked["cmd"].as_str().unwrap_or_default(), Instant::now());
    }
    let (status, body) = answer.map_or(("404 Not Found", String::new()), |a| ("200 OK", a.to_string()));
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, domain: &str) -> SiteCookie {
        SiteCookie { name: name.into(), value: "v".into(), domain: domain.into(), path: "/".into(), http_only: true, secure: true }
    }
    fn told(checks: &SiteChecks, page: &str, now: Instant) -> std::result::Result<String, &'static str> {
        let answer = checks.answer(page, "request.get", now).unwrap();
        match error_in(&format!("Unexpected JSON token: {}", answer["startTimestamp"])) {
            None => Ok(answer["solution"]["userAgent"].as_str().unwrap().into()),
            Some(e) => Err(e.code()),
        }
    }

    #[test]
    fn a_pass_goes_to_its_own_site_only() {
        let (checks, now) = (SiteChecks::default(), Instant::now());
        assert_eq!(told(&checks, "https://manga.example/list?page=1", now), Err("site_check"));
        assert_eq!(checks.page("manga.example").unwrap().as_str(), "https://manga.example/list?page=1");
        assert!(checks.page("other.example").is_none());

        assert!(!checks.passed("Browser", vec![cookie("session", "manga.example")]), "that is no pass");
        assert!(checks.passed("Browser", vec![cookie("session", "manga.example"), cookie(CLEARANCE, ".manga.example")]));
        assert_eq!(told(&checks, "https://manga.example/list", now), Ok("Browser".into()));
        assert_eq!(told(&checks, "https://img.manga.example/1.jpg", now), Ok("Browser".into()));
        for other in ["https://example/", "https://notmanga.example/", "https://manga.example.evil.test/"] {
            assert_eq!(told(&checks, other, now), Err("site_check"), "{other}");
        }
    }

    #[test]
    fn notices_when_a_pass_never_worked_or_ran_out() {
        let (checks, now) = (SiteChecks::default(), Instant::now());
        let pass = || assert!(checks.passed("Browser", vec![cookie(CLEARANCE, "manga.example")]));
        let page = "https://manga.example/";
        let later = |seconds| now + Duration::from_secs(seconds);
        pass();
        assert!(told(&checks, page, now).is_ok());
        assert!(told(&checks, page, later(9)).is_ok(), "others were already on their way");
        assert_eq!(told(&checks, page, later(60)), Err("site_refuses"));
        assert_eq!(told(&checks, page, later(61)), Err("site_check"), "the reader can try once more");
        pass();
        assert!(told(&checks, page, later(100)).is_ok());
        assert_eq!(told(&checks, page, later(100 + 1800)), Err("site_check"));
    }

    #[test]
    fn opens_the_site_itself_when_the_page_was_not_asked_for_like_one() {
        let checks = SiteChecks::default();
        checks.answer("https://manga.example/api/search", "request.post", Instant::now()).unwrap();
        assert_eq!(checks.page("manga.example").unwrap().as_str(), "https://manga.example/");
        assert!(checks.answer("file:///C:/x", "request.get", Instant::now()).is_none());
        assert!(checks.answer("", "", Instant::now()).is_none());
        let long = checks.answer(&format!("https://{}.example/", "a".repeat(63)), "request.get", Instant::now()).unwrap();
        assert!(long.to_string().len() < 200);
    }

    #[tokio::test]
    async fn only_answers_who_knows_the_address() {
        let desk = Desk::open(Arc::default(), "s3cret").await.unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let ask = |address: String| http.post(address).json(&json!({ "cmd": "request.get", "url": "https://manga.example/" })).send();
        let answer: Value = ask(format!("{}/v1", desk.address)).await.unwrap().json().await.unwrap();
        assert_eq!(answer["startTimestamp"], "shoka-site-check:manga.example");
        assert_eq!(ask(format!("{}/v1", desk.address.replace("s3cret", "guess"))).await.unwrap().status(), 404);
        assert_eq!(http.get(format!("{}/v1", desk.address)).send().await.unwrap().status(), 404);
    }
}
