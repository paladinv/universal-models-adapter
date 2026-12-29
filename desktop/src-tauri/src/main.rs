#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::PathBuf;
use std::{collections::BTreeMap, sync::Mutex};
use tauri::State;
use uma_core::guided::{DuplicateScan, ModelCopy, ScanFolder};
use uma_core::{Bundle, Catalog, Engine, Format, Migration, Scan};
struct Jobs(Mutex<()>);
struct Remote(Mutex<Option<uma_core::companion::Companion>>);
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[tauri::command]
async fn scan_models(path: PathBuf) -> Result<Scan, String> {
    tauri::async_runtime::spawn_blocking(move || uma_core::scan(&path).map_err(error))
        .await
        .map_err(error)?
}
#[tauri::command]
fn detect_engines() -> Vec<Engine> {
    uma_core::engines()
}
#[tauri::command]
fn model_compatibility(format: Format) -> BTreeMap<String, String> {
    uma_core::compatibility(&format)
}
#[tauri::command]
async fn library_catalog(library: PathBuf) -> Result<Catalog, String> {
    tauri::async_runtime::spawn_blocking(move || uma_core::catalog(&library).map_err(error))
        .await
        .map_err(error)?
}
#[tauri::command]
async fn scan_duplicates(
    library: PathBuf,
    folders: Vec<ScanFolder>,
) -> Result<DuplicateScan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::guided::find_duplicates(&library, &folders).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn preview_migration(library: PathBuf, copies: Vec<ModelCopy>) -> Result<Migration, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::guided::preview_copies(&library, copies).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn record_verification(
    library: PathBuf,
    id: String,
    confirmed: Vec<usize>,
) -> Result<Migration, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::guided::record_verification(&library, &id, &confirmed).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn execute_job(
    app: tauri::AppHandle,
    library: PathBuf,
    id: String,
    action: String,
) -> Result<Migration, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state: State<Jobs> = app.state();
        let _guard = state.0.lock().map_err(error)?;
        match &action[..] {
            "apply" => uma_core::apply(&library, &id),
            "finalize" => uma_core::finalize(&library, &id),
            "rollback" => uma_core::rollback(&library, &id),
            _ => return Err("Unknown job action".into()),
        }
        .map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn start_companion(
    state: State<Remote>,
    library: PathBuf,
    address: String,
    certificate: PathBuf,
    key: PathBuf,
) -> Result<uma_core::companion::CompanionStatus, String> {
    let mut remote = state.0.lock().map_err(error)?;
    if remote.is_some() {
        return Err("Stop the current endpoint first".into());
    }
    let server = uma_core::companion::Companion::start(
        address.parse().map_err(error)?,
        &certificate,
        &key,
        library,
    )
    .map_err(error)?;
    let status = server.status();
    *remote = Some(server);
    Ok(status)
}
#[tauri::command]
fn companion_status(
    state: State<Remote>,
) -> Result<Option<uma_core::companion::CompanionStatus>, String> {
    Ok(state.0.lock().map_err(error)?.as_ref().map(|s| s.status()))
}
#[tauri::command]
fn companion_control(state: State<Remote>, action: String) -> Result<(), String> {
    let mut remote = state.0.lock().map_err(error)?;
    match action.as_str() {
        "stop" => {
            *remote = None;
        }
        "pair" => remote
            .as_ref()
            .ok_or("Companion inactive")?
            .rotate_pairing(),
        "revoke" => remote.as_ref().ok_or("Companion inactive")?.revoke_all(),
        _ => return Err("Unknown companion action".into()),
    };
    Ok(())
}
#[tauri::command]
async fn approve_remote(app: tauri::AppHandle, id: String, approve: bool) -> Result<(), String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let remote: State<Remote> = app.state();
        let (request, library) = {
            let guard = remote.0.lock().map_err(error)?;
            let server = guard.as_ref().ok_or("Companion inactive")?;
            (
                server.take_request(&id).map_err(error)?,
                server.library().to_owned(),
            )
        };
        if approve {
            let jobs: State<Jobs> = app.state();
            let _guard = jobs.0.lock().map_err(error)?;
            match request.action.as_str() {
                "apply" => uma_core::apply(&library, &request.job),
                "finalize" => uma_core::finalize(&library, &request.job),
                "rollback" => uma_core::rollback(&library, &request.job),
                _ => return Err("Unknown request".into()),
            }
            .map_err(error)?;
        }
        Ok(())
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn preview_attachment(
    library: PathBuf,
    model_id: String,
    destination: PathBuf,
) -> Result<uma_core::Attachment, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::plan_attachment(&library, &model_id, &destination).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn attachment_action(
    app: tauri::AppHandle,
    library: PathBuf,
    id: String,
    action: String,
) -> Result<uma_core::Attachment, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let jobs: State<Jobs> = app.state();
        let _guard = jobs.0.lock().map_err(error)?;
        match action.as_str() {
            "attach" => uma_core::apply_attachment(&library, &id),
            "detach" => uma_core::detach(&library, &id),
            _ => return Err("Unknown reference action".into()),
        }
        .map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn check_health(
    library: PathBuf,
    model_id: Option<String>,
) -> Result<Vec<uma_core::Health>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        match model_id {
            Some(id) => uma_core::inspect_model_health(&library, &id).map(|model| vec![model]),
            None => uma_core::inspect_health(&library),
        }
        .map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn repair_reference(
    library: PathBuf,
    repair: uma_core::ReferenceRepair,
) -> Result<uma_core::Health, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::repair_reference(&library, &repair).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn hf_list(
    repo: String,
    revision: String,
    token: String,
) -> Result<uma_core::download::Repository, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::download::list(&repo, &revision, &token).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn hf_download(
    library: PathBuf,
    repo: String,
    revision: String,
    filename: String,
    token: String,
) -> Result<Vec<Bundle>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::download::download(&library, &repo, &revision, &filename, &token).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn hf_download_jobs(
    library: PathBuf,
) -> Result<Vec<uma_core::download::DownloadJob>, String> {
    tauri::async_runtime::spawn_blocking(move || uma_core::download::jobs(&library).map_err(error))
        .await
        .map_err(error)?
}
#[tauri::command]
async fn hf_retry_download(
    library: PathBuf,
    id: String,
    token: String,
) -> Result<Vec<Bundle>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::download::retry(&library, &id, &token).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn hf_selection(
    repository: uma_core::download::Repository,
    filename: String,
) -> Result<Vec<uma_core::download::RemoteFile>, String> {
    uma_core::download::select(&repository, &filename).map_err(error)
}
fn main() {
    tauri::Builder::default()
        .manage(Jobs(Mutex::new(())))
        .manage(Remote(Mutex::new(None)))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            scan_models,
            detect_engines,
            model_compatibility,
            library_catalog,
            scan_duplicates,
            preview_migration,
            record_verification,
            execute_job,
            start_companion,
            companion_status,
            companion_control,
            approve_remote,
            preview_attachment,
            attachment_action,
            check_health,
            repair_reference,
            hf_list,
            hf_download,
            hf_download_jobs,
            hf_retry_download,
            hf_selection
        ])
        .run(tauri::generate_context!())
        .expect("Unable to start desktop application");
}
