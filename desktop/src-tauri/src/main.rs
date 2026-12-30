#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::PathBuf;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::State;
use uma_core::guided::{DuplicateScan, ModelCopy, ScanFolder};
use uma_core::{Bundle, Catalog, Engine, Format, Migration, Scan};
struct Jobs(Mutex<()>);
struct BenchmarkTask(Mutex<Option<Arc<AtomicBool>>>);
struct OptimizationTask(Mutex<Option<Arc<AtomicBool>>>);
struct PlaygroundTask(Mutex<Option<Arc<AtomicBool>>>, AtomicBool);
struct Remote(Mutex<Option<uma_core::companion::Companion>>);
struct MediaTask(Mutex<Option<Arc<AtomicBool>>>);
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn progress_observer(app: tauri::AppHandle, token: Option<String>) -> uma_core::progress::Observer {
    use tauri::Emitter;
    uma_core::progress::observe(move |event| {
        let _ = app.emit(
            "uma-progress",
            serde_json::json!({"token":token,"progress":event}),
        );
    })
}
#[tauri::command]
async fn scan_models(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    path: PathBuf,
) -> Result<Scan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::scan(&path).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn detect_engines() -> Vec<Engine> {
    uma_core::engines()
}
// Open a saved scan for review without enabling model-changing operations.
fn review_launch() -> Option<(PathBuf, String)> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() == 3 && args[0] == "--review-plan" {
        Some((PathBuf::from(&args[1]), args[2].clone()))
    } else {
        None
    }
}
#[tauri::command]
async fn optimization_launch_review() -> Result<Option<uma_core::optimization::Plan>, String> {
    let Some((library, id)) = review_launch() else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::optimization::load(&library, &id)
            .map(Some)
            .map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn optimization_command(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    request: uma_core::optimization::Request,
    task: State<'_, OptimizationTask>,
) -> Result<serde_json::Value, String> {
    if review_launch().is_some()
        && !matches!(
            &request,
            uma_core::optimization::Request::Discover
                | uma_core::optimization::Request::Scan { .. }
                | uma_core::optimization::Request::List
                | uma_core::optimization::Request::Get { .. }
                | uma_core::optimization::Request::Details { .. }
                | uma_core::optimization::Request::Edit { .. }
        )
    {
        return Err("This window is for scanning and plan review only. Choose a permanent central library and reopen UMA normally before executing model-changing actions.".into());
    }
    let executing = matches!(&request, uma_core::optimization::Request::Execute { .. });
    let cancel = Arc::new(AtomicBool::new(false));
    if executing {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("An optimization plan is already running".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        let action_id = match &request {
            uma_core::optimization::Request::Verify { action_id, .. }
            | uma_core::optimization::Request::Cleanup { action_id, .. }
            | uma_core::optimization::Request::Rollback { action_id, .. }
            | uma_core::optimization::Request::DiscardStaging { action_id, .. } => {
                Some(action_id.clone())
            }
            _ => None,
        };
        let _action = action_id.as_deref().map(uma_core::progress::action);
        uma_core::progress::phase("Preparing model operation");
        uma_core::optimization::dispatch(&library, request, &cancel).map_err(error)
    })
    .await;
    if executing {
        *task.0.lock().map_err(error)? = None;
    }
    result.map_err(error)?
}
#[tauri::command]
fn optimization_stop(task: State<'_, OptimizationTask>) -> Result<bool, String> {
    if let Some(cancel) = task.0.lock().map_err(error)?.as_ref() {
        cancel.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
}
#[tauri::command]
async fn unsloth_command(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    request: uma_core::unsloth::Request,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::unsloth::dispatch(&library, request).map_err(error)
    })
    .await
    .map_err(error)?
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
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    folders: Vec<ScanFolder>,
) -> Result<DuplicateScan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::guided::find_duplicates(&library, &folders).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn preview_migration(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    copies: Vec<ModelCopy>,
) -> Result<Migration, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::guided::preview_copies(&library, copies).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn record_verification(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    id: String,
    confirmed: Vec<usize>,
) -> Result<Migration, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::guided::record_verification(&library, &id, &confirmed).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn execute_job(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    id: String,
    action: String,
) -> Result<Migration, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app.clone(), progress_id);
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
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    model_id: String,
    destination: PathBuf,
) -> Result<uma_core::Attachment, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::plan_attachment(&library, &model_id, &destination).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn attachment_action(
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    id: String,
    action: String,
) -> Result<uma_core::Attachment, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app.clone(), progress_id);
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
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    model_id: Option<String>,
) -> Result<Vec<uma_core::Health>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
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
    app: tauri::AppHandle,
    progress_id: Option<String>,
    library: PathBuf,
    repair: uma_core::ReferenceRepair,
) -> Result<uma_core::Health, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _observer = progress_observer(app, progress_id);
        uma_core::repair_reference(&library, &repair).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn benchmark_runtime_paths() -> uma_core::benchmark::RuntimePaths {
    uma_core::benchmark::runtime_paths()
}

#[tauri::command]
async fn benchmark_history(
    library: PathBuf,
) -> Result<Vec<uma_core::benchmark::Benchmark>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::benchmark::history(&library).map_err(error)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
async fn run_benchmark(
    library: PathBuf,
    request: uma_core::benchmark::BenchmarkRequest,
    task: State<'_, BenchmarkTask>,
) -> Result<uma_core::benchmark::Benchmark, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("A benchmark is already running".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        uma_core::benchmark::run(&library, &request, &cancel).map_err(error)
    })
    .await;
    *task.0.lock().map_err(error)? = None;
    result.map_err(error)?
}

#[tauri::command]
fn cancel_benchmark(task: State<'_, BenchmarkTask>) -> Result<bool, String> {
    if let Some(cancel) = task.0.lock().map_err(error)?.as_ref() {
        cancel.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
fn playground_runtime_paths(completion: Option<PathBuf>) -> uma_core::playground::RuntimePaths {
    uma_core::playground::runtime_paths(completion.as_deref())
}

#[tauri::command]
async fn playground_generate(
    library: Option<PathBuf>,
    request: uma_core::playground::Request,
    on_event: tauri::ipc::Channel<uma_core::playground::Event>,
    task: State<'_, PlaygroundTask>,
) -> Result<uma_core::playground::Outcome, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("A playground response is already generating".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        uma_core::playground::run(library.as_deref(), &request, &cancel, |event| {
            on_event
                .send(event)
                .map_err(|error| error.to_string().into())
        })
        .map_err(error)
    })
    .await;
    *task.0.lock().map_err(error)? = None;
    result.map_err(error)?
}

#[tauri::command]
fn playground_stop(task: State<'_, PlaygroundTask>) -> Result<bool, String> {
    if let Some(cancel) = task.0.lock().map_err(error)?.as_ref() {
        cancel.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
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
async fn hf_search(
    query: String,
    format: uma_core::download::discovery::SearchFormat,
    cursor: Option<uma_core::download::discovery::SearchCursor>,
) -> Result<uma_core::download::discovery::DiscoveryPage, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::download::discovery::search(&query, format, cursor).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn hf_compare(
    selections: Vec<uma_core::download::discovery::ComparisonSelection>,
) -> Result<uma_core::download::discovery::Comparison, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::download::discovery::compare(&selections).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn detect_hardware() -> Result<uma_core::hardware::Hardware, String> {
    tauri::async_runtime::spawn_blocking(uma_core::hardware::detect)
        .await
        .map_err(error)
}
#[tauri::command]
async fn model_memory_preview(
    files: Vec<uma_core::download::RemoteFile>,
) -> Result<uma_core::hardware::MemoryPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::hardware::estimate(uma_core::hardware::detect(), &files)
    })
    .await
    .map_err(error)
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

fn media_write_access() -> Result<(), String> {
    if review_launch().is_some() {
        Err(
            "This window is for review only; reopen UMA normally before changing media assets"
                .into(),
        )
    } else {
        Ok(())
    }
}
#[tauri::command]
async fn media_overview(library: PathBuf) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || uma_core::media::overview(&library).map_err(error))
        .await
        .map_err(error)?
}
#[tauri::command]
async fn media_search(query: String, modality: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::search(&query, &modality).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn media_output(library: PathBuf, job: String, index: usize) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::output(&library, &job, index).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn media_profiles() -> Vec<uma_core::media::apps::Profile> {
    uma_core::media::apps::profiles()
}
#[tauri::command]
fn media_update_asset(
    library: PathBuf,
    id: String,
    identity: uma_core::media::Identity,
) -> Result<Bundle, String> {
    media_write_access()?;
    uma_core::media::update_identity(&library, &id, identity).map_err(error)
}
#[tauri::command]
fn media_save_setup(
    library: PathBuf,
    setup: uma_core::media::Setup,
) -> Result<uma_core::media::Setup, String> {
    media_write_access()?;
    uma_core::media::save_setup(&library, setup).map_err(error)
}
#[tauri::command]
async fn media_estimate(
    library: PathBuf,
    setup: uma_core::media::Setup,
    parameters: uma_core::media::jobs::Parameters,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut value = uma_core::media::jobs::estimate(
            &setup,
            &uma_core::catalog(&library).map_err(error)?.models,
            &parameters,
        )
        .map_err(error)?;
        value["hardware"] = serde_json::to_value(uma_core::hardware::detect()).map_err(error)?;
        Ok(value)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn media_share_preview(
    library: PathBuf,
    asset: String,
    app: String,
    destination: PathBuf,
) -> Result<serde_json::Value, String> {
    media_write_access()?;
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::apps::share_preview(&library, &asset, &app, &destination).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
fn media_validate(
    library: PathBuf,
    setup_id: String,
    app: String,
    version: String,
    evidence: String,
) -> Result<uma_core::media::jobs::Record, String> {
    media_write_access()?;
    uma_core::media::jobs::record_validation(&library, &setup_id, &app, &version, &evidence)
        .map_err(error)
}
#[tauri::command]
async fn media_generate(
    library: PathBuf,
    request: uma_core::media::jobs::Request,
    task: State<'_, MediaTask>,
) -> Result<uma_core::media::jobs::Record, String> {
    media_write_access()?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("A media operation is already running".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::jobs::generate(&library, request, &cancel).map_err(error)
    })
    .await
    .map_err(error);
    *task.0.lock().map_err(error)? = None;
    result?
}
#[tauri::command]
async fn media_export(
    library: PathBuf,
    setup_id: String,
    destination: PathBuf,
) -> Result<PathBuf, String> {
    media_write_access()?;
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::export_setup(&library, &setup_id, &destination).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn media_derive(
    library: PathBuf,
    setup_id: String,
    recipe: String,
    executable: PathBuf,
    task: State<'_, MediaTask>,
) -> Result<uma_core::media::jobs::Record, String> {
    media_write_access()?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("A media operation is already running".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::jobs::derive(&library, &setup_id, &recipe, &executable, &cancel)
            .map_err(error)
    })
    .await
    .map_err(error);
    *task.0.lock().map_err(error)? = None;
    result?
}
#[tauri::command]
async fn media_discard_work(
    library: PathBuf,
    id: String,
    task: State<'_, MediaTask>,
) -> Result<(), String> {
    media_write_access()?;
    if task.0.lock().map_err(error)?.is_some() {
        return Err("Wait for the current media operation to finish".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::jobs::discard_work(&library, &id).map_err(error)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
async fn media_setup_runtime(
    library: PathBuf,
    python: PathBuf,
    task: State<'_, MediaTask>,
) -> Result<serde_json::Value, String> {
    media_write_access()?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = task.0.lock().map_err(error)?;
        if active.is_some() {
            return Err("A media operation is already running".into());
        }
        *active = Some(cancel.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        uma_core::media::jobs::setup_runtime(&library, &python, &cancel).map_err(error)
    })
    .await
    .map_err(error);
    *task.0.lock().map_err(error)? = None;
    result?
}
#[tauri::command]
fn media_cancel(task: State<'_, MediaTask>) -> Result<(), String> {
    if let Some(c) = task.0.lock().map_err(error)?.as_ref() {
        c.store(true, Ordering::Relaxed);
    }
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(Jobs(Mutex::new(())))
        .manage(BenchmarkTask(Mutex::new(None)))
        .manage(OptimizationTask(Mutex::new(None)))
        .manage(PlaygroundTask(Mutex::new(None), AtomicBool::new(false)))
        .manage(Remote(Mutex::new(None)))
        .manage(MediaTask(Mutex::new(None)))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            media_discard_work,
            media_setup_runtime,
            media_export,
            media_derive,
            media_search,
            media_output,
            media_overview,
            media_profiles,
            media_update_asset,
            media_save_setup,
            media_estimate,
            media_share_preview,
            media_validate,
            media_generate,
            media_cancel,
            scan_models,
            detect_engines,
            optimization_launch_review,
            optimization_command,
            optimization_stop,
            unsloth_command,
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
            benchmark_runtime_paths,
            benchmark_history,
            run_benchmark,
            cancel_benchmark,
            playground_runtime_paths,
            playground_generate,
            playground_stop,
            hf_list,
            hf_search,
            hf_compare,
            detect_hardware,
            model_memory_preview,
            hf_download,
            hf_download_jobs,
            hf_retry_download,
            hf_selection
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start desktop application")
        .run(|app, event| {
            use tauri::Manager;
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                let task = app.state::<PlaygroundTask>();
                let active = task.0.lock().ok().and_then(|active| active.clone());
                let optimization = app
                    .state::<OptimizationTask>()
                    .0
                    .lock()
                    .ok()
                    .and_then(|active| active.clone());
                if active.is_some() || optimization.is_some() {
                    api.prevent_exit();
                    for cancel in active.into_iter().chain(optimization) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    if !task.1.swap(true, Ordering::Relaxed) {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            while app
                                .state::<PlaygroundTask>()
                                .0
                                .lock()
                                .is_ok_and(|active| active.is_some())
                                || app
                                    .state::<OptimizationTask>()
                                    .0
                                    .lock()
                                    .is_ok_and(|active| active.is_some())
                            {
                                std::thread::sleep(std::time::Duration::from_millis(50));
                            }
                            app.exit(code.unwrap_or(0));
                        });
                    }
                }
            }
        });
}
