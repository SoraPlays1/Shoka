//! The window in which the reader passes the check of a site that has refused the engine. Shoka only shows the site's own page and
//! waits. What is on it is up to the site, so the window gets nothing of Shoka's: no commands, no files, and no trace left behind.

use crate::{App, MAIN_WINDOW};
use shoka_core::site_check::{SiteCookie, CLEARANCE};
use shoka_core::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

pub const WINDOW: &str = "site-check";

/// Cloudflare's check has this on its page.
const IS_CHECK: &str = "typeof window._cf_chl_opt !== 'undefined'";
/// How long a page without a check has to stay before it counts as the site itself.
const LET_IN: Duration = Duration::from_secs(4);

/// Returns whether the reader passed the check. They can also close the window.
pub async fn pass(app: &AppHandle, site: &str, title: &str, browser: &str) -> Result<bool> {
    let checks = app.state::<App>().engine.checks.clone();
    let page = checks.page(site).ok_or(Error::NotFound)?;
    if let Some(open) = app.get_webview_window(WINDOW) {
        // Only one at a time. Whoever opened it is still waiting.
        let _ = open.set_focus();
        return Ok(false);
    }
    let loaded = Arc::new(AtomicBool::new(false));
    let window = open(app, page.clone(), title, loaded.clone()).map_err(|e| Error::Other(e.to_string()))?;
    let result = wait(&window, &page, &loaded, |cookies| checks.passed(browser, cookies)).await;
    let _ = window.destroy();
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        let _ = main.set_focus();
    }
    match result {
        Outcome::Passed => Ok(true),
        Outcome::Closed => Ok(false),
        Outcome::NoCheck => Err(Error::SiteRefuses(site.into())),
    }
}

enum Outcome {
    Passed,
    Closed,
    /// The site lets a browser in without one, so there is nothing to pass on to the engine.
    NoCheck,
}

fn open(app: &AppHandle, page: Url, title: &str, loaded: Arc<AtomicBool>) -> tauri::Result<WebviewWindow> {
    let mut window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::External(page))
        .title(title)
        .inner_size(900.0, 720.0)
        .center()
        .incognito(true)
        .devtools(false)
        .general_autofill_enabled(false)
        .on_navigation(|to| matches!(to.scheme(), "https" | "http" | "about") && !to.host_str().is_some_and(|h| h == "localhost" || h.ends_with(".localhost")))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_page_load(move |_, load| loaded.store(load.event() == PageLoadEvent::Finished, Ordering::SeqCst));
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        window = window.parent(&main)?;
    }
    window.build()
}

async fn wait(window: &WebviewWindow, page: &Url, loaded: &AtomicBool, keep: impl Fn(Vec<SiteCookie>) -> bool) -> Outcome {
    let mut without_check: Option<Instant> = None;
    loop {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if window.app_handle().get_webview_window(WINDOW).is_none() {
            return Outcome::Closed;
        }
        if keep(cookies(window, page).await) {
            return Outcome::Passed;
        }
        if loaded.load(Ordering::SeqCst) && has_check(window).await == Some(false) {
            if without_check.get_or_insert_with(Instant::now).elapsed() > LET_IN {
                return Outcome::NoCheck;
            }
        } else {
            without_check = None;
        }
    }
}

/// Everything the site has given this window, once the pass is among it.
async fn cookies(window: &WebviewWindow, page: &Url) -> Vec<SiteCookie> {
    let (window, page) = (window.clone(), page.clone());
    let site = page.host_str().unwrap_or_default().to_string();
    // This waits for the window's own thread, so it can't happen on one that has other work.
    let found = tauri::async_runtime::spawn_blocking(move || window.cookies_for_url(page)).await;
    let found = found.ok().and_then(|f| f.ok()).unwrap_or_default();
    if !found.iter().any(|c| c.name() == CLEARANCE) {
        return vec![];
    }
    let keep = |c: tauri::webview::Cookie<'static>| SiteCookie {
        name: c.name().into(),
        value: c.value().into(),
        domain: c.domain().unwrap_or(&site).into(),
        path: c.path().unwrap_or("/").into(),
        http_only: c.http_only().unwrap_or(false),
        secure: c.secure().unwrap_or(false),
    };
    found.into_iter().map(keep).collect()
}

/// `None` while the page doesn't answer.
async fn has_check(window: &WebviewWindow) -> Option<bool> {
    let (send, answer) = oneshot::channel();
    let send = std::sync::Mutex::new(Some(send));
    window
        .eval_with_callback(IS_CHECK, move |answer| {
            if let Some(send) = send.lock().ok().and_then(|mut s| s.take()) {
                let _ = send.send(answer);
            }
        })
        .ok()?;
    let answer = tokio::time::timeout(Duration::from_secs(2), answer).await.ok()?.ok()?;
    match answer.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
