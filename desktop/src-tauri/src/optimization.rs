//! Persisted, reviewable model optimization plans. Discovery and edits never mutate model files.
use crate::*;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
#[path = "optimization/conversion.rs"]
mod conversion;
#[path = "optimization/discovery.rs"]
pub mod discovery;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Tools {
    pub python: Option<PathBuf>,
    pub converter: Option<PathBuf>,
    pub quantizer: Option<PathBuf>,
    pub ollama: Option<PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    pub key: String,
    pub copies: Vec<guided::ModelCopy>,
    pub central: Option<Bundle>,
    pub multimodal: bool,
    pub floating_point: bool,
    pub architecture: String,
}
impl Model {
    fn bundle(&self) -> &Bundle {
        self.central.as_ref().unwrap_or(&self.copies[0].model)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Adapter {
    pub id: String,
    pub root: PathBuf,
    pub files: Vec<Artifact>,
    pub base_reference: String,
    pub base_revision: Option<String>,
    pub method: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub recipe: String,
    #[serde(default)]
    pub base_key: String,
    #[serde(default)]
    pub base_provenance: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetiredFile {
    pub source: PathBuf,
    pub backup: PathBuf,
    pub hash: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub reason: String,
    pub model_key: String,
    pub target_app: Option<String>,
    #[serde(default)]
    pub source_action: Option<String>,
    pub depends_on: Vec<String>,
    pub selected: bool,
    pub settings: Settings,
    pub state: String,
    pub blocked_reason: Option<String>,
    pub error: Option<String>,
    pub job_id: Option<String>,
    pub attachment_id: Option<String>,
    pub output: Option<Bundle>,
    pub verified_apps: BTreeSet<String>,
    pub log: Option<PathBuf>,
    #[serde(default)]
    pub cleanup_complete: bool,
    #[serde(default)]
    pub retired_files: Vec<RetiredFile>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Estimates {
    pub staging_bytes: u64,
    pub recoverable_after_cleanup: u64,
    pub derived_bytes_estimate: u64,
    #[serde(default)]
    pub native_copy_bytes_estimate: u64,
    pub conversion_working_bytes_estimate: u64,
    pub available_bytes: Option<u64>,
    #[serde(default)]
    pub estimated_net_recovery: i64,
    pub note: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub library: PathBuf,
    pub revision: u64,
    pub created: u64,
    pub state: String,
    pub apps: Vec<discovery::App>,
    pub folders: Vec<guided::ScanFolder>,
    pub models: Vec<Model>,
    pub adapters: Vec<Adapter>,
    pub actions: Vec<Action>,
    pub warnings: Vec<String>,
    pub tools: Tools,
    pub estimates: Estimates,
    pub ram_bytes: Option<u64>,
}
#[derive(Debug, Deserialize)]
pub struct Edit {
    pub id: String,
    pub selected: bool,
    pub settings: Settings,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Discover,
    Scan {
        folders: Vec<guided::ScanFolder>,
    },
    List,
    Get {
        id: String,
    },
    Details {
        id: String,
        action_id: String,
    },
    DiscardStaging {
        id: String,
        action_id: String,
    },
    Edit {
        id: String,
        revision: u64,
        edits: Vec<Edit>,
        tools: Tools,
    },
    Execute {
        id: String,
        revision: u64,
        apps_closed: bool,
    },
    Verify {
        id: String,
        action_id: String,
        apps: Vec<String>,
        modality_tested: bool,
    },
    Cleanup {
        id: String,
        action_id: String,
    },
    Rollback {
        id: String,
        action_id: String,
    },
}

fn connection(root: &Path) -> Result<Connection> {
    let db = crate::db(root)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS optimization_plans(id TEXT PRIMARY KEY, data TEXT NOT NULL)",
    )?;
    Ok(db)
}
fn save(plan: &mut Plan) -> Result<()> {
    plan.revision += 1;
    connection(&plan.library)?.execute("INSERT INTO optimization_plans(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![plan.id, serde_json::to_string(plan)?])?;
    Ok(())
}
pub fn load(library: &Path, id: &str) -> Result<Plan> {
    uuid::Uuid::parse_str(id)?;
    let root = root_existing(library)?;
    let data: String = connection(&root)?.query_row(
        "SELECT data FROM optimization_plans WHERE id=?1",
        [id],
        |r| r.get(0),
    )?;
    let plan: Plan = serde_json::from_str(&data)?;
    if plan.library != root || plan.id != id {
        return fail("Plan belongs to another library");
    }
    Ok(plan)
}
pub fn list(library: &Path) -> Result<Vec<Value>> {
    let root = root_existing(library)?;
    let db = connection(&root)?;
    let mut stmt = db.prepare("SELECT data FROM optimization_plans ORDER BY rowid DESC")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| { let p: Plan = serde_json::from_str(&r?)?; Ok(json!({"id":p.id,"created":p.created,"state":p.state,"actions":p.actions.len(),"revision":p.revision})) }).collect()
}
fn key(model: &Bundle) -> String {
    if model.format != Format::Gguf && model.media.is_none() {
        return model.id.clone();
    }
    let mut hashes: Vec<_> = model.files.iter().map(|f| f.hash.as_str()).collect();
    hashes.sort();
    hex::encode(Sha256::digest(hashes.join(":")))
}
fn new_action(kind: &str, title: String, reason: &str, model_key: &str, selected: bool) -> Action {
    Action {
        id: uuid::Uuid::new_v4().to_string(),
        kind: kind.into(),
        title,
        reason: reason.into(),
        model_key: model_key.into(),
        target_app: None,
        source_action: None,
        depends_on: vec![],
        selected,
        settings: Settings::default(),
        state: "pending".into(),
        blocked_reason: None,
        error: None,
        job_id: None,
        attachment_id: None,
        output: None,
        verified_apps: BTreeSet::new(),
        log: None,
        cleanup_complete: false,
        retired_files: vec![],
    }
}
fn inspect_adapter(path: &Path, boundary: &Path) -> Result<Adapter> {
    let config: Value = serde_json::from_slice(&fs::read(path.join("adapter_config.json"))?)?;
    let mut files = Vec::new();
    for entry in WalkDir::new(path).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        let relative = entry.path().strip_prefix(path)?;
        // Preserve only completed adapter inputs; never execute pickle or copy optimizer state.
        let name = model_name(entry.path());
        let adapter_file = name.starts_with("adapter_")
            && (name.ends_with(".json") || name.ends_with(".safetensors"));
        let metadata = [
            "tokenizer",
            "special_tokens",
            "processor",
            "preprocessor",
            "chat_template",
            "vocab",
            "merges",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
            && matches!(
                entry.path().extension().and_then(|s| s.to_str()),
                Some("json" | "model" | "txt" | "jinja" | "tiktoken" | "vocab")
            );
        if !adapter_file && !metadata {
            continue;
        }
        path_inside(entry.path(), boundary)?;
        let (hash, bytes) = hash_file(entry.path())?;
        files.push(Artifact {
            path: relative.into(),
            hash,
            bytes,
            format: Format::SafeTensors,
        });
    }
    if !files
        .iter()
        .any(|f| f.path.extension().is_some_and(|e| e == "safetensors"))
    {
        return fail("Adapter has no completed SafeTensors weights");
    }
    let id = hex::encode(Sha256::digest(serde_json::to_vec(&files)?));
    Ok(Adapter {
        id,
        root: path.canonicalize()?,
        files,
        base_reference: config["base_model_name_or_path"]
            .as_str()
            .unwrap_or("")
            .into(),
        base_revision: config["revision"].as_str().map(str::to_owned),
        method: config["peft_type"].as_str().unwrap_or("unknown").into(),
    })
}

pub fn scan_plan(library: &Path, folders: Vec<guided::ScanFolder>) -> Result<Plan> {
    crate::progress::phase("Checking installed apps and device capabilities");
    let ram_bytes = crate::hardware::detect().ram_bytes;
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let mut groups = BTreeMap::<String, Model>::new();
    let mut adapters = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut roots = BTreeMap::<PathBuf, BTreeSet<String>>::new();
    for folder in &folders {
        match root_existing(&folder.path) {
            Ok(path) if !path.starts_with(&root) => {
                roots.entry(path).or_default().insert(folder.app.clone());
            }
            Ok(_) => warnings.push(
                "Central library is inventoried through its catalog, not rescanned as a source"
                    .into(),
            ),
            Err(e) => warnings.push(format!("{}: {e}", folder.path.display())),
        }
    }
    for (index, (folder, apps)) in roots.iter().enumerate() {
        crate::progress::report(
            "scanning",
            format!(
                "Scanning folder {} of {} · {}",
                index + 1,
                roots.len(),
                folder.display()
            ),
            Some(index as u64),
            Some(roots.len() as u64),
            "folders",
        );
        let scan = scan_excluding(folder, Some(&root))?;
        warnings.extend(scan.warnings);
        for model in scan.models {
            let k = key(&model);
            let entry = groups.entry(k.clone()).or_insert_with(|| {
                let (floating_point, multimodal, architecture) = conversion::properties(&model);
                Model {
                    key: k,
                    copies: vec![],
                    central: None,
                    multimodal,
                    floating_point,
                    architecture,
                }
            });
            let same_paths = |copy: &&mut guided::ModelCopy| {
                copy.model.root == model.root
                    && copy
                        .model
                        .files
                        .iter()
                        .map(|f| &f.path)
                        .eq(model.files.iter().map(|f| &f.path))
            };
            if let Some(copy) = entry.copies.iter_mut().find(same_paths) {
                copy.apps.extend(apps.iter().cloned());
                copy.apps.sort();
                copy.apps.dedup();
            } else {
                let local = model.files.iter().all(|f| {
                    guided::same_volume(&model.root.join(&f.path), &root).unwrap_or(false)
                });
                entry.copies.push(guided::ModelCopy {
                    model,
                    apps: apps.iter().cloned().collect(),
                    on_library_volume: local,
                });
            }
        }
        for entry in WalkDir::new(folder)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                !e.path().starts_with(&root)
                    && (e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
            })
        {
            match entry {
                Ok(e) if e.file_name() == "adapter_config.json" => {
                    let path = e.path().parent().unwrap();
                    match inspect_adapter(path, folder) {
                        Ok(a) => {
                            adapters.insert((a.root.clone(), a.id.clone()), a);
                        }
                        Err(e) => warnings.push(format!("{}: {e}", path.display())),
                    }
                }
                Err(e) => warnings.push(e.to_string()),
                _ => {}
            }
        }
    }
    for model in catalog(&root)?.models {
        let k = key(&model);
        let (floating_point, multimodal, architecture) = conversion::properties(&model);
        groups
            .entry(k.clone())
            .or_insert(Model {
                key: k,
                copies: vec![],
                central: None,
                multimodal,
                floating_point,
                architecture,
            })
            .central = Some(model);
    }
    let apps = discovery::discover();
    let mut actions = Vec::new();
    for profile in ["gguf", "merge", "mlx", "mlx_vlm"] {
        let mut action = new_action("setup", format!("Set up isolated {profile} tools"), "Optional download and setup, outside app environments. Network, Git/CMake or Python wheels may be required; several GB may be downloaded. Exact resolved versions are recorded.", "", false);
        action.settings.recipe = profile.into();
        actions.push(action);
    }
    for model in groups.values() {
        let bundle = model.bundle();
        let central = if !model.copies.is_empty() {
            let mut action = new_action("centralize", format!("{}: {}", if model.copies.len()>1 {"Consolidate copies"} else {"Centralize"},bundle.name), "Stage verified central files and preserve existing app paths with references. Recovery backups stay until explicitly cleaned up.",&model.key,true);
            action.settings.destination = format!("models/{}", central_model_label(model));
            let id = action.id.clone();
            actions.push(action);
            Some(id)
        } else {
            None
        };
        if crate::media::is_media(bundle) {
            continue;
        }
        let mut convert=new_action("convert",format!("Create optimized variant: {}",bundle.name),"Optional derived variant for selected apps and hardware. Original weights are retained; conversion needs additional working space.",&model.key,false);
        convert.settings.recipe = if ram_bytes.is_some_and(|ram| bundle.bytes < ram / 3) {
            "gguf_q8_0"
        } else if ram_bytes.is_some_and(|ram| bundle.bytes < ram * 2 / 3) {
            "gguf_q5_k_m"
        } else {
            "gguf_q4_k_m"
        }
        .into();
        convert.settings.destination = format!("models/derived-{}", convert.id);
        // Conversion reads the recorded original snapshot, independently of centralization.
        let converted_id = convert.id.clone();
        actions.push(convert);
        let mut retire=new_action("retire",format!("Retire standalone source: {}",bundle.name),"Optional source removal after verifying the derived variant in every affected app. Original files are moved to recoverable backups first. Shared files, app caches, training state, and cataloged sources cannot be retired by this action.",&model.key,false);
        retire.source_action = Some(converted_id.clone());
        retire.depends_on.push(converted_id.clone());
        actions.push(retire);
        for app in &apps {
            {
                let mut registration=new_action("register",format!("Share derived {} with {}",bundle.name,app.name),"Optional app integration for the new variant. Complete conversion first, then verify loading in this app.",&model.key,false);
                registration.target_app = Some(app.id.clone());
                registration.source_action = Some(converted_id.clone());
                registration.depends_on.push(converted_id.clone());
                registration.settings.destination = app
                    .folders
                    .iter()
                    .find(|f| f.exists)
                    .map(|f| f.path.to_string_lossy().into())
                    .unwrap_or_default();
                actions.push(registration);
            }
        }
        for app in &apps {
            let normalized = |value: &str| {
                value
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_lowercase()
            };
            let already = model.copies.iter().any(|c| {
                c.apps.iter().any(|a| {
                    normalized(a).contains(&normalized(&app.name))
                        || normalized(a).contains(&normalized(&app.id))
                })
            });
            let suggested = !already
                && app.installed
                && can_share(&bundle.format, model.multimodal, &app.id)
                && (app.id != "lmstudio" || app.folders.iter().any(|f| f.exists))
                && (app.id != "ollama" || app.executable.is_some());
            let mut register=new_action("register",format!("Make {} available to {}",bundle.name,app.name),"Reuse these existing weights in another app through an app-specific reference, local model path, or native import. No conversion is required. Verify inference in the target app; native imports may consume additional storage.",&model.key,suggested);
            register.target_app = Some(app.id.clone());
            if let Some(id) = &central {
                register.depends_on.push(id.clone());
            }
            register.settings.destination = app
                .folders
                .iter()
                .find(|f| f.exists)
                .map(|f| f.path.to_string_lossy().into())
                .unwrap_or_default();
            actions.push(register);
        }
    }
    for adapter in adapters.values() {
        let mut action=new_action("merge",format!("Merge adapter: {}",model_name(&adapter.root)),"Create a standalone inference checkpoint from the original compatible base and adapter. Training archives and original files are retained.",&adapter.id,false);
        action.settings.recipe = "merge".into();
        action.settings.destination = format!("models/merged-{}", action.id);
        let merge_id = action.id.clone();
        actions.push(action);
        let mut derived=new_action("convert",format!("Convert merged {}",model_name(&adapter.root)),"Optional conversion of the standalone merge result; the original base and adapter remain unchanged.",&adapter.id,false);
        derived.source_action = Some(merge_id.clone());
        derived.depends_on.push(merge_id);
        derived.settings.recipe = "gguf_q4_k_m".into();
        derived.settings.destination = format!("models/derived-{}", derived.id);
        let derived_id = derived.id.clone();
        actions.push(derived);
        for app in &apps {
            let mut registration = new_action(
                "register",
                format!("Share merged variant with {}", app.name),
                "Register the derived merged output in this application after conversion.",
                &adapter.id,
                false,
            );
            registration.source_action = Some(derived_id.clone());
            registration.depends_on.push(derived_id.clone());
            registration.target_app = Some(app.id.clone());
            registration.settings.destination = app
                .folders
                .iter()
                .find(|f| f.exists)
                .map(|f| f.path.to_string_lossy().into())
                .unwrap_or_default();
            actions.push(registration);
        }
    }
    let mut plan = Plan {
        id: uuid::Uuid::new_v4().to_string(),
        library: root,
        revision: 0,
        created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        state: "draft".into(),
        apps,
        folders,
        models: groups.into_values().collect(),
        adapters: adapters.into_values().collect(),
        actions,
        warnings,
        tools: Tools {
            python: crate::benchmark::runtime_paths().python,
            converter: std::env::var_os("UMA_GGUF_CONVERTER").map(PathBuf::from),
            quantizer: crate::benchmark::find_executable(&["llama-quantize"]),
            ollama: crate::benchmark::find_executable(&["ollama"]),
        },
        estimates: Estimates::default(),
        ram_bytes,
    };
    recalculate(&mut plan)?;
    // Unsupported registrations remain visible for review, never preselected.
    for action in &mut plan.actions {
        if action.kind == "register" && action.blocked_reason.is_some() {
            action.selected = false;
        }
    }
    select_reference_batch(&mut plan, 0);
    recalculate(&mut plan)?;
    save(&mut plan)?;
    Ok(plan)
}

/// Conservative batches: duplicates first, reference sharing next, no native imports.
/// Selection only; the caller must recalculate and persist the edited draft.
pub fn select_reference_batch(plan: &mut Plan, index: usize) {
    let already = |model: &Model, app: &discovery::App| {
        let normalize = |s: &str| {
            s.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_lowercase()
        };
        model.copies.iter().any(|c| {
            c.apps.iter().any(|name| {
                normalize(name).contains(&normalize(&app.id))
                    || normalize(name).contains(&normalize(&app.name))
            })
        })
    };
    let reference = |a: &Action, m: &Model| {
        a.kind == "register"
            && a.source_action.is_none()
            && a.target_app.as_deref() != Some("ollama")
            && a.blocked_reason.is_none()
            && plan.apps.iter().any(|app| {
                Some(&app.id) == a.target_app.as_ref() && app.installed && !already(m, app)
            })
    };
    let mut eligible: Vec<_> = plan
        .models
        .iter()
        .filter(|m| {
            m.copies.len() > 1
                || plan
                    .actions
                    .iter()
                    .any(|a| a.model_key == m.key && reference(a, m))
        })
        .collect();
    eligible.sort_by(|a, b| {
        (b.copies.len() > 1)
            .cmp(&(a.copies.len() > 1))
            .then_with(|| a.bundle().bytes.cmp(&b.bundle().bytes))
            .then_with(|| a.key.cmp(&b.key))
    });
    let mut batches: Vec<(bool, u64, Vec<String>)> = vec![];
    for m in eligible {
        let bytes = if m.central.is_some() {
            0
        } else {
            m.bundle().bytes
        };
        let duplicates = m.copies.len() > 1;
        if batches.last().is_none_or(|(d, n, _)| {
            *d != duplicates || n.saturating_add(bytes) > 32 * 1024u64.pow(3)
        }) {
            batches.push((duplicates, 0, vec![]));
        }
        let (_, n, keys) = batches.last_mut().unwrap();
        *n = n.saturating_add(bytes);
        keys.push(m.key.clone());
    }
    let keys: &[String] = batches
        .get(index)
        .map(|(_, _, keys)| keys.as_slice())
        .unwrap_or(&[]);
    let selected: Vec<_> = plan
        .actions
        .iter()
        .map(|a| {
            keys.contains(&a.model_key)
                && a.blocked_reason.is_none()
                && (a.kind == "centralize"
                    || plan
                        .models
                        .iter()
                        .any(|m| m.key == a.model_key && reference(a, m)))
        })
        .collect();
    for (a, selected) in plan.actions.iter_mut().zip(selected) {
        if matches!(a.state.as_str(), "pending" | "blocked")
            && a.job_id.is_none()
            && a.output.is_none()
            && a.attachment_id.is_none()
            && a.retired_files.is_empty()
        {
            a.selected = selected;
        }
    }
}

/// Format-level candidate only; actual app-version inference remains mandatory.
fn can_share(format: &Format, multimodal: bool, app: &str) -> bool {
    match app {
        "lmstudio" => {
            *format == Format::Gguf
                || (*format == Format::Mlx
                    && cfg!(all(target_os = "macos", target_arch = "aarch64")))
        }
        "ollama" => *format == Format::Gguf && !multimodal,
        "unsloth" => matches!(format, Format::Gguf | Format::SafeTensors),
        "huggingface" => *format == Format::SafeTensors,
        _ => false,
    }
}

#[cfg(test)]
mod sharing_tests {
    use super::*;

    #[test]
    fn sharing_candidates_include_unique_models_and_respect_formats() {
        // Candidate sharing is independent of duplicate count and source app.
        for target in ["lmstudio", "ollama", "unsloth"] {
            assert!(can_share(&Format::Gguf, false, target));
        }
        assert!(!can_share(&Format::Gguf, true, "ollama"));
        assert!(!can_share(&Format::SafeTensors, false, "lmstudio"));
        assert!(can_share(&Format::SafeTensors, true, "unsloth"));
        assert!(can_share(&Format::SafeTensors, false, "huggingface"));
        assert!(!can_share(&Format::Mlx, false, "unsloth"));
        assert!(!can_share(&Format::Gguf, false, "huggingface"));
        assert!(!can_share(&Format::Gguf, false, "unknown"));
    }
}

fn output_folder(plan: &Plan, action: &Action) -> Result<PathBuf> {
    let relative = Path::new(&action.settings.destination);
    if !safe_relative(relative)
        || !relative.starts_with("models")
        || relative.components().count() < 2
    {
        return fail("Choose a relative folder beneath models/ in the central library");
    }
    let target = plan.library.join(relative);
    for ancestor in target.ancestors().take_while(|p| *p != plan.library) {
        if fs::symlink_metadata(ancestor).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
            return fail("Output folder contains a link or non-directory");
        }
    }
    Ok(target)
}
fn profile(action: &Action, model: Option<&Model>) -> &'static str {
    if action.kind == "merge" {
        "merge"
    } else if action.settings.recipe.starts_with("mlx") {
        if model.is_some_and(|m| m.multimodal) {
            "mlx_vlm"
        } else {
            "mlx"
        }
    } else {
        "gguf"
    }
}
fn managed_cache(path: &Path) -> bool {
    path.ancestors().any(|root| {
        root.join("blobs").is_dir()
            && (root.join("manifests").is_dir() || root.join("snapshots").is_dir())
    })
}
fn recalculate(plan: &mut Plan) -> Result<()> {
    let mut paths = BTreeSet::new();
    let mut objects = BTreeMap::new();
    let mut estimates=Estimates {available_bytes:available_space(&plan.library),note:"Estimates exclude converter download sizes and unknown runtime overhead. Derived sizes and working space are approximate. Savings are available only after explicit cleanup; already shared backing files count once. Reused objects are hash checked during execution.".into(),..Default::default()};
    let setup: HashMap<_, _> = plan
        .actions
        .iter()
        .filter(|a| a.kind == "setup" && a.selected)
        .map(|a| (a.settings.recipe.clone(), a.id.clone()))
        .collect();
    let setup_ids: HashSet<_> = plan
        .actions
        .iter()
        .filter(|a| a.kind == "setup")
        .map(|a| a.id.clone())
        .collect();
    for index in 0..plan.actions.len() {
        let action = &plan.actions[index];
        let model = model_for_action(plan, action);
        let mut reason = None;
        if matches!(action.kind.as_str(), "centralize" | "convert" | "merge") {
            reason = output_folder(plan, action).err().map(|e| e.to_string());
        }
        if action.kind == "convert" {
            if let Some(m) = model {
                if !m.floating_point {
                    reason=Some("Source precision is quantized or unverified. Select a complete full-precision checkpoint; lossy requantization is not offered.".into());
                }
                if !matches!(
                    action.settings.recipe.as_str(),
                    "gguf_q4_k_m" | "gguf_q5_k_m" | "gguf_q8_0" | "gguf_f16" | "mlx_4" | "mlx_8"
                ) {
                    reason = Some("Unsupported conversion recipe".into());
                }
                if action.settings.recipe.starts_with("mlx")
                    && !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64"))
                {
                    reason = Some("MLX conversion requires Apple Silicon".into());
                }
                if m.bundle().format == Format::Gguf
                    && action.source_action.is_none()
                    && action.settings.recipe.starts_with("mlx")
                {
                    reason = Some(
                        "MLX conversion requires a complete full-precision SafeTensors source"
                            .into(),
                    );
                }
            } else {
                reason = Some("Choose the upstream adapter’s original base first".into());
            }
        }
        if action.kind == "merge" {
            let base = plan
                .models
                .iter()
                .find(|m| m.key == action.settings.base_key);
            if base.is_none_or(|m| m.bundle().format != Format::SafeTensors || !m.floating_point) {
                reason = Some("Choose the original complete full-precision base checkpoint".into());
            }
            if action.settings.base_provenance.trim().is_empty() {
                reason=Some("Provide the original base revision or provenance; the current repository main branch is not sufficient".into());
            }
            if let Some(adapter) = plan.adapters.iter().find(|a| a.id == action.model_key) {
                if !matches!(adapter.method.as_str(), "LORA" | "IA3") {
                    reason = Some(format!(
                        "Adapter method {} has no merge recipe",
                        adapter.method
                    ));
                }
                if let Some(revision) = &adapter.base_revision {
                    if !action.settings.base_provenance.contains(revision) {
                        reason = Some(format!(
                            "Base provenance must identify adapter revision {revision}"
                        ));
                    }
                }
            }
        }
        if action.kind == "retire" {
            if model.is_some_and(|m| m.central.is_some()) {
                reason=Some("This original is already cataloged and may have consumers; its shared variant is retained".into());
            }
            if plan
                .actions
                .iter()
                .any(|a| a.kind == "centralize" && a.model_key == action.model_key && a.selected)
            {
                reason=Some("Skip centralizing this full-precision source if you intend to retire it after conversion".into());
            }
            if model.is_some_and(|m| {
                m.copies.iter().any(|c| {
                    managed_cache(&c.model.root)
                        || c.apps.iter().any(|app| {
                            let a = app.to_lowercase();
                            a.contains("ollama") || a.contains("hugging")
                        })
                })
            }) {
                reason=Some("Remove cache-managed models through their owning app to preserve manifests and shared cache references".into());
            }
        }
        if action.kind == "register" {
            if action.target_app.as_deref() == Some("ollama")
                && plan
                    .tools
                    .ollama
                    .as_ref()
                    .is_none_or(|path| !path.is_file())
            {
                reason = Some("Choose the installed Ollama executable before registration".into());
            }
            if action.target_app.as_deref() == Some("lmstudio")
                && !Path::new(&action.settings.destination).is_dir()
            {
                reason =
                    Some("Choose the existing LM Studio models folder before registration".into());
            }
            if action.target_app.as_deref() == Some("ollama") && model.is_some_and(|m| m.multimodal)
            {
                reason=Some("A new multimodal Ollama tag needs a supported projector/encoder import recipe. Keep its existing manifest, or share the complete output with LM Studio or Unsloth.".into());
            }
            let expected = action
                .source_action
                .as_ref()
                .and_then(|id| plan.actions.iter().find(|a| a.id == *id))
                .map(|a| {
                    if a.settings.recipe.starts_with("gguf") {
                        Format::Gguf
                    } else {
                        Format::Mlx
                    }
                })
                .or_else(|| model.map(|m| m.bundle().format.clone()));
            if action.target_app.as_deref() == Some("ollama") && expected != Some(Format::Gguf) {
                reason = Some(
                    "Create a compatible GGUF variant first, then register that output".into(),
                );
            }
            if action.target_app.as_deref() == Some("lmstudio")
                && expected == Some(Format::SafeTensors)
            {
                reason = Some("LM Studio needs a supported GGUF or MLX variant".into());
            }
            if action.target_app.as_deref() == Some("unsloth") && expected == Some(Format::Mlx) {
                reason = Some(
                    "This Unsloth integration needs GGUF or a supported SafeTensors checkpoint"
                        .into(),
                );
            }
            if action.target_app.as_deref() == Some("huggingface")
                && expected != Some(Format::SafeTensors)
            {
                reason = Some("This local pretrained-path integration needs a complete SafeTensors checkpoint".into());
            }
        }
        if action.selected {
            if action.kind == "register" && action.target_app.as_deref() == Some("ollama") {
                estimates.native_copy_bytes_estimate = estimates
                    .native_copy_bytes_estimate
                    .saturating_add(model.map(|m| m.bundle().bytes).unwrap_or(0));
            }
            if action.kind == "retire" && reason.is_none() {
                if let Some(m) = model {
                    for copy in &m.copies {
                        for file in &copy.model.files {
                            if let Ok(path) = copy.model.root.join(&file.path).canonicalize() {
                                paths.insert(path);
                            }
                        }
                    }
                }
            }
            if action.kind == "centralize" {
                if let Some(m) = model {
                    for copy in &m.copies {
                        for file in &copy.model.files {
                            let source = copy.model.root.join(&file.path);
                            if let Ok(source) = source.canonicalize() {
                                if !source.starts_with(&plan.library) {
                                    paths.insert(source);
                                }
                            }
                            // Preview checks allocation/size only. Execution hashes every
                            // reused object before it can replace an original path.
                            let object = plan.library.join("objects").join(&file.hash);
                            if !fs::symlink_metadata(&object).is_ok_and(|m| {
                                m.is_file() && !m.file_type().is_symlink() && m.len() == file.bytes
                            }) {
                                objects
                                    .entry(file.hash.clone())
                                    .and_modify(|v: &mut u64| {
                                        *v = (*v).max(
                                            file.bytes.max(
                                                guided::file_allocation(
                                                    &copy.model.root.join(&file.path),
                                                )
                                                .map(|v| v.0)
                                                .unwrap_or(0),
                                            ),
                                        )
                                    })
                                    .or_insert(
                                        file.bytes.max(
                                            guided::file_allocation(
                                                &copy.model.root.join(&file.path),
                                            )
                                            .map(|v| v.0)
                                            .unwrap_or(0),
                                        ),
                                    );
                            }
                        }
                    }
                }
            }
            if matches!(action.kind.as_str(), "convert" | "merge") {
                let bytes = if action.kind == "merge" {
                    plan.models
                        .iter()
                        .find(|m| m.key == action.settings.base_key)
                        .map(|m| m.bundle().bytes)
                        .unwrap_or(0)
                } else {
                    model.map(|m| m.bundle().bytes).unwrap_or(0)
                };
                let percentage = if action.kind == "merge" {
                    100
                } else {
                    match action.settings.recipe.as_str() {
                        "gguf_q4_k_m" | "mlx_4" => 35,
                        "gguf_q5_k_m" => 45,
                        "gguf_q8_0" | "mlx_8" => 65,
                        _ => 100,
                    }
                };
                estimates.derived_bytes_estimate = estimates
                    .derived_bytes_estimate
                    .saturating_add(bytes.saturating_mul(percentage) / 100);
                estimates.conversion_working_bytes_estimate = estimates
                    .conversion_working_bytes_estimate
                    .max(bytes.saturating_mul(4));
            }
        }
        let prof = profile(action, model);
        let action = &mut plan.actions[index];
        action.depends_on.retain(|id| !setup_ids.contains(id));
        if matches!(action.kind.as_str(), "convert" | "merge") {
            if let Some(id) = setup.get(prof) {
                action.depends_on.push(id.clone());
            }
        }
        action.blocked_reason = reason;
    }
    estimates.staging_bytes = objects.values().sum();
    estimates.recoverable_after_cleanup =
        guided::estimate_release(&paths).saturating_sub(estimates.staging_bytes);
    estimates.estimated_net_recovery = (estimates.recoverable_after_cleanup.min(i64::MAX as u64)
        as i64)
        .saturating_sub(estimates.derived_bytes_estimate.min(i64::MAX as u64) as i64)
        .saturating_sub(estimates.native_copy_bytes_estimate.min(i64::MAX as u64) as i64);
    plan.estimates = estimates;
    Ok(())
}

pub fn edit(
    library: &Path,
    id: &str,
    revision: u64,
    edits: Vec<Edit>,
    tools: Tools,
) -> Result<Plan> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let mut plan = load(&root, id)?;
    if plan.revision != revision {
        return fail("Plan changed; reload before saving edits");
    }
    if plan.state == "running" {
        return fail("Pause execution before editing the plan");
    }
    for edit in edits {
        let action = plan
            .actions
            .iter_mut()
            .find(|a| a.id == edit.id)
            .ok_or("Unknown action")?;
        if !matches!(
            action.state.as_str(),
            "pending" | "blocked" | "failed" | "interrupted"
        ) {
            return fail("Only unstarted actions can be edited; roll back started actions first");
        }
        if action.job_id.is_some()
            || action.output.is_some()
            || action.attachment_id.is_some()
            || !action.retired_files.is_empty()
        {
            return fail(
                "An action already has staged results; resume or roll it back before editing",
            );
        }
        action.selected = edit.selected;
        action.settings = edit.settings;
        action.error = None;
        action.state = "pending".into();
    }
    plan.tools = tools;
    recalculate(&mut plan)?;
    plan.state = "draft".into();
    save(&mut plan)?;
    Ok(plan)
}

pub fn dispatch(library: &Path, request: Request, cancel: &AtomicBool) -> Result<Value> {
    match request {
        Request::Discover => Ok(
            json!({"apps":discovery::discover(),"tools":Tools {python:crate::benchmark::runtime_paths().python,quantizer:crate::benchmark::find_executable(&["llama-quantize"]),ollama:crate::benchmark::find_executable(&["ollama"]),..Default::default()}}),
        ),
        Request::Scan { folders } => Ok(serde_json::to_value(scan_plan(library, folders)?)?),
        Request::List => Ok(serde_json::to_value(list(library)?)?),
        Request::Get { id } => Ok(serde_json::to_value(get(library, &id)?)?),
        Request::Details { id, action_id } => {
            let plan = load(library, &id)?;
            let index = action_index(&plan, &action_id)?;
            let action = &plan.actions[index];
            let work = working_dir(&plan, action)?;
            let log = conversion::read_log(&work.join("run.log"));
            let provenance = fs::read(work.join("provenance.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            Ok(json!({"log":log,"provenance":provenance}))
        }
        Request::DiscardStaging { id, action_id } => {
            let _lease = execution_lock(&root_existing(library)?)?;
            let mut plan = load(library, &id)?;
            let index = action_index(&plan, &action_id)?;
            let action = plan.actions[index].clone();
            if !matches!(action.kind.as_str(), "convert" | "merge")
                || !matches!(
                    action.state.as_str(),
                    "failed" | "interrupted" | "rolled_back"
                )
            {
                return fail("Only interrupted or failed conversion staging can be discarded");
            }
            conversion::discard_staging(&plan, &action)?;
            plan.actions[index].error=Some("Incomplete conversion working files discarded. Original and published model files are retained.".into());
            save(&mut plan)?;
            Ok(serde_json::to_value(plan)?)
        }
        Request::Edit {
            id,
            revision,
            edits,
            tools,
        } => Ok(serde_json::to_value(edit(
            library, &id, revision, edits, tools,
        )?)?),
        Request::Execute {
            id,
            revision,
            apps_closed,
        } => Ok(serde_json::to_value(execute(
            library,
            &id,
            revision,
            apps_closed,
            cancel,
        )?)?),
        Request::Verify {
            id,
            action_id,
            apps,
            modality_tested,
        } => Ok(serde_json::to_value(verify_action(
            library,
            &id,
            &action_id,
            apps,
            modality_tested,
        )?)?),
        Request::Cleanup { id, action_id } => Ok(serde_json::to_value(finish_action(
            library, &id, &action_id, false,
        )?)?),
        Request::Rollback { id, action_id } => Ok(serde_json::to_value(finish_action(
            library, &id, &action_id, true,
        )?)?),
    }
}

/// Recover an abandoned run only when no process holds the execution lease.
pub fn get(library: &Path, id: &str) -> Result<Plan> {
    let mut plan = load(library, id)?;
    if plan.state == "running" {
        if let Ok(_lease) = execution_lock(&plan.library) {
            for action in &mut plan.actions {
                if action.state == "running" {
                    action.state = "interrupted".into();
                    action.error=Some("Previous execution ended before completion. Resume to recover the recorded action.".into());
                }
            }
            plan.state = "paused".into();
            save(&mut plan)?;
        }
    }
    Ok(plan)
}
fn settled_state(plan: &Plan) -> String {
    let selected = plan
        .actions
        .iter()
        .filter(|a| a.selected)
        .collect::<Vec<_>>();
    if selected
        .iter()
        .any(|a| matches!(a.state.as_str(), "failed" | "blocked" | "interrupted"))
    {
        "needs_attention"
    } else if selected.iter().any(|a| a.state == "awaiting_setup") {
        "awaiting_setup"
    } else if selected.iter().any(|a| a.state == "awaiting_verification") {
        "awaiting_verification"
    } else if !selected.is_empty()
        && selected
            .iter()
            .all(|a| matches!(a.state.as_str(), "complete" | "rolled_back"))
    {
        "complete"
    } else {
        "draft"
    }
    .into()
}
fn execution_lock(root: &Path) -> Result<File> {
    let path = root.join(".uma-optimization.lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("Unsafe execution lock");
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock()
        .map_err(|_| "Another optimization plan is running")?;
    Ok(file)
}
fn working_dir(plan: &Plan, action: &Action) -> Result<PathBuf> {
    uuid::Uuid::parse_str(&plan.id)?;
    uuid::Uuid::parse_str(&action.id)?;
    safe_store_dir(
        &plan.library,
        &PathBuf::from("optimization-work")
            .join(&plan.id)
            .join(&action.id),
    )
}
fn validate_bundle(model: &Bundle) -> Result<()> {
    let boundary = model
        .source_boundary
        .as_deref()
        .unwrap_or(&model.root)
        .canonicalize()?;
    for file in &model.files {
        if !safe_relative(&file.path) {
            return fail("Unsafe model file path");
        }
        let path = path_inside(&model.root.join(&file.path), &boundary)?;
        if hash_file(&path)? != (file.hash.clone(), file.bytes) {
            return fail("Source changed since the scan; create a new plan");
        }
    }
    Ok(())
}
fn model_for_action<'a>(plan: &'a Plan, action: &Action) -> Option<&'a Model> {
    if let Some(model) = plan.models.iter().find(|m| m.key == action.model_key) {
        return Some(model);
    }
    let merge = if action.kind == "merge" {
        Some(action)
    } else {
        action
            .source_action
            .as_ref()
            .and_then(|id| plan.actions.iter().find(|a| a.id == *id))
    };
    if let Some(merge) = merge {
        if merge.kind == "merge" {
            return plan
                .models
                .iter()
                .find(|m| m.key == merge.settings.base_key);
        }
        if let Some(id) = &merge.source_action {
            if let Some(source) = plan.actions.iter().find(|a| a.id == *id) {
                return plan
                    .models
                    .iter()
                    .find(|m| m.key == source.settings.base_key);
            }
        }
    }
    None
}
fn resolved_model(plan: &Plan, action: &Action) -> Result<Bundle> {
    if let Some(source) = &action.source_action {
        return plan
            .actions
            .iter()
            .find(|a| a.id == *source)
            .and_then(|a| a.output.clone())
            .ok_or_else(|| "Complete the source conversion or merge first".into());
    }
    // Derived registrations depend on the conversion action; regular ones use centralization.
    for dependency in action.depends_on.iter().rev() {
        if let Some(output) = plan
            .actions
            .iter()
            .find(|a| a.id == *dependency)
            .and_then(|a| a.output.clone())
        {
            return Ok(output);
        }
    }
    Ok(plan
        .models
        .iter()
        .find(|m| m.key == action.model_key)
        .ok_or("Recorded model is missing")?
        .bundle()
        .clone())
}
fn action_index(plan: &Plan, id: &str) -> Result<usize> {
    plan.actions
        .iter()
        .position(|a| a.id == id)
        .ok_or_else(|| "Action not found".into())
}
fn update_action(plan: &mut Plan, index: usize, state: &str) -> Result<()> {
    plan.actions[index].state = state.into();
    if plan.state != "running" {
        plan.state = settled_state(plan);
    }
    save(plan)
}

pub fn execute(
    library: &Path,
    id: &str,
    revision: u64,
    apps_closed: bool,
    cancel: &AtomicBool,
) -> Result<Plan> {
    let root = root_existing(library)?;
    let _execution = execution_lock(&root)?;
    let mut plan = load(&root, id)?;
    if plan.revision != revision {
        return fail("Plan changed; reload and review it before execution");
    }
    if !apps_closed {
        return fail("Confirm affected model files are idle and apps have unloaded the models before execution");
    }
    recalculate(&mut plan)?;
    plan.state = "running".into();
    save(&mut plan)?;
    for index in 0..plan.actions.len() {
        if cancel.load(Ordering::Relaxed) {
            plan.state = "paused".into();
            save(&mut plan)?;
            return Ok(plan);
        }
        let action = plan.actions[index].clone();
        if !action.selected
            || matches!(
                action.state.as_str(),
                "awaiting_verification" | "awaiting_setup" | "complete" | "rolled_back"
            )
        {
            continue;
        }
        let blocked = action.blocked_reason.clone().or_else(|| {
            action.depends_on.iter().find_map(|id| {
                let dependency = plan.actions.iter().find(|a| a.id == *id)?;
                (!dependency.selected
                    || !matches!(
                        dependency.state.as_str(),
                        "awaiting_verification" | "complete"
                    ))
                .then(|| format!("Prerequisite is not ready: {}", dependency.title))
            })
        });
        if let Some(reason) = blocked {
            plan.actions[index].error = Some(reason);
            update_action(&mut plan, index, "blocked")?;
            continue;
        }
        plan.actions[index].error = None;
        let _progress_action = crate::progress::action(&action.id);
        crate::progress::phase(action.title.clone());
        update_action(&mut plan, index, "running")?;
        let result = execute_action(&mut plan, index, cancel);
        if let Err(error) = result {
            plan.actions[index].error = Some(error.to_string());
            update_action(
                &mut plan,
                index,
                if cancel.load(Ordering::Relaxed) {
                    "interrupted"
                } else {
                    "failed"
                },
            )?;
        }
    }
    plan.state = if cancel.load(Ordering::Relaxed) {
        "paused".into()
    } else {
        settled_state(&plan)
    };
    save(&mut plan)?;
    Ok(plan)
}
fn execute_action(plan: &mut Plan, index: usize, cancel: &AtomicBool) -> Result<()> {
    let action = plan.actions[index].clone();
    match action.kind.as_str() {
        "centralize" => {
            let model = plan
                .models
                .iter()
                .find(|m| m.key == action.model_key)
                .ok_or("Model missing")?
                .clone();
            if action.job_id.is_none() {
                let root = root_existing(&plan.library)?;
                let _guard = lock_library(&root)?;
                let mut copies = model.copies;
                for copy in &mut copies {
                    copy.model = recheck_model(&root, &copy.model)?;
                }
                let first = copies.first().ok_or("No source copies")?.model.clone();
                let mut job = plan_migration(&root, first, copies)?;
                let destination = output_folder(plan, &action)?;
                for entry in &mut job.entries {
                    let relative = entry
                        .destination
                        .strip_prefix(root.join("models").join(&job.model.id))?;
                    let mut relative = relative.to_owned();
                    if job.model.format == Format::Gguf {
                        relative = readable_lmstudio_file(plan, &action, &entry.hash, &relative);
                        if relative.extension().is_none_or(|ext| ext != "gguf") {
                            relative.set_extension("gguf");
                        }
                    }
                    entry.destination = destination.join(relative);
                }
                if job.model.format == Format::Gguf {
                    for file in &mut job.model.files {
                        let entry = job
                            .entries
                            .iter()
                            .find(|entry| entry.hash == file.hash)
                            .ok_or("Published file missing")?;
                        file.path = entry.destination.strip_prefix(&destination)?.to_owned();
                    }
                    if job.model.files.len() == 1 {
                        job.model.name = job.model.files[0]
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                    }
                }
                job.model_folder = Some(destination);
                save_job(&db(&root)?, &job)?;
                plan.actions[index].job_id = Some(job.id);
                save(plan)?;
            }
            let id = plan.actions[index].job_id.clone().unwrap();
            let job = job_by_id(&db(&plan.library)?, &id)?;
            let job = if matches!(job.state.as_str(), "preview" | "applying") {
                apply(&plan.library, &id)?
            } else {
                job
            };
            if !matches!(job.state.as_str(), "awaiting_verification" | "complete") {
                return fail("Migration needs recovery before this action can continue");
            }
            plan.actions[index].output = Some(job.model);
            update_action(plan, index, "awaiting_verification")
        }
        "setup" => {
            let work = working_dir(plan, &action)?;
            plan.actions[index].log = Some(work.join("run.log"));
            save(plan)?;
            conversion::setup(plan, &action, cancel)?;
            update_action(plan, index, "complete")
        }
        "convert" | "merge" => {
            let work = working_dir(plan, &action)?;
            plan.actions[index].log = Some(work.join("run.log"));
            save(plan)?;
            let output = conversion::run(plan, &action, cancel)?;
            plan.actions[index].output = Some(output);
            update_action(plan, index, "awaiting_verification")
        }
        "register" => register(plan, index, cancel),
        "retire" => retire_sources(plan, index),
        _ => fail("Unknown optimization action"),
    }
}

fn central_model_label(model: &Model) -> String {
    let bundle = model.bundle();
    if bundle.format != Format::Gguf {
        return bundle.id.clone();
    }
    let labels = bundle
        .files
        .iter()
        .find(|f| !f.path.to_string_lossy().contains("mmproj"))
        .and_then(|f| conversion::gguf_labels(&bundle.root.join(&f.path)).ok())
        .unwrap_or_default();
    let publisher = ["general.url", "general.source.url"]
        .iter()
        .find_map(|key| {
            labels
                .get(*key)
                .and_then(|url| url.strip_prefix("https://huggingface.co/"))
                .and_then(|url| url.split('/').next())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| labels.get("general.author").cloned())
        .unwrap_or("Local".into());
    let name = model
        .copies
        .iter()
        .map(|c| &c.model.name)
        .find(|name| !name.starts_with("sha256-"))
        .cloned()
        .or_else(|| labels.get("general.name").cloned())
        .unwrap_or("Local-model".into());
    format!(
        "{}--{}",
        label_component(&publisher),
        label_component(name.trim_end_matches(".gguf"))
    )
}

fn label_component(value: &str) -> String {
    let value: String = value
        .chars()
        .take(160)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let value = value.trim_matches(['.', '-']).to_owned();
    if value.is_empty() {
        "Local-model".into()
    } else {
        value
    }
}
fn readable_lmstudio_file(plan: &Plan, action: &Action, hash: &str, fallback: &Path) -> PathBuf {
    if action.source_action.is_none() {
        if let Some(model) = plan.models.iter().find(|m| m.key == action.model_key) {
            for copy in &model.copies {
                if let Some(file) = copy.model.files.iter().find(|f| {
                    f.hash == hash
                        && !f
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .starts_with("sha256-")
                }) {
                    return PathBuf::from(file.path.file_name().unwrap_or_default());
                }
            }
        }
    }
    PathBuf::from(fallback.file_name().unwrap_or_default())
}
fn lmstudio_labels(plan: &Plan, action: &Action, model: &Bundle) -> (String, String) {
    let primary = model
        .files
        .iter()
        .find(|f| !f.path.to_string_lossy().contains("mmproj"));
    let labels = primary
        .filter(|_| model.format == Format::Gguf)
        .and_then(|f| conversion::gguf_labels(&model.root.join(&f.path)).ok())
        .unwrap_or_default();
    // Publisher is the distributor of these weights, not a base-model author.
    for key in ["general.url", "general.source.url"] {
        if let Some(url) = labels
            .get(key)
            .and_then(|url| url.strip_prefix("https://huggingface.co/"))
        {
            let parts: Vec<_> = url.split('/').collect();
            if parts.len() >= 2
                && !parts[0].is_empty()
                && !parts[1].is_empty()
                && !parts[0].contains(['?', '#'])
            {
                return (
                    label_component(parts[0]),
                    label_component(parts[1].split(['?', '#']).next().unwrap_or(parts[1])),
                );
            }
        }
    }
    let readable = primary.map(|f| readable_lmstudio_file(plan, action, &f.hash, &f.path));
    let name = readable
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.starts_with("sha256-"));
    (
        labels
            .get("general.author")
            .map(|a| label_component(a))
            .unwrap_or("Local".into()),
        label_component(
            &name
                .or_else(|| labels.get("general.name").cloned())
                .unwrap_or_else(|| model.name.clone()),
        ),
    )
}

fn register(plan: &mut Plan, index: usize, cancel: &AtomicBool) -> Result<()> {
    let action = plan.actions[index].clone();
    let model = resolved_model(plan, &action)?;
    validate_bundle(&model)?;
    match action.target_app.as_deref() {
        Some("lmstudio") => {
            if !matches!(model.format, Format::Gguf | Format::Mlx) {
                return fail("LM Studio needs a supported GGUF or MLX model");
            }
            if model.format == Format::Mlx
                && !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64"))
            {
                return fail("MLX sharing requires Apple Silicon");
            }
            if action.attachment_id.is_none() {
                let app_root = root_existing(Path::new(&action.settings.destination))?;
                if app_root.starts_with(&plan.library) || plan.library.starts_with(&app_root) {
                    return fail("Choose an LM Studio models folder outside the central library");
                }
                let (publisher, name) = lmstudio_labels(plan, &action, &model);
                let target = safe_store_dir(&app_root, &PathBuf::from(publisher).join(name))?;
                let mut attachment = plan_attachment(&plan.library, &model.id, &target)?;
                if model.format == Format::Gguf {
                    for entry in &mut attachment.entries {
                        let readable =
                            readable_lmstudio_file(plan, &action, &entry.hash, &entry.target);
                        entry.target.set_file_name(readable);
                        if entry.target.extension().is_none_or(|ext| ext != "gguf") {
                            let mut name =
                                entry.target.file_name().unwrap_or_default().to_os_string();
                            name.push(".gguf");
                            entry.target.set_file_name(name);
                        }
                        entry.owned=match fs::symlink_metadata(&entry.target) {
                                Ok(_) if same_file::is_same_file(&entry.shared,&entry.target).unwrap_or(false)=>false,
                                Ok(_)=>return fail("LM Studio filename is already occupied; select a different destination"),
                                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>true,
                                Err(e)=>return Err(e.into()),
                            };
                    }
                    store_attachment(&db(&plan.library)?, &attachment)?;
                }
                plan.actions[index].attachment_id = Some(attachment.id);
                save(plan)?;
            }
            apply_attachment(
                &plan.library,
                plan.actions[index].attachment_id.as_deref().unwrap(),
            )?;
        }
        Some("ollama") => {
            if model.format != Format::Gguf {
                return fail("Select a GGUF output for this Ollama registration");
            }
            let executable = plan
                .tools
                .ollama
                .as_ref()
                .ok_or("Select the installed Ollama executable")?;
            let work = working_dir(plan, &action)?;
            let tag = format!("uma-{}", action.id);
            let model_path =
                crate::benchmark::model_path(&model, crate::benchmark::Runtime::LlamaCpp)?;
            if model_path.to_string_lossy().contains(['\n', '\r', '"']) {
                return fail("Ollama model path contains unsupported characters");
            }
            let modelfile = work.join("Modelfile");
            fs::write(&modelfile, format!("FROM \"{}\"\n", model_path.display()))?;
            let marker = work.join("registration-started.json");
            let existed = marker.exists();
            let existing = conversion::command_output(
                executable,
                &["show".into(), tag.clone(), "--modelfile".into()],
                &work,
                cancel,
                false,
            )?;
            if existing.0 {
                if !existed {
                    return fail("Reserved Ollama tag already exists; create a new plan");
                }
                let primary = model
                    .files
                    .iter()
                    .find(|f| model.root.join(&f.path) == model_path)
                    .ok_or("Primary weight missing")?;
                if !existing.1.contains(&primary.hash) {
                    return fail("Reserved Ollama tag now refers to different content; no existing tag was replaced");
                }
                // A prior import finished before progress was saved. Keep its settings.
            } else {
                let message = existing.1.to_ascii_lowercase();
                if !message.contains("not found") && !message.contains("does not exist") {
                    return fail("Cannot confirm local Ollama tag availability. Start the service and retry; no registration was attempted.");
                }
                if !existed {
                    fs::write(
                        &marker,
                        serde_json::to_vec(&json!({"tag":tag,"model":model.id}))?,
                    )?;
                }
                conversion::command(
                    executable,
                    &[
                        "create".into(),
                        tag.clone(),
                        "-f".into(),
                        modelfile.to_string_lossy().into(),
                    ],
                    &work,
                    cancel,
                    false,
                )?;
            }
            plan.actions[index].log = Some(work.join("run.log"));
            plan.actions[index].reason=format!("Registered as {tag}. Ollama can retain a separate blob copy; verify storage before cleanup. Native tags are retained on rollback to avoid removing an externally changed manifest.");
        }
        Some("unsloth") => {
            plan.actions[index].reason=format!("In Unsloth, add {} under On Device → Custom folders, then load this model and verify its modalities. UMA leaves undocumented app settings unchanged.",plan.library.join("models").display());
            plan.actions[index].output = Some(model);
            return update_action(plan, index, "awaiting_setup");
        }
        Some("huggingface") => {
            plan.actions[index].reason=format!("Use {} as the local pretrained checkpoint path. The central models folder is not a Hugging Face cache; keep cache metadata and environment settings intact.",model.root.display());
            plan.actions[index].output = Some(model);
            return update_action(plan, index, "awaiting_setup");
        }
        _ => return fail("Unsupported target app"),
    }
    plan.actions[index].output = Some(model);
    update_action(plan, index, "awaiting_verification")
}

pub fn verify_action(
    library: &Path,
    id: &str,
    action_id: &str,
    apps: Vec<String>,
    modality_tested: bool,
) -> Result<Plan> {
    let root = root_existing(library)?;
    let _execution = execution_lock(&root)?;
    let mut plan = load(&root, id)?;
    let index = action_index(&plan, action_id)?;
    let action = plan.actions[index].clone();
    if !matches!(
        action.state.as_str(),
        "awaiting_verification" | "awaiting_setup" | "complete"
    ) || action.cleanup_complete
    {
        return fail("This action is not ready for inference verification");
    }
    let mut required = BTreeSet::new();
    if let Some(app) = &action.target_app {
        required.insert(app.clone());
    }
    if let Some(job_id) = &action.job_id {
        let job = job_by_id(&db(&root)?, job_id)?;
        required.extend(job.verification.iter().map(|v| v.app.clone()));
    }
    if matches!(action.kind.as_str(), "convert" | "merge") {
        required.extend(
            plan.actions
                .iter()
                .filter(|a| a.selected && a.source_action.as_deref() == Some(&action.id))
                .filter_map(|a| a.target_app.clone()),
        );
        if let Some(retire) = plan.actions.iter().find(|a| {
            a.kind == "retire" && a.selected && a.source_action.as_deref() == Some(&action.id)
        }) {
            if let Some(model) = model_for_action(&plan, retire) {
                required.extend(model.copies.iter().flat_map(|c| c.apps.clone()));
            }
        }
    }
    if required.is_empty() {
        required.insert("local runtime".into());
    }
    let actual: BTreeSet<_> = apps.into_iter().collect();
    if !required.is_subset(&actual) {
        return fail(format!(
            "Confirm successful inference in: {}",
            required.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let multimodal = model_for_action(&plan, &action).is_some_and(|m| m.multimodal)
        || action
            .output
            .as_ref()
            .is_some_and(|m| conversion::properties(m).1);
    if multimodal && !modality_tested {
        return fail("Confirm an actual image/audio test for this multimodal model");
    }
    if let Some(output) = &action.output {
        validate_bundle(output)?;
    }
    if let Some(job_id) = &action.job_id {
        let job = job_by_id(&db(&root)?, job_id)?;
        guided::record_verification(
            &root,
            job_id,
            &(0..job.verification.len()).collect::<Vec<_>>(),
        )?;
    }
    plan.actions[index].verified_apps = actual;
    update_action(&mut plan, index, "complete")?;
    Ok(plan)
}

pub fn finish_action(library: &Path, id: &str, action_id: &str, undo: bool) -> Result<Plan> {
    let root = root_existing(library)?;
    let _execution = execution_lock(&root)?;
    let mut plan = load(&root, id)?;
    let index = action_index(&plan, action_id)?;
    let action = plan.actions[index].clone();
    if undo {
        if plan.actions.iter().any(|a| {
            a.depends_on.contains(&action.id)
                && !matches!(
                    a.state.as_str(),
                    "pending" | "blocked" | "rolled_back" | "failed"
                )
        }) {
            return fail("Roll back dependent actions first");
        }
        if !action.retired_files.is_empty() {
            for file in action.retired_files.iter().rev() {
                if file.backup.exists() {
                    if !verified(&file.backup, &file.hash) {
                        return fail("A retirement backup changed; preserve it for recovery");
                    }
                    if file.source.exists() {
                        return fail("Original source path is occupied; restore to a different location manually");
                    }
                    fs::rename(&file.backup, &file.source)?;
                } else if !verified(&file.source, &file.hash) {
                    return fail("A cleaned retirement backup cannot be restored automatically; the derived model is retained");
                }
            }
        }
        if let Some(attachment) = &action.attachment_id {
            detach(&root, attachment)?;
        }
        if let Some(job_id) = &action.job_id {
            rollback(&root, job_id)?;
        }
        // Derived outputs are retained as catalog variants: rollback never deletes potentially reused weights.
        plan.actions[index].error=Some("Source references restored where applicable. Verified central/derived weights, tools, and native Ollama tags are retained to protect other consumers.".into());
        update_action(&mut plan, index, "rolled_back")?;
    } else {
        if action.verified_apps.is_empty() || action.state != "complete" {
            return fail("Verify inference before explicitly releasing backups");
        }
        if !action.retired_files.is_empty() {
            let source = action
                .source_action
                .as_ref()
                .and_then(|id| plan.actions.iter().find(|a| a.id == *id))
                .ok_or("Derived model action missing")?;
            validate_bundle(source.output.as_ref().ok_or("Derived model missing")?)?;
            for file in &action.retired_files {
                if file.backup.exists() {
                    if !verified(&file.backup, &file.hash) {
                        return fail("A retirement backup changed; cleanup stopped");
                    }
                    fs::remove_file(&file.backup)?;
                }
            }
        } else {
            let job = action
                .job_id
                .as_deref()
                .ok_or("This action has no recovery backups")?;
            finalize(&root, job)?;
        }
        plan.actions[index].cleanup_complete = true;
        plan.actions[index]
            .reason
            .push_str(" Recovery backups were explicitly released after inference verification.");
        save(&mut plan)?;
    }
    Ok(plan)
}

fn retire_sources(plan: &mut Plan, index: usize) -> Result<()> {
    let action = plan.actions[index].clone();
    let derived = action
        .source_action
        .as_ref()
        .and_then(|id| plan.actions.iter().find(|a| a.id == *id))
        .ok_or("Derived variant missing")?;
    if derived.state != "complete" || derived.verified_apps.is_empty() {
        return fail("Verify the derived variant in every affected app before retiring original source files");
    }
    validate_bundle(derived.output.as_ref().ok_or("Derived variant missing")?)?;
    let required = plan
        .models
        .iter()
        .find(|m| m.key == action.model_key)
        .ok_or("Original source missing")?
        .copies
        .iter()
        .flat_map(|c| c.apps.clone())
        .collect::<BTreeSet<_>>();
    if !required.is_subset(&derived.verified_apps) {
        return fail(
            "Verify the derived model in every app using the original source before retirement",
        );
    }
    let _guard = lock_library(&plan.library)?;
    let original = plan
        .models
        .iter()
        .find(|m| m.key == action.model_key)
        .ok_or("Original source missing")?;
    if !crate::media::uses_for(&plan.library, original.bundle())?.is_empty() {
        return fail("This source is used by a media setup. Explicitly rebind its encoder dependency and validate generation before retiring the original; chat verification alone is insufficient.");
    }

    if action.retired_files.is_empty() {
        let model = plan
            .models
            .iter()
            .find(|m| m.key == action.model_key)
            .ok_or("Original model missing")?;
        let mut seen = BTreeSet::new();
        let mut entries = vec![];
        for copy in &model.copies {
            if managed_cache(&copy.model.root) {
                return fail(
                    "Retire cache-managed models through their owning app to preserve manifests",
                );
            }
            if copy.model.root.starts_with(&plan.library)
                || copy
                    .model
                    .root
                    .ancestors()
                    .any(unsloth::is_training_artifact)
            {
                return fail("Shared library and training originals are retained");
            }
            for file in &copy.model.files {
                let lexical = copy.model.root.join(&file.path);
                if fs::symlink_metadata(&lexical)?.file_type().is_symlink() {
                    return fail("Cache links cannot be retired; use the owning app");
                }
                let source = lexical.canonicalize()?;
                if !seen.insert(source.clone()) {
                    continue;
                }
                if guided::file_allocation(&source).is_none_or(|(_, links)| links != 1) {
                    return fail(
                        "Source has shared or unverified references; it must remain available",
                    );
                }
                if !verified(&source, &file.hash) {
                    return fail("Source changed; rescan before retirement");
                }
                let backup =
                    source.with_file_name(format!(".uma-retired-{}-{}", action.id, entries.len()));
                if backup.exists() {
                    return fail("Retirement backup path is occupied");
                }
                entries.push(RetiredFile {
                    source,
                    backup,
                    hash: file.hash.clone(),
                    bytes: file.bytes,
                });
            }
        }
        plan.actions[index].retired_files = entries;
        save(plan)?;
    }
    for file in &plan.actions[index].retired_files {
        if file.backup.exists() {
            if !verified(&file.backup, &file.hash) || file.source.exists() {
                return fail("Retirement recovery needs attention; no files were overwritten");
            }
        } else {
            if !verified(&file.source, &file.hash) {
                return fail("Original source changed; retirement stopped");
            }
            fs::rename(&file.source, &file.backup)?;
        }
    }
    plan.actions[index].verified_apps = required;
    update_action(plan, index, "complete")
}

/// Include independent retired-source backups in the existing library overview.
pub(crate) fn retirement_backup_bytes(root: &Path) -> Result<u64> {
    let db = crate::db(root)?;
    let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='optimization_plans')",[],|r|r.get(0))?;
    if !exists {
        return Ok(0);
    }
    let mut statement = db.prepare("SELECT data FROM optimization_plans")?;
    let mut seen = HashSet::new();
    let mut bytes = 0u64;
    for row in statement.query_map([], |r| r.get::<_, String>(0))? {
        let plan: Plan = serde_json::from_str(&row?)?;
        for file in plan.actions.iter().flat_map(|a| &a.retired_files) {
            if let (Some((allocation, _)), Ok(handle)) = (
                guided::file_allocation(&file.backup),
                same_file::Handle::from_path(&file.backup),
            ) {
                if seen.insert(handle) {
                    bytes = bytes.saturating_add(allocation);
                }
            }
        }
    }
    Ok(bytes)
}
