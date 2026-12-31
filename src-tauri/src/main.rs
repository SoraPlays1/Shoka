#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod protocol;
mod site_check;

use shoka_core::anilist::{AniList, Config, SystemVault};
use shoka_core::books::OpenBooks;
use shoka_core::discord::{self, Discord};
use shoka_core::engine::Engine;
use shoka_core::online::Online;
use shoka_core::release::{Home, Releases};
use shoka_core::Library;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager, RunEvent};

/// Shoka's number at AniList, from https://anilist.co/settings/developer. It isn't a secret.
const ANILIST_CLIENT: &str = "62500";

/// An address to use instead of AniList's, for testing. Fixed when building, so that nothing on the reader's computer can send
/// their sign-in elsewhere.
pub const ANILIST_STAND_IN: Option<&str> = option_env!("SHOKA_ANILIST_STAND_IN");

/// Shoka's number at Discord, from https://discord.com/developers/applications. It isn't a secret.
const DISCORD_CLIENT: &str = "1588269171777740893";

/// The start of a pipe's name to use instead of Discord's, for testing.
const DISCORD_STAND_IN: Option<&str> = option_env!("SHOKA_DISCORD_STAND_IN");

/// `owner/name` on GitHub, set when building a release. Without it, Shoka doesn't look for newer versions.
const RELEASE_REPO: Option<&str> = option_env!("SHOKA_RELEASE_REPO");
/// An address to use instead of GitHub's, for testing. Fixed when building for the same reason.
const RELEASE_STAND_IN: Option<&str> = option_env!("SHOKA_RELEASE_STAND_IN");

/// The only window that may use Shoka's commands and files.
pub const MAIN_WINDOW: &str = "main";

pub struct App {
    pub lib: Arc<Library>,
    pub engine: Arc<Engine>,
    pub online: Arc<Online>,
    pub books: Arc<OpenBooks>,
    pub anilist: Arc<AniList>,
    pub discord: Arc<Discord>,
    pub releases: Releases,
    pub data_dir: PathBuf,
}

fn main() {
    if let Some(code) = shoka_core::java::run_if_asked() {
        std::process::exit(code);
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().with_denylist(&[site_check::WINDOW]).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("shoka", protocol::handle)
        .setup(|app| {
            let state = open(app)?;
            let online = state.online.clone();
            tauri::async_runtime::spawn(async move { online.run_downloads().await });
            let anilist = state.anilist.clone();
            tauri::async_runtime::spawn(async move { anilist.run().await });
            let discord = state.discord.clone();
            tauri::async_runtime::spawn(async move { discord.run().await });
            app.manage(state);
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("Shoka could not start");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app.try_state::<App>() {
                tauri::async_runtime::block_on(state.engine.stop());
            }
        }
    });
}

fn open(app: &tauri::App) -> Result<App, Box<dyn std::error::Error>> {
    // SHOKA_DATA_DIR keeps everything in one folder, away from the real library, for trying things out.
    let (data_dir, files_dir) = match std::env::var_os("SHOKA_DATA_DIR") {
        Some(dir) => (PathBuf::from(&dir), PathBuf::from(&dir).join("files")),
        None => (app.path().app_local_data_dir()?, app.path().home_dir()?.join("Shoka Library")),
    };
    start_logging(&data_dir)?;
    tracing::info!("Shoka {} started", app.package_info().version);

    let lib = Arc::new(Library::open(&data_dir, &files_dir)?);
    let engine = Arc::new(Engine::new(data_dir.join("engine"), std::env::current_exe()?));
    let handle = app.handle().clone();
    let online = Arc::new(Online::new(lib.clone(), engine.clone(), move |event| {
        let _ = handle.emit("online", event);
    }));
    let handle = app.handle().clone();
    // Each library has a sign-in of its own, so trying things out never touches the real one.
    let vault = SystemVault(format!("AniList for {}", data_dir.display()));
    let anilist = Arc::new(AniList::new(lib.clone(), anilist_config(), Box::new(vault), move || {
        let _ = handle.emit("anilist", ());
    }));
    let discord = Arc::new(Discord::new(lib.clone(), anilist.clone(), discord_config()));
    let releases = Releases::new(release_home(), app.package_info().version.clone(), data_dir.join("update"));
    Ok(App { lib, engine, online, books: Arc::default(), anilist, discord, releases, data_dir })
}

fn anilist_config() -> Config {
    let mut config = Config::new(ANILIST_CLIENT);
    if let Some(stand_in) = ANILIST_STAND_IN {
        config.api = stand_in.into();
        config.site = stand_in.into();
    }
    config
}

fn discord_config() -> discord::Config {
    let mut config = discord::Config::new(DISCORD_CLIENT);
    if let Some(stand_in) = DISCORD_STAND_IN {
        config.client_id = "1".into();
        config.pipe = stand_in.into();
    }
    config
}

fn release_home() -> Option<Home> {
    let mut home = Home::github(RELEASE_REPO.filter(|r| !r.is_empty())?);
    if let Some(stand_in) = RELEASE_STAND_IN {
        home.api = stand_in.into();
        home.site = stand_in.into();
    }
    Some(home)
}

fn start_logging(data_dir: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("shoka")
        .filename_suffix("log")
        .max_log_files(5)
        .build(data_dir.join("logs"))?;
    tracing_subscriber::fmt().with_ansi(false).with_max_level(tracing::Level::INFO).with_writer(std::sync::Mutex::new(file)).init();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("crash: {info}");
        default(info);
    }));
    Ok(())
}
