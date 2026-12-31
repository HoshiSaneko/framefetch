mod browser_cookies;
mod webview_url;
mod media_tools;
mod xiaohongshu;
mod xiaohongshu_download;
mod bilibili;
mod bilibili_download;
mod removal;
mod download;
mod storage_layout;
mod store;
mod changes;
mod logging;
mod system;
mod douyin;
mod douyin_download;
mod douyin_batch;
mod commands;
mod engine;
mod links;
mod models;
mod providers;
mod qr_login;
mod telegram;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(douyin::LoginGate::default())
        .manage(bilibili::LoginGate::default())
        .manage(xiaohongshu::LoginGate::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            system::show_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            bilibili::clean_stale_exports(app.handle()).map_err(std::io::Error::other)?;
            let root = app.path().app_data_dir()?;
            logging::init(&root);
            logging::write(format!("[app] started {}{}", env!("CARGO_PKG_VERSION"), if cfg!(debug_assertions) { " (debug build)" } else { "" }));
            let downloads = app.path().download_dir()?.join("FrameFetch");
            let engine = tauri::async_runtime::block_on(engine::Engine::load(root, downloads)).map_err(std::io::Error::other)?;
            std::fs::create_dir_all(engine.thumbs())?;
            app.asset_protocol_scope().allow_directory(engine.thumbs(), false)?;
            app.manage(engine::Shared(engine.clone()));
            engine.start_scheduler(app.handle().clone());
            if let Err(error) = system::create_tray(app.handle()) { logging::write(format!("[tray] {error}")); }
            Ok(())
        })
        .on_window_event(|window, event| {
            let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
            if window.label() != "main" { return; }
            let app = window.app_handle();
            let engine = app.state::<engine::Shared>().0.clone();
            // Without a tray icon there would be no way back to a hidden window.
            let keep = app.tray_by_id("main").is_some()
                && tauri::async_runtime::block_on(async { engine.data.lock().await.settings.keep_running });
            if keep {
                api.prevent_close();
                let _ = window.hide();
            } else { app.exit(0); }
        })
        .invoke_handler(tauri::generate_handler![
            xiaohongshu::xiaohongshu_qr_start,
            xiaohongshu::xiaohongshu_qr_poll,
            xiaohongshu::xiaohongshu_qr_cancel,
            xiaohongshu::xiaohongshu_login_open,
            xiaohongshu::xiaohongshu_login_status,
            xiaohongshu::xiaohongshu_login_finish,
            xiaohongshu::xiaohongshu_logout,
            xiaohongshu_download::xiaohongshu_preview,
            xiaohongshu_download::enqueue_xiaohongshu,
            bilibili::bilibili_login_open,
            bilibili::bilibili_profile,
            bilibili::bilibili_qr_start,
            bilibili::bilibili_qr_poll,
            bilibili::bilibili_qr_cancel,
            bilibili::bilibili_login_status,
            bilibili::bilibili_login_finish,
            bilibili::bilibili_logout,
            bilibili_download::bilibili_preview,
            bilibili_download::enqueue_bilibili,
            douyin::douyin_login_open,
            douyin::douyin_profile,
            douyin_download::douyin_library,
            douyin_batch::enqueue_douyin_batch,
            douyin::douyin_qr_start,
            douyin::douyin_qr_poll,
            douyin::douyin_qr_cancel,
            douyin::douyin_login_status,
            douyin::douyin_login_finish,
            douyin::douyin_logout,
            commands::snapshot,
            commands::telegram_avatar,
            commands::remove_downloads,
            commands::open_download,
            commands::playback_path,
            commands::open_external_link,
            commands::clipboard_links,
            commands::restore_session,
            commands::save_settings,
            commands::send_code,
            commands::sign_in,
            commands::check_password,
            qr_login::start_qr_login,
            qr_login::poll_qr_login,
            qr_login::cancel_qr_login,
            commands::logout,
            commands::preview_link,
            commands::enqueue_links,
            commands::control_downloads,
            commands::reveal_download,
            commands::open_download_folder,
            commands::open_logs
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start FrameFetch")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event { system::show_window(_app); }
        });
}

