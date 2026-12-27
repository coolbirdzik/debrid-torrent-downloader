mod app;
mod clipboard;
mod update;
mod theme;
mod taskbar;
mod thumbs;

use app::{AddResult, App, DeleteOutcome, DraftKey, LibraryPatch, LibraryRemoval, PikPakStatus, QueueItem, RemoteList, RemoteQueueItem, RemoteQueueResult, SettingsPatch, Snapshot};
use rdbatch_core::error::Error;
use rdbatch_core::stream::{StreamList, StreamSource};
use rdbatch_core::models::{CloudKind, Msg, PikPakAccount, PikPakTrashItem, Provider, Settings, TorBoxAccount, User};
use rdbatch_core::provider::pikpak::DeviceLogin;
use serde::Serialize;
use std::sync::Arc;
use tauri::{Manager, State};
use tauri_plugin_opener::OpenerExt;

/// Errors cross the IPC boundary as `{ key, args }` so the UI can translate them.
#[derive(Serialize)]
pub struct ApiError(Msg);

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        ApiError(error.friendly())
    }
}

type Cmd<T> = Result<T, ApiError>;
type Shared<'a> = State<'a, Arc<App>>;

#[tauri::command]
fn bootstrap(app: Shared) -> Snapshot {
    app.snapshot()
}

#[tauri::command]
fn update_settings(app: Shared, patch: SettingsPatch) -> Settings {
    app.inner().update_settings(patch)
}

#[tauri::command]
fn save_token(app: Shared, token: String) -> Option<Msg> {
    app.save_token(&token)
}

#[tauri::command]
async fn connect(app: Shared<'_>, provider: Option<rdbatch_core::models::Provider>) -> Cmd<User> {
    Ok(app.connect(provider).await?)
}

#[tauri::command]
fn library_add(app: Shared, text: String, providers: Vec<rdbatch_core::models::Provider>) -> AddResult {
    app.inner().library_add(&text, providers)
}

#[tauri::command]
fn library_update(app: Shared, patches: Vec<LibraryPatch>) {
    app.library_update(patches)
}

#[tauri::command]
async fn library_remove(app: Shared<'_>, patches: Vec<LibraryPatch>, delete_cloud: bool, purge: bool) -> Cmd<LibraryRemoval> {
    Ok(app.library_remove(patches, delete_cloud, purge).await)
}

#[tauri::command]
fn library_reset(app: Shared) {
    app.library_reset()
}

#[tauri::command]
fn library_cancel_inspect(app: Shared) {
    app.library_cancel_inspect()
}

#[tauri::command]
fn library_retry(app: Shared, keys: Option<Vec<DraftKey>>) {
    app.inner().library_retry(keys)
}

#[tauri::command]
async fn library_refresh(app: Shared<'_>) -> Cmd<Snapshot> {
    Ok(app.inner().library_refresh().await)
}

#[tauri::command]
fn queue_add(app: Shared, items: Vec<QueueItem>) -> Cmd<Vec<String>> {
    Ok(app.queue_add(items)?)
}

#[tauri::command]
async fn queue_start(app: Shared<'_>, ids: Option<Vec<String>>) -> Cmd<()> {
    Ok(app.inner().queue_start(ids).await?)
}

#[tauri::command]
async fn queue_pause(app: Shared<'_>) -> Cmd<()> {
    app.queue_pause().await;
    Ok(())
}

#[tauri::command]
async fn queue_stop(app: Shared<'_>, ids: Option<Vec<String>>) -> Cmd<()> {
    app.queue_stop(ids).await;
    Ok(())
}

#[tauri::command]
async fn queue_remove(app: Shared<'_>, ids: Vec<String>) -> Cmd<Vec<String>> {
    Ok(app.queue_remove(ids).await)
}

#[tauri::command]
async fn queue_clear(app: Shared<'_>, only_completed: bool) -> Cmd<Vec<String>> {
    Ok(app.queue_clear(only_completed).await)
}

#[tauri::command]
async fn torbox_account(app: Shared<'_>) -> Cmd<TorBoxAccount> {
    Ok(app.torbox_account().await?)
}

#[tauri::command]
async fn pikpak_status(app: Shared<'_>) -> Cmd<PikPakStatus> {
    Ok(app.pikpak_status().await)
}

/// Runs PikPak's official install script; it takes no arguments, so the page cannot choose what runs.
#[tauri::command]
async fn pikpak_install() -> Cmd<()> {
    Ok(rdbatch_core::provider::pikpak::install_cli().await?)
}

#[tauri::command]
async fn pikpak_login_start(app: Shared<'_>) -> Cmd<DeviceLogin> {
    Ok(app.pikpak_login_start().await?)
}

#[tauri::command]
async fn pikpak_login_poll(app: Shared<'_>, device_code: String) -> Cmd<bool> {
    Ok(app.pikpak_login_poll(&device_code).await?)
}

#[tauri::command]
async fn pikpak_logout(app: Shared<'_>) -> Cmd<()> {
    Ok(app.pikpak_logout().await?)
}

#[tauri::command]
async fn pikpak_account(app: Shared<'_>) -> Cmd<PikPakAccount> {
    Ok(app.pikpak_account().await?)
}

#[tauri::command]
async fn pikpak_trash(app: Shared<'_>) -> Cmd<Vec<PikPakTrashItem>> {
    Ok(app.pikpak_trash().await?)
}

#[tauri::command]
async fn pikpak_restore(app: Shared<'_>, ids: Vec<String>) -> Cmd<()> {
    Ok(app.pikpak_restore(&ids).await?)
}

/// Only PikPak's own pages (the device activation page from `auth login`) can be opened this way.
#[tauri::command]
fn pikpak_open_page(handle: tauri::AppHandle, url: String) -> Cmd<()> {
    let allowed = tauri::Url::parse(&url).is_ok_and(|u| u.scheme() == "https" && matches!(u.host_str(), Some("mypikpak.com" | "www.mypikpak.com")));
    if !allowed {
        return Err(ApiError(Msg::plain("Liên kết không hợp lệ.")));
    }
    handle.opener().open_url(url, None::<&str>).map_err(|e| ApiError(Msg::plain(&e.to_string())))
}

#[tauri::command]
async fn remote_list(app: Shared<'_>, provider: Provider, kind: Option<CloudKind>) -> Cmd<RemoteList> {
    Ok(app.remote_list(provider, kind.unwrap_or_default()).await?)
}

#[tauri::command]
async fn remote_queue(app: Shared<'_>, items: Vec<RemoteQueueItem>, directory: String) -> Cmd<RemoteQueueResult> {
    Ok(app.remote_queue(items, directory).await?)
}

#[tauri::command]
async fn remote_delete(app: Shared<'_>, provider: Provider, kind: Option<CloudKind>, ids: Vec<String>, list_account: String) -> Cmd<Vec<DeleteOutcome>> {
    Ok(app.remote_delete(provider, kind.unwrap_or_default(), ids, list_account).await?)
}

#[tauri::command]
async fn stream_files(app: Shared<'_>, provider: Provider, id: String, list_account: Option<String>, select: Option<bool>) -> Cmd<StreamList> {
    Ok(app.stream_files(provider, id, list_account, select.unwrap_or(false)).await?)
}

#[tauri::command]
async fn stream_url(app: Shared<'_>, provider: Provider, id: String, link_index: usize, list_account: Option<String>) -> Cmd<StreamSource> {
    Ok(app.stream_url(provider, id, link_index, list_account).await?)
}

/// Thumbnail ID → image hash (`null` for a video known to give no frame), loaded once by the Library.
#[tauri::command]
fn thumbnails(app: Shared<'_>) -> std::collections::HashMap<String, Option<String>> {
    app.thumbs.known()
}

/// A token for the `thumb` scheme that streams this video, or `null` when it can't be read yet.
#[tauri::command]
async fn thumbnail_source(app: Shared<'_>, provider: Provider, source_key: String, file_id: i32, torrent_id: Option<String>, list_account: Option<String>) -> Cmd<Option<String>> {
    Ok(app.thumbnail_source(provider, &source_key, file_id, torrent_id, list_account).await?)
}

/// Stores the captured JPEG (or, with `jpeg` null, that the video gives no frame) and drops the source token.
#[tauri::command]
fn thumbnail_save(app: Shared<'_>, id: String, token: Option<String>, jpeg: Option<Vec<u8>>) -> Cmd<Option<String>> {
    if let Some(token) = &token {
        app.thumbs.release(token);
    }
    app.thumbs.save(&id, jpeg).map_err(|e| ApiError(Msg::plain(&e)))
}

/// Drops a source token without recording anything (the read failed for a reason worth retrying later).
#[tauri::command]
fn thumbnail_release(app: Shared<'_>, token: String) {
    app.thumbs.release(&token);
}

#[tauri::command]
fn open_external_player(app: Shared<'_>, url: String, filename: String) -> Cmd<()> {
    Ok(app.open_external_player(&url, &filename)?)
}

#[tauri::command]
fn open_folder(handle: tauri::AppHandle, path: String) -> Cmd<()> {
    let target = std::path::PathBuf::from(&path);
    if !target.is_dir() {
        return Err(ApiError(Msg::plain("Thư mục không tồn tại.")));
    }
    handle.opener().open_path(path, None::<&str>).map_err(|e| ApiError(Msg::plain(&e.to_string())))
}

/// Only the provider token pages can be opened from the UI.
#[tauri::command]
fn open_token_page(handle: tauri::AppHandle, provider: rdbatch_core::models::Provider) -> Cmd<()> {
    handle.opener().open_url(provider.token_page(), None::<&str>).map_err(|e| ApiError(Msg::plain(&e.to_string())))
}

#[tauri::command]
async fn check_update(handle: tauri::AppHandle) -> Cmd<update::UpdateInfo> {
    // tauri.conf.json points at package.json, the single version that release tags are checked against.
    let current = handle.package_info().version.to_string();
    update::check(&current).await.map_err(ApiError)
}

#[tauri::command]
async fn install_update(handle: tauri::AppHandle, app: Shared<'_>, guard: State<'_, update::UpdateGuard>, version: String) -> Cmd<()> {
    let _lock = guard.0.try_lock().map_err(|_| ApiError(Msg::plain("Đang cập nhật ứng dụng…")))?;
    update::install(&handle, app.inner(), &version).await.map_err(ApiError)
}

/// Opens a release page or installer; only GitHub release URLs of this project are accepted.
#[tauri::command]
fn open_release(handle: tauri::AppHandle, url: String) -> Cmd<()> {
    if !update::is_trusted_url(&url) {
        return Err(ApiError(Msg::plain("Liên kết bản cập nhật không hợp lệ.")));
    }
    handle.opener().open_url(url, None::<&str>).map_err(|e| ApiError(Msg::plain(&e.to_string())))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let revealed = std::sync::atomic::AtomicBool::new(false);
    tauri::Builder::default()
        .on_page_load(move |webview, payload| {
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Finished
                && payload.url().scheme() != "about" && !revealed.swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                let _ = webview.window().show();
            }
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::UpdateGuard::default())
        // Video bytes and cached thumbnails for the Library (see thumbs.rs). Requests only start after setup.
        .register_asynchronous_uri_scheme_protocol(thumbs::SCHEME, |ctx, request, responder| {
            let Some(app) = ctx.app_handle().try_state::<Arc<App>>().map(|state| state.inner().clone()) else {
                responder.respond(tauri::http::Response::builder().status(503).body(Vec::new()).unwrap());
                return;
            };
            tauri::async_runtime::spawn(async move { responder.respond(app.thumbs.serve(request).await) });
        })
        .setup(|app| {
            // RDBATCH_DATA_DIR keeps all data in one folder (tests, screenshots). A file named `portable` next to the
            // executable does the same with `<exe folder>/data`, which is how the portable zip is laid out.
            let portable = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
                .filter(|folder| folder.join("portable").is_file())
                .map(|folder| folder.join("data"));
            let directory = match (std::env::var_os("RDBATCH_DATA_DIR"), portable) {
                (Some(custom), _) => std::path::PathBuf::from(custom),
                (None, Some(folder)) => folder,
                (None, None) => app.path().app_data_dir()?,
            };
            let downloads = app.path().download_dir().map(|d| d.join("DebridDock")).unwrap_or_else(|_| directory.join("downloads"));
            let state = App::new(app.handle().clone(), directory, downloads.to_string_lossy().to_string());
            tauri::async_runtime::spawn(state.clone().background());
            state.clone().start_inspection();
            // Learn whether the PikPak CLI session is still signed in (it may have expired while the app was closed).
            let pikpak = state.clone();
            tauri::async_runtime::spawn(async move { pikpak.check_pikpak_session().await });
            // Before the first paint, so the title bar never flashes in the wrong color.
            state.paint_title_bar();
            app.manage(state);
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { .. } => {
                if let Some(app) = window.try_state::<Arc<App>>() {
                    app.save_now();
                }
            }
            // "System" appearance follows the OS theme, title bar included.
            tauri::WindowEvent::ThemeChanged(_) => {
                if let Some(app) = window.try_state::<Arc<App>>() {
                    app.paint_title_bar();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            update_settings,
            save_token,
            connect,
            library_add,
            library_update,
            library_remove,
            library_reset,
            library_cancel_inspect,
            library_retry,
            library_refresh,
            queue_add,
            queue_start,
            queue_pause,
            queue_stop,
            queue_remove,
            queue_clear,
            remote_list,
            remote_queue,
            remote_delete,
            torbox_account,
            pikpak_status,
            pikpak_install,
            pikpak_login_start,
            pikpak_login_poll,
            pikpak_logout,
            pikpak_account,
            pikpak_trash,
            pikpak_restore,
            pikpak_open_page,
            stream_files,
            stream_url,
            thumbnails,
            thumbnail_source,
            thumbnail_save,
            thumbnail_release,
            open_external_player,
            open_folder,
            open_token_page,
            check_update,
            install_update,
            open_release,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the application");
}
