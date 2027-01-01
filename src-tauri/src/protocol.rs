//! Serves covers, pages and the files inside books to the interface at `shoka://`.

use crate::App;
use percent_encoding::percent_decode_str;
use shoka_core::sources::Sources;
use shoka_core::{util, Error, Result};
use tauri::http::{Request, Response};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder, Wry};

struct Reply {
    body: Vec<u8>,
    mime: String,
    cache: &'static str,
}

pub fn handle(ctx: UriSchemeContext<'_, Wry>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().trim_start_matches('/').to_string();
    // A site open in a window of its own has no business with the reader's library.
    if ctx.webview_label() != crate::MAIN_WINDOW {
        return responder.respond(Response::builder().status(403).body(Vec::new()).expect("the response is valid"));
    }
    tauri::async_runtime::spawn(async move {
        let response = match serve(app.state::<App>().inner(), &path).await {
            Ok(reply) => Response::builder()
                .header("Content-Type", reply.mime)
                .header("Cache-Control", reply.cache)
                .header("Access-Control-Allow-Origin", "*")
                .header("X-Content-Type-Options", "nosniff")
                // Nothing served from here may ever run as a page of its own.
                .header("Content-Security-Policy", "sandbox")
                .body(reply.body),
            Err(e) => {
                if !matches!(e, Error::NotFound) {
                    tracing::warn!("could not serve {path}: {e}");
                }
                let status = if matches!(e, Error::NotFound) { 404 } else { 502 };
                Response::builder().status(status).header("Access-Control-Allow-Origin", "*").body(e.code().as_bytes().to_vec())
            }
        };
        responder.respond(response.expect("the headers above are valid"));
    });
}

async fn serve(app: &App, path: &str) -> Result<Reply> {
    let (kind, rest) = path.split_once('/').ok_or(Error::NotFound)?;
    let decode = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
    match kind {
        // Covers get a new name whenever they change, so they can be kept forever.
        "cover" => {
            let name = decode(rest);
            let body = app.lib.cover_bytes(&name)?;
            let mime = util::image_mime(&name).unwrap_or("application/octet-stream").to_string();
            Ok(Reply { body, mime, cache: "public, max-age=31536000, immutable" })
        }
        "page" => {
            let (chapter, index) = rest.split_once('/').ok_or(Error::NotFound)?;
            let (body, mime) = app.online.page(number(chapter)?, number(index)? as usize).await?;
            Ok(Reply { body, mime: mime.to_string(), cache: "no-cache" })
        }
        "comic" => {
            let (id, index) = rest.split_once('/').ok_or(Error::NotFound)?;
            let (id, index, lib) = (number(id)?, number(index)? as usize, app.lib.clone());
            let (body, mime) = tauri::async_runtime::spawn_blocking(move || lib.comic_page(id, index)).await.map_err(|e| Error::Other(e.to_string()))??;
            Ok(Reply { body, mime: mime.to_string(), cache: "no-cache" })
        }
        "book" => {
            let (id, file) = rest.split_once('/').ok_or(Error::NotFound)?;
            let (id, file) = (number(id)?, decode(file));
            let (lib, books) = (app.lib.clone(), app.books.clone());
            let (body, mime) =
                tauri::async_runtime::spawn_blocking(move || books.resource(&lib, id, &file)).await.map_err(|e| Error::Other(e.to_string()))??;
            Ok(Reply { body, mime, cache: "no-cache" })
        }
        "remote" => {
            let body = app.engine.image(&decode(rest)).await?;
            let mime = util::sniff_image(&body).map_or("application/octet-stream", |t| t.1).to_string();
            Ok(Reply { body, mime, cache: "private, max-age=86400" })
        }
        _ => Err(Error::NotFound),
    }
}

fn number(s: &str) -> Result<i64> {
    s.parse().ok().filter(|n| *n >= 0).ok_or(Error::NotFound)
}
