//! What the interface can ask for. Each command is a thin wrapper: the work happens in `shoka-core`.

use crate::App;
use serde::Serialize;
use shoka_core::anilist::{Candidate, Listing, SignInPage, Status};
use shoka_core::books::{Bookmark, OpenBook};
use shoka_core::comics::OpenComic;
use shoka_core::discord::Reading;
use shoka_core::engine::{EngineStatus, Extension, Repo};
use shoka_core::files::{FileEdit, FileKind, ImportReport, LibraryFile};
use shoka_core::library::{Group, GroupKind, HistoryEntry};
use shoka_core::manga::{Chapter, Download, Manga, Update};
use shoka_core::online::{BrowseResult, Verdict};
use shoka_core::release::NewRelease;
use shoka_core::sources::{BrowseKind, Genres, Source, Sources};
use shoka_core::{Error, Library, Result};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, Wry};
use tauri_plugin_opener::OpenerExt;

type S<'a> = State<'a, App>;

/// Settings the interface may write directly. The rest have commands of their own because changing them does work.
const PLAIN_SETTINGS: &[&str] =
    &["theme", "language", "show_adult", "hide_adult", "last_place", "last_browse", "book_view", "manga_view", "library_view", "auto_scroll", "discord"];

/// Runs slow file work away from the threads that keep the app responsive.
async fn file_work<T: Send + 'static>(app: &App, f: impl FnOnce(Arc<Library>) -> Result<T> + Send + 'static) -> Result<T> {
    let lib = app.lib.clone();
    tauri::async_runtime::spawn_blocking(move || f(lib)).await.map_err(|e| Error::Other(e.to_string()))?
}

fn kind(name: &str) -> Result<GroupKind> {
    match name {
        "shelf" => Ok(GroupKind::Shelf),
        "comic_shelf" => Ok(GroupKind::ComicShelf),
        "category" => Ok(GroupKind::Category),
        _ => Err(Error::NotFound),
    }
}

#[tauri::command]
async fn settings(app: S<'_>) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for key in PLAIN_SETTINGS.iter().chain(&["last_check"]) {
        if let Some(value) = app.lib.setting(key)? {
            out.insert(key.to_string(), value);
        }
    }
    out.insert("files_dir".into(), app.lib.files_dir()?.to_string_lossy().into_owned());
    if let Some(dir) = app.lib.local_manga_dir()? {
        out.insert("local_manga_dir".into(), dir.to_string_lossy().into_owned());
    }
    out.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    Ok(out)
}

#[tauri::command]
async fn set_setting(app: S<'_>, key: String, value: Option<String>) -> Result<()> {
    if !PLAIN_SETTINGS.contains(&key.as_str()) {
        return Err(Error::NotFound);
    }
    app.lib.set_setting(&key, value.as_deref())
}

/// Moves books, comics and downloads into a "Shoka Library" folder inside the chosen one. Returns where they are now.
#[tauri::command]
async fn move_files_dir(app: S<'_>, parent: PathBuf) -> Result<String> {
    app.books.close();
    let to = if parent.file_name().is_some_and(|n| n == "Shoka Library") { parent } else { parent.join("Shoka Library") };
    let shown = to.to_string_lossy().into_owned();
    file_work(&app, move |lib| lib.move_files_dir(&to)).await?;
    Ok(shown)
}

#[tauri::command]
async fn set_local_manga_dir(app: S<'_>, dir: Option<PathBuf>) -> Result<usize> {
    app.lib.set_setting("local_manga_dir", dir.map(|d| d.to_string_lossy().into_owned()).as_deref())?;
    scan_local_manga(app).await
}

#[tauri::command]
async fn scan_local_manga(app: S<'_>) -> Result<usize> {
    let found = file_work(&app, |lib| lib.scan_local_manga()).await;
    app.anilist.wake();
    found
}

#[tauri::command]
async fn restore_hidden_local_manga(app: S<'_>) -> Result<usize> {
    let restored = app.lib.restore_hidden_local_manga();
    app.anilist.wake();
    restored
}

#[tauri::command]
async fn open_folder(app: S<'_>, handle: AppHandle, which: String) -> Result<()> {
    let dir = match which.as_str() {
        "files" => app.lib.files_dir()?,
        "logs" => app.data_dir.join("logs"),
        _ => return Err(Error::NotFound),
    };
    std::fs::create_dir_all(&dir)?;
    handle.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| Error::Other(e.to_string()))
}

#[tauri::command]
async fn groups(app: S<'_>, of: String) -> Result<Vec<Group>> {
    app.lib.groups(kind(&of)?)
}
#[tauri::command]
async fn create_group(app: S<'_>, of: String, name: String) -> Result<i64> {
    app.lib.create_group(kind(&of)?, &name)
}
#[tauri::command]
async fn rename_group(app: S<'_>, of: String, id: i64, name: String) -> Result<()> {
    app.lib.rename_group(kind(&of)?, id, &name)
}
#[tauri::command]
async fn delete_group(app: S<'_>, of: String, id: i64) -> Result<()> {
    app.lib.delete_group(kind(&of)?, id)
}
#[tauri::command]
async fn set_groups(app: S<'_>, of: String, item: i64, groups: Vec<i64>) -> Result<()> {
    app.lib.set_groups(kind(&of)?, item, &groups)
}

#[tauri::command]
async fn history(app: S<'_>) -> Result<Vec<HistoryEntry>> {
    app.lib.history()
}
#[tauri::command]
async fn delete_history(app: S<'_>, id: Option<i64>) -> Result<()> {
    app.lib.delete_history(id)
}

#[tauri::command]
async fn files(app: S<'_>, of: FileKind) -> Result<Vec<LibraryFile>> {
    app.lib.files(of)
}
/// How many bytes adding these would copy.
#[tauri::command]
async fn files_size(app: S<'_>, of: FileKind, paths: Vec<PathBuf>) -> Result<u64> {
    file_work(&app, move |lib| Ok(lib.files_size(of, &paths))).await
}
#[tauri::command]
async fn add_files(app: S<'_>, handle: AppHandle, of: FileKind, paths: Vec<PathBuf>) -> Result<ImportReport> {
    let progress = move |done, total| drop(handle.emit("adding", [done, total]));
    let report = file_work(&app, move |lib| Ok(lib.add_files(of, &paths, progress))).await;
    app.anilist.wake();
    report
}
#[tauri::command]
async fn edit_file(app: S<'_>, of: FileKind, id: i64, edit: FileEdit) -> Result<()> {
    app.lib.edit_file(of, id, &edit)?;
    app.anilist.wake();
    Ok(())
}
#[tauri::command]
async fn set_file_cover(app: S<'_>, of: FileKind, id: i64, image: Option<PathBuf>) -> Result<()> {
    file_work(&app, move |lib| lib.set_file_cover(of, id, image.as_deref())).await
}
#[tauri::command]
async fn remove_file(app: S<'_>, of: FileKind, id: i64) -> Result<()> {
    app.books.close();
    file_work(&app, move |lib| lib.remove_file(of, id)).await
}

#[tauri::command]
async fn open_comic(app: S<'_>, id: i64) -> Result<OpenComic> {
    file_work(&app, move |lib| lib.open_comic(id)).await
}
#[tauri::command]
async fn save_comic_progress(app: S<'_>, id: i64, page: i64, page_count: i64) -> Result<()> {
    app.lib.save_comic_progress(id, page, page_count)
}
#[tauri::command]
async fn set_comic_mode(app: S<'_>, id: i64, mode: Option<String>) -> Result<()> {
    app.lib.set_comic_mode(id, mode.as_deref())
}

#[tauri::command]
async fn open_book(app: S<'_>, id: i64) -> Result<OpenBook> {
    let books = app.books.clone();
    file_work(&app, move |lib| books.open(&lib, id)).await
}
#[tauri::command]
async fn close_book(app: S<'_>) -> Result<()> {
    app.books.close();
    app.anilist.wake();
    Ok(())
}
#[tauri::command]
async fn save_book_progress(app: S<'_>, id: i64, spine: i64, place: i64, percent: f64, finished: bool) -> Result<()> {
    app.lib.save_book_progress(id, spine, place, percent, finished)?;
    if finished {
        app.anilist.wake();
    }
    Ok(())
}
#[tauri::command]
async fn add_bookmark(app: S<'_>, book: i64, spine: i64, place: i64, percent: f64, excerpt: String) -> Result<Vec<Bookmark>> {
    app.lib.add_bookmark(book, spine, place, percent, &excerpt)?;
    app.lib.bookmarks(book)
}
#[tauri::command]
async fn delete_bookmark(app: S<'_>, book: i64, id: i64) -> Result<Vec<Bookmark>> {
    app.lib.delete_bookmark(id)?;
    app.lib.bookmarks(book)
}

#[derive(Serialize)]
struct MangaPage {
    manga: Manga,
    chapters: Vec<Chapter>,
}

#[tauri::command]
async fn manga_list(app: S<'_>) -> Result<Vec<Manga>> {
    app.lib.manga_list()
}
#[tauri::command]
async fn manga(app: S<'_>, id: i64) -> Result<MangaPage> {
    Ok(MangaPage { manga: app.lib.manga(id)?, chapters: app.lib.chapters(id)? })
}
#[tauri::command]
async fn refresh_manga(app: S<'_>, id: i64) -> Result<usize> {
    app.online.refresh(id).await
}
#[tauri::command]
async fn set_in_library(app: S<'_>, id: i64, in_library: bool, delete_downloads: bool) -> Result<()> {
    file_work(&app, move |lib| lib.set_in_library(id, in_library, delete_downloads)).await?;
    app.anilist.wake();
    Ok(())
}
#[tauri::command]
async fn set_reading_mode(app: S<'_>, id: i64, mode: Option<String>) -> Result<()> {
    app.lib.set_reading_mode(id, mode.as_deref())
}
#[tauri::command]
async fn page_count(app: S<'_>, chapter: i64) -> Result<usize> {
    app.online.page_count(chapter).await
}
#[tauri::command]
async fn save_chapter_progress(app: S<'_>, id: i64, page: i64, page_count: i64) -> Result<()> {
    app.lib.save_chapter_progress(id, page, page_count)?;
    // AniList counts whole chapters, so the pages in between are no news.
    if page + 1 >= page_count {
        app.anilist.wake();
    }
    Ok(())
}
#[tauri::command]
async fn mark_read(app: S<'_>, chapters: Vec<i64>, read: bool) -> Result<()> {
    app.lib.mark_read(&chapters, read)?;
    app.anilist.wake();
    Ok(())
}

#[tauri::command]
async fn updates(app: S<'_>) -> Result<Vec<Update>> {
    app.lib.updates()
}
/// Starts a check in the background and reports through events. With `if_due`, only when 12 hours have passed.
#[tauri::command]
async fn check_for_chapters(app: S<'_>, if_due: bool) -> Result<bool> {
    if if_due && !(app.online.check_is_due()? && app.engine.is_installed()) {
        return Ok(false);
    }
    let online = app.online.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = online.check_for_chapters().await {
            tracing::error!("the chapter check failed: {e}");
        }
    });
    Ok(true)
}
#[tauri::command]
async fn is_checking(app: S<'_>) -> Result<bool> {
    Ok(app.online.is_checking())
}

#[tauri::command]
async fn downloads(app: S<'_>) -> Result<Vec<Download>> {
    app.lib.downloads()
}
#[tauri::command]
async fn queue_downloads(app: S<'_>, chapters: Vec<i64>) -> Result<()> {
    app.online.queue_downloads(&chapters)
}
#[tauri::command]
async fn cancel_downloads(app: S<'_>, chapters: Vec<i64>) -> Result<()> {
    app.online.cancel_downloads(&chapters)
}
#[tauri::command]
async fn delete_downloads(app: S<'_>, chapters: Vec<i64>) -> Result<()> {
    file_work(&app, move |lib| chapters.iter().try_for_each(|c| lib.delete_download(*c))).await
}

#[tauri::command]
async fn engine_status(app: S<'_>) -> Result<EngineStatus> {
    Ok(app.engine.status().await)
}
#[tauri::command]
async fn install_engine(app: S<'_>, handle: AppHandle) -> Result<()> {
    app.engine
        .install(move |done, total| {
            let _ = handle.emit("engine-progress", [done, total]);
        })
        .await
}
#[tauri::command]
async fn repos(app: S<'_>) -> Result<Vec<Repo>> {
    app.engine.repos().await
}
#[tauri::command]
async fn add_repo(app: S<'_>, address: String) -> Result<()> {
    app.engine.add_repo(&address).await
}
#[tauri::command]
async fn remove_repo(app: S<'_>, url: String) -> Result<()> {
    app.engine.remove_repo(&url).await
}
#[tauri::command]
async fn extensions(app: S<'_>) -> Result<Vec<Extension>> {
    app.engine.extensions().await
}
#[tauri::command]
async fn change_extensions(app: S<'_>, ids: Vec<String>, action: String) -> Result<()> {
    app.engine.change_extensions(&ids, &action).await
}
#[tauri::command]
async fn sources(app: S<'_>) -> Result<Vec<Source>> {
    app.engine.list().await
}
#[tauri::command]
async fn browse(app: S<'_>, source: String, kind: BrowseKind, query: String, genre: Option<String>, page: u32) -> Result<BrowseResult> {
    app.online.browse(&source, kind, &query, genre.as_deref(), page).await
}
#[tauri::command]
async fn genres(app: S<'_>, source: String) -> Result<Genres> {
    app.online.genres(&source).await
}
/// Whether a title from a source is 18+, for the ones `browse` couldn't tell.
#[tauri::command]
async fn look_at(app: S<'_>, source: String, key: String, title: String) -> Result<Verdict> {
    app.online.look_at(&source, &key, &title).await
}
/// Shows the reader the check of a site that has refused the engine. Returns whether they passed it.
#[tauri::command]
async fn pass_site_check(handle: AppHandle, site: String, title: String, browser: String) -> Result<bool> {
    crate::site_check::pass(&handle, &site, &title, &browser).await
}
#[tauri::command]
async fn open_source_manga(app: S<'_>, source: String, source_name: String, key: String, title: String) -> Result<i64> {
    app.lib.remember_manga(&source, &source_name, &key, &title)
}

/// What is open in the reader, or nothing once it is closed.
#[tauri::command]
async fn show_reading(app: S<'_>, reading: Option<Reading>) -> Result<()> {
    app.discord.show(reading)
}

#[tauri::command]
async fn anilist_status(app: S<'_>) -> Result<Status> {
    app.anilist.status()
}
/// Opens AniList in the reader's browser and waits for them to come back. Returns whether an account was linked.
#[tauri::command]
async fn anilist_link(app: S<'_>, handle: AppHandle, page: SignInPage) -> Result<bool> {
    let open = |url: String| {
        if crate::ANILIST_STAND_IN.is_some() {
            tracing::info!("sign in at {url}");
            return Ok(());
        }
        handle.opener().open_url(url, None::<&str>).map_err(|e| Error::Other(e.to_string()))
    };
    let linked = app.anilist.link(page, open).await?;
    if let Some(window) = handle.get_webview_window(crate::MAIN_WINDOW).filter(|_| linked) {
        let _ = window.set_focus();
    }
    Ok(linked)
}
#[tauri::command]
async fn anilist_cancel_link(app: S<'_>) -> Result<()> {
    app.anilist.cancel_link();
    Ok(())
}
#[tauri::command]
async fn anilist_unlink(app: S<'_>) -> Result<()> {
    app.anilist.unlink()
}
#[tauri::command]
async fn anilist_refresh(app: S<'_>) -> Result<()> {
    app.anilist.refresh_account().await
}
#[tauri::command]
async fn anilist_add_all(app: S<'_>) -> Result<()> {
    app.anilist.add_all()
}
#[tauri::command]
async fn anilist_listing(app: S<'_>, manga: Option<i64>, book: Option<i64>) -> Result<Option<Listing>> {
    app.anilist.listing(manga, book)
}
#[tauri::command]
async fn anilist_search(app: S<'_>, text: String) -> Result<Vec<Candidate>> {
    app.anilist.search(&text).await
}
#[tauri::command]
async fn anilist_choose(app: S<'_>, manga: i64, media: i64, title: String) -> Result<()> {
    app.anilist.choose(manga, media, &title)
}
#[tauri::command]
async fn anilist_set_sending(app: S<'_>, manga: i64, on: bool) -> Result<()> {
    app.anilist.set_sending(manga, on)
}

#[tauri::command]
async fn new_release(app: S<'_>) -> Result<Option<NewRelease>> {
    app.releases.newer().await
}
#[tauri::command]
async fn download_update(app: S<'_>, handle: AppHandle) -> Result<()> {
    app.releases.download(|done, total| drop(handle.emit("update-progress", [done, total]))).await
}
/// Closes Shoka, puts the downloaded version in its place and opens that.
#[tauri::command]
async fn install_update(app: S<'_>, handle: AppHandle) -> Result<()> {
    app.engine.stop().await;
    app.releases.install()?;
    handle.exit(0);
    Ok(())
}
/// Opens a web address in the reader's browser.
#[tauri::command]
async fn open_link(handle: AppHandle, url: String) -> Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(Error::NotFound);
    }
    handle.opener().open_url(url, None::<&str>).map_err(|e| Error::Other(e.to_string()))
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<Wry>) -> bool + Send + Sync + 'static {
    let handler: fn(tauri::ipc::Invoke<Wry>) -> bool = tauri::generate_handler![
        settings,
        set_setting,
        move_files_dir,
        set_local_manga_dir,
        scan_local_manga,
        restore_hidden_local_manga,
        open_folder,
        groups,
        create_group,
        rename_group,
        delete_group,
        set_groups,
        history,
        delete_history,
        files,
        files_size,
        add_files,
        edit_file,
        set_file_cover,
        remove_file,
        open_comic,
        save_comic_progress,
        set_comic_mode,
        open_book,
        close_book,
        save_book_progress,
        add_bookmark,
        delete_bookmark,
        manga_list,
        manga,
        refresh_manga,
        set_in_library,
        set_reading_mode,
        page_count,
        save_chapter_progress,
        mark_read,
        updates,
        check_for_chapters,
        is_checking,
        downloads,
        queue_downloads,
        cancel_downloads,
        delete_downloads,
        engine_status,
        install_engine,
        repos,
        add_repo,
        remove_repo,
        extensions,
        change_extensions,
        sources,
        browse,
        genres,
        look_at,
        pass_site_check,
        open_source_manga,
        show_reading,
        anilist_status,
        anilist_link,
        anilist_cancel_link,
        anilist_unlink,
        anilist_refresh,
        anilist_add_all,
        anilist_listing,
        anilist_search,
        anilist_choose,
        anilist_set_sending,
        new_release,
        download_update,
        install_update,
        open_link
    ];
    move |invoke| {
        // Tauri already refuses websites. This doesn't depend on that.
        if invoke.message.webview_ref().label() != crate::MAIN_WINDOW {
            invoke.resolver.reject("not from here");
            return true;
        }
        handler(invoke)
    }
}
