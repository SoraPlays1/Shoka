#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod protocol;
mod release;

use shoka_core::books::OpenBooks;
use shoka_core::engine::Engine;
use shoka_core::online::Online;
use shoka_core::Library;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager, RunEvent};

pub struct App {
    pub lib: Arc<Library>,
    pub engine: Arc<Engine>,
    pub online: Arc<Online>,
    pub books: Arc<OpenBooks>,
    pub data_dir: PathBuf,
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("shoka", protocol::handle)
        .setup(|app| {
            let state = open(app)?;
            let online = state.online.clone();
            tauri::async_runtime::spawn(async move { online.run_downloads().await });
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
    let engine = Arc::new(Engine::new(data_dir.join("engine")));
    let handle = app.handle().clone();
    let online = Arc::new(Online::new(lib.clone(), engine.clone(), move |event| {
        let _ = handle.emit("online", event);
    }));
    Ok(App { lib, engine, online, books: Arc::default(), data_dir })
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
