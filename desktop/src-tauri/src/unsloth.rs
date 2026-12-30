//! Unsloth model discovery and independent training archives.
//! A helper request is a cooperative save boundary, not proof of runtime compatibility.
use super::*;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const STORE: &str = ".unsloth-snapshots";
const INBOX: &str = ".uma-capture";
const MAX_JSON: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub root: PathBuf,
    pub automatic: bool,
    pub pending: bool,
    pub last_error: Option<String>,
    #[serde(default)]
    pub qualifications: Vec<Qualification>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Qualification {
    pub run_id: String,
    pub runtime: Value,
    pub base_model: Value,
    pub snapshot_id: String,
    pub tested_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedFile {
    pub path: PathBuf,
    pub hash: String,
    pub bytes: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capture {
    pub schema_version: u32,
    pub request_id: String,
    pub checkpoint: PathBuf,
    pub run_id: String,
    pub kind: String,
    pub step: u64,
    pub runtime: Value,
    pub base_model: Value,
    pub run_context: Value,
    pub files: Vec<SavedFile>,
    // A helper holds the save boundary until an acknowledgement or this deadline.
    pub deadline_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeTest {
    pub advanced_step: u64,
    pub runtime: String,
    pub notes: String,
    pub recorded_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub source_id: String,
    pub source_root: PathBuf,
    pub created_ms: u64,
    pub pinned: bool,
    pub manifest_hash: String,
    pub capture: Capture,
    pub boundary: String,
    pub resume_test: Option<ResumeTest>,
    pub restored_to: Vec<PathBuf>,
}
#[derive(Debug, Serialize)]
pub struct TrainingArtifact {
    pub path: PathBuf,
    pub kind: String,
    pub base_model: Option<String>,
    pub step: Option<u64>,
    pub issues: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct View {
    pub sources: Vec<Source>,
    pub snapshots: Vec<Snapshot>,
    pub suggested_roots: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn uuid(value: &str) -> Result<()> {
    if uuid::Uuid::parse_str(value).is_err() || value.contains(['/', '\\']) {
        return fail("Invalid archive or request ID");
    }
    Ok(())
}
fn connection(root: &Path) -> Result<Connection> {
    let db = db(root)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS unsloth_sources(id TEXT PRIMARY KEY,data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS unsloth_snapshots(id TEXT PRIMARY KEY,data TEXT NOT NULL);")?;
    Ok(db)
}
fn sources(db: &Connection) -> Result<Vec<Source>> {
    let mut statement = db.prepare("SELECT data FROM unsloth_sources ORDER BY id")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}
fn snapshots(db: &Connection) -> Result<Vec<Snapshot>> {
    let mut statement = db.prepare("SELECT data FROM unsloth_snapshots ORDER BY id")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut result: Vec<Snapshot> = rows
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect::<Result<_>>()?;
    result.sort_by(|a, b| b.created_ms.cmp(&a.created_ms).then(b.id.cmp(&a.id)));
    Ok(result)
}
fn save_source(db: &Connection, source: &Source) -> Result<()> {
    db.execute("INSERT INTO unsloth_sources(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![source.id, serde_json::to_string(source)?])?;
    Ok(())
}
fn save_snapshot(db: &Connection, snapshot: &Snapshot) -> Result<()> {
    db.execute("INSERT INTO unsloth_snapshots(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![snapshot.id, serde_json::to_string(snapshot)?])?;
    Ok(())
}
fn get_snapshot(db: &Connection, id: &str) -> Result<Snapshot> {
    uuid(id)?;
    snapshots(db)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "Snapshot not found".into())
}
fn get_source(db: &Connection, id: &str) -> Result<Source> {
    uuid(id)?;
    sources(db)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "Source not found".into())
}
fn require_resume_test(db: &Connection, source: &str) -> Result<()> {
    if get_source(db, source).map_or(true, |s| s.qualifications.is_empty()) {
        return fail("Capture next save with the helper, restore it, advance training, and record a resume test before enabling automatic capture");
    }
    Ok(())
}
fn read_json(path: &Path) -> Result<Value> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_JSON {
        return fail("Expected a regular JSON file smaller than 16 MiB");
    }
    Ok(serde_json::from_reader(File::open(path)?)?)
}
fn create_json(path: &Path, data: &impl Serialize) -> Result<()> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(data)?;
    if bytes.len() as u64 > MAX_JSON {
        return fail("Capture metadata exceeds the 16 MiB JSON limit");
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}
fn disjoint(a: &Path, b: &Path) -> Result<()> {
    if a.starts_with(b) || b.starts_with(a) {
        return fail("Choose separate, non-overlapping library, source, and restore folders");
    }
    Ok(())
}
fn regular_tree(root: &Path) -> Result<Vec<PathBuf>> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return fail("Expected a real directory, not a symbolic link");
    }
    let mut paths = Vec::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        if !entry.file_type().is_file() {
            return fail(
                "Checkpoint contains a symbolic link or special file; export ordinary files first",
            );
        }
        let relative = entry.path().strip_prefix(root)?.to_owned();
        if !safe_relative(&relative) {
            return fail("Unsafe checkpoint file path");
        }
        paths.push(relative);
        if paths.len() > 100_000 {
            return fail("Checkpoint exceeds 100,000 files");
        }
    }
    paths.sort();
    Ok(paths)
}
fn inventory(root: &Path) -> Result<Vec<SavedFile>> {
    regular_tree(root)?
        .into_iter()
        .map(|path| {
            let (hash, bytes) = hash_file(&root.join(&path))?;
            Ok(SavedFile { path, hash, bytes })
        })
        .collect()
}
fn copy_tree(from: &Path, to: &Path, files: &[SavedFile]) -> Result<()> {
    let expected: Vec<_> = files.iter().map(|f| f.path.clone()).collect();
    if regular_tree(from)? != expected {
        return fail("Checkpoint file list changed; wait for a verified save");
    }
    let total = files.iter().try_fold(0u64, |sum, f| {
        sum.checked_add(f.bytes).ok_or("Checkpoint is too large")
    })?;
    if available_space(to).is_some_and(|free| free < total.saturating_add(16 * 1024 * 1024)) {
        return fail("Insufficient space for an independent checkpoint copy");
    }
    for entry in files {
        if !safe_relative(&entry.path) {
            return fail("Unsafe archive path");
        }
        // Recheck the entire ancestry: never follow a newly introduced directory link.
        for ancestor in entry.path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            if fs::symlink_metadata(from.join(ancestor))?
                .file_type()
                .is_symlink()
            {
                return fail("Checkpoint changed to a symbolic link");
            }
        }
        let source = from.join(&entry.path);
        let target = to.join(&entry.path);
        fs::create_dir_all(target.parent().ok_or("Missing parent")?)?;
        let mut input = File::open(&source)?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)?;
        std::io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);
        if hash_file(&target)? != (entry.hash.clone(), entry.bytes) {
            return fail("Checkpoint copy failed checksum verification");
        }
    }
    if inventory(from)? != files {
        return fail("Checkpoint changed during capture; snapshot was not published");
    }
    Ok(())
}

pub fn huggingface_root(home: &Path) -> PathBuf {
    if let Some(path) = std::env::var_os("HF_HUB_CACHE").filter(|v| !v.is_empty()) {
        return path.into();
    }
    if let Some(path) = std::env::var_os("HF_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(path).join("hub");
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cache"));
    cache.join("huggingface/hub")
}
pub fn suggested_roots() -> Vec<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    let studio = std::env::var_os("UNSLOTH_STUDIO_HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("STUDIO_HOME").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("UNSLOTH_HOME")
                .filter(|v| !v.is_empty())
                .map(|p| PathBuf::from(p).join("studio"))
        })
        .unwrap_or_else(|| home.join(".unsloth/studio"));
    vec![studio, huggingface_root(&home)]
}
pub fn is_training_artifact(path: &Path) -> bool {
    path.join("trainer_state.json").exists()
        || path.join("adapter_config.json").exists()
        || path.join("optimizer.pt").exists()
        || path.join("optimizer_state.safetensors").exists()
        || path.join("uma-restore.json").exists()
}

pub fn view(library: &Path) -> Result<View> {
    let root = root_existing(library)?;
    let db = connection(&root)?;
    let snapshots = snapshots(&db)?;
    let warnings = storage_warnings(&root, &snapshots)?;
    Ok(View {
        sources: sources(&db)?,
        snapshots,
        suggested_roots: suggested_roots(),
        warnings,
    })
}
fn storage_warnings(root: &Path, snapshots: &[Snapshot]) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let store = root.join(STORE);
    if !store.exists() {
        return Ok(warnings);
    }
    if !fs::symlink_metadata(&store)?.is_dir() {
        return fail("Archive storage was replaced by a link or file");
    }
    for entry in fs::read_dir(store)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".staging-") {
            warnings.push(format!("Interrupted capture kept unpublished for recovery: {}. Retry the completed save; the old staging copy may still use disk space.",entry.path().display()));
        } else if !snapshots.iter().any(|s| s.id == name) {
            warnings.push(format!(
                "Uncataloged archive preserved for recovery: {}",
                entry.path().display()
            ));
        }
    }
    for snapshot in snapshots {
        if !root
            .join(STORE)
            .join(&snapshot.id)
            .join("manifest.json")
            .is_file()
        {
            warnings.push(format!(
                "Archive {} is missing files; do not rely on it for resume",
                snapshot.id
            ));
        }
    }
    Ok(warnings)
}
pub fn configure(library: &Path, path: &Path, automatic: bool) -> Result<Source> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let path = root_existing(path)?;
    disjoint(&root, &path)?;
    let db = connection(&root)?;
    for existing in sources(&db)? {
        if existing.root != path
            && (existing.root.starts_with(&path) || path.starts_with(&existing.root))
        {
            return fail("This folder overlaps a registered workspace; use that workspace or remove it before changing its boundary");
        }
    }
    let mut source = sources(&db)?
        .into_iter()
        .find(|s| s.root == path)
        .unwrap_or(Source {
            id: uuid::Uuid::new_v4().to_string(),
            root: path,
            automatic: false,
            pending: false,
            last_error: None,
            qualifications: Vec::new(),
        });
    if automatic {
        require_resume_test(&db, &source.id)?;
    }
    source.automatic = automatic;
    save_source(&db, &source)?;
    Ok(source)
}
pub fn source_action(library: &Path, id: &str, action: &str) -> Result<()> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let mut source = get_source(&db, id)?;
    match action {
        "automatic_on" => {
            require_resume_test(&db, id)?;
            source.automatic = true;
        }
        "automatic_off" => source.automatic = false,
        "capture_next" => source.pending = true,
        "cancel_capture" => source.pending = false,
        "remove" => {
            let inbox = source.root.join(INBOX);
            if root_existing(&source.root).is_ok_and(|root| root == source.root)
                && fs::symlink_metadata(&inbox).is_ok_and(|m| m.is_dir())
            {
                for entry in fs::read_dir(&inbox)? {
                    let name = entry?.file_name().to_string_lossy().into_owned();
                    if let Some(request) = name.strip_suffix(".ready.json") {
                        if uuid(request).is_ok() {
                            acknowledge(
                                &inbox,
                                request,
                                "skipped",
                                None,
                                "Workspace removed from UMA; no capture requested",
                            )?;
                        }
                    }
                }
            }
            db.execute("DELETE FROM unsloth_sources WHERE id=?1", [id])?;
            return Ok(());
        }
        _ => return fail("Unknown source action"),
    }
    save_source(&db, &source)
}

fn resume_issues(path: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    if read_json(&path.join("trainer_state.json"))
        .ok()
        .and_then(|v| v.get("global_step").and_then(Value::as_u64))
        .is_none()
    {
        issues.push("Missing or invalid trainer_state.json/global_step".into());
    }
    let nonempty = |name: &str| {
        fs::symlink_metadata(path.join(name)).is_ok_and(|m| m.is_file() && m.len() > 0)
    };
    let mlx = nonempty("adapters.safetensors") && nonempty("optimizer_state.safetensors");
    if !mlx {
        if ![
            "adapter_model.safetensors",
            "adapter_model.bin",
            "model.safetensors",
            "pytorch_model.bin",
            "model.safetensors.index.json",
            "pytorch_model.bin.index.json",
        ]
        .iter()
        .any(|n| nonempty(n))
        {
            issues.push("No supported checkpoint weights or shard index".into());
        }
        if !nonempty("optimizer.pt") || !nonempty("scheduler.pt") {
            issues.push("Missing optimizer/scheduler state; distributed layouts require a dedicated integration".into());
        }
        if !nonempty("rng_state.pth") {
            issues.push("Missing RNG state required for an exact training continuation".into());
        }
    }
    for name in [
        "model.safetensors.index.json",
        "pytorch_model.bin.index.json",
    ] {
        if path.join(name).exists() {
            match read_json(&path.join(name))
                .ok()
                .and_then(|v| v.get("weight_map").and_then(Value::as_object).cloned())
            {
                Some(map)
                    if !map.is_empty()
                        && map.values().all(|v| {
                            v.as_str()
                                .is_some_and(|p| safe_relative(Path::new(p)) && nonempty(p))
                        }) => {}
                _ => issues.push(format!("Incomplete or unsafe shard index: {name}")),
            }
        }
    }
    issues
}
pub fn inspect(path: &Path) -> Result<Vec<TrainingArtifact>> {
    let root = root_existing(path)?;
    let mut artifacts = Vec::new();
    for entry in WalkDir::new(&root)
        .follow_links(false)
        .max_depth(12)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
    {
        let entry = entry?;
        if !entry.file_type().is_dir() {
            continue;
        }
        let path = entry.path();
        let checkpoint = path.join("trainer_state.json").is_file();
        let adapter = read_json(&path.join("adapter_config.json")).ok();
        let config = read_json(&path.join("config.json")).ok();
        let has_weights = fs::read_dir(path)?.filter_map(|e| e.ok()).any(|e| {
            e.path()
                .extension()
                .is_some_and(|s| s == "gguf" || s == "safetensors" || s == "bin")
        });
        if !checkpoint
            && adapter.is_none()
            && !(config.is_some() && has_weights)
            && !fs::read_dir(path)?
                .filter_map(|e| e.ok())
                .any(|e| e.path().extension().is_some_and(|s| s == "gguf"))
        {
            continue;
        }
        let mut issues = if checkpoint {
            resume_issues(path)
        } else {
            Vec::new()
        };
        issues.push(
            "Activity is unknown until a cooperative completed save or a user-verified save".into(),
        );
        artifacts.push(TrainingArtifact {
            path: path.to_owned(),
            kind: if checkpoint {
                "training_checkpoint"
            } else if adapter.is_some() {
                "adapter"
            } else {
                "base_model_or_export"
            }
            .into(),
            base_model: adapter.and_then(|v| {
                v.get("base_model_name_or_path")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }),
            step: read_json(&path.join("trainer_state.json"))
                .ok()
                .and_then(|v| v.get("global_step").and_then(Value::as_u64)),
            issues,
        });
        if artifacts.len() >= 1000 {
            return fail("More than 1,000 artifacts; choose a narrower workspace");
        }
    }
    Ok(artifacts)
}

fn validate_capture(c: &Capture) -> Result<()> {
    uuid(&c.request_id)?;
    if c.schema_version != 1
        || c.run_id.trim().is_empty()
        || c.run_id.len() > 512
        || !safe_relative(&c.checkpoint)
        || c.files.is_empty()
        || c.files.len() > 100_000
        || !c.runtime.is_object()
        || c.runtime.as_object().is_none_or(|v| v.is_empty())
        || !c.run_context.is_object()
        || c.run_context.as_object().is_none_or(|v| v.is_empty())
    {
        return fail("Incomplete capture manifest; run configuration and provenance are required");
    }
    if !matches!(
        c.kind.as_str(),
        "training_checkpoint" | "adapter" | "standalone_export"
    ) {
        return fail("Unknown training artifact kind");
    }
    let mut paths = BTreeSet::new();
    for f in &c.files {
        if !safe_relative(&f.path)
            || !paths.insert(&f.path)
            || f.hash.len() != 64
            || !f.hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return fail("Invalid checkpoint file manifest");
        }
    }
    if paths.into_iter().cloned().collect::<Vec<_>>()
        != c.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
    {
        return fail("Checkpoint manifest must be sorted by relative path");
    }
    if c.base_model
        .get("reference")
        .and_then(Value::as_str)
        .is_none_or(|s| s.trim().is_empty())
    {
        return fail("Record the original base model reference; never substitute another quantization or revision");
    }
    Ok(())
}
fn store_root(root: &Path) -> Result<PathBuf> {
    safe_store_dir(root, Path::new(STORE))
}
fn archive_path(root: &Path, id: &str) -> Result<PathBuf> {
    uuid(id)?;
    let base = store_root(root)?;
    let path = base.join(id);
    if !fs::symlink_metadata(&path)?.is_dir() {
        return fail("Archive directory is missing or replaced by a link");
    }
    Ok(path)
}
fn verify_snapshot(root: &Path, s: &Snapshot) -> Result<PathBuf> {
    let path = archive_path(root, &s.id)?;
    let manifest = path.join("manifest.json");
    if fs::symlink_metadata(&manifest)?.file_type().is_symlink()
        || hash_file(&manifest)?.0 != s.manifest_hash
    {
        return fail("Archive manifest changed");
    }
    validate_capture(&s.capture)?;
    let manifest_capture: Capture = serde_json::from_value(read_json(&manifest)?)?;
    if serde_json::to_value(manifest_capture)? != serde_json::to_value(&s.capture)? {
        return fail("Archive manifest and catalog metadata differ");
    }
    if inventory(&path.join("checkpoint"))? != s.capture.files {
        return fail("Archive checkpoint files changed or are missing");
    }
    Ok(path)
}
fn capture_inner(
    root: &Path,
    source: &Source,
    c: Capture,
    boundary: &str,
    lease: Option<&Path>,
) -> Result<Snapshot> {
    validate_capture(&c)?;
    let source_root = root_existing(&source.root)?;
    disjoint(root, &source_root)?;
    let path = source_root.join(&c.checkpoint);
    let canonical = path_inside(&path, &source_root)?;
    // Reject intermediate symlinks, even when they resolve within the selected workspace.
    if canonical != path {
        return fail("Use the checkpoint's real path inside the selected workspace");
    }
    if let Ok(adapter) = read_json(&path.join("adapter_config.json")) {
        if let Some(base) = adapter
            .get("base_model_name_or_path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if Some(base) != c.base_model.get("reference").and_then(Value::as_str) {
                return fail("Base model reference differs from adapter_config.json; preserve the original dependency");
            }
        }
    }
    if c.kind == "training_checkpoint" {
        let issues = resume_issues(&path);
        if !issues.is_empty() {
            return fail(issues.join("; "));
        }
        let actual_step = read_json(&path.join("trainer_state.json"))?["global_step"].as_u64();
        if actual_step != Some(c.step) {
            return fail("Checkpoint step does not match capture manifest");
        }
    } else {
        if lease.is_some() {
            return fail("Automatic capture requires a completed training checkpoint");
        }
        if c.kind == "adapter" {
            read_json(&path.join("adapter_config.json"))?;
            if ![
                "adapter_model.safetensors",
                "adapters.safetensors",
                "adapter_model.bin",
            ]
            .iter()
            .any(|name| {
                let weight = path.join(name);
                if weight.extension().is_some_and(|e| e == "safetensors") {
                    format_file(&weight).is_some()
                } else {
                    fs::symlink_metadata(weight).is_ok_and(|m| m.is_file() && m.len() > 0)
                }
            }) {
                return fail("Adapter weights are missing or invalid");
            }
        } else {
            let mut has_weight = false;
            for file in &c.files {
                if matches!(
                    file.path.file_name().and_then(|s| s.to_str()),
                    Some("trainer_state.json" | "adapter_config.json")
                ) {
                    return fail("Choose an individual checkpoint or adapter folder, not a parent training tree");
                }
                match format_file(&path.join(&file.path)) {
                    Some(Format::Gguf) => has_weight = true,
                    Some(Format::SafeTensors) => {
                        read_json(&path.join("config.json"))?;
                        has_weight = true;
                    }
                    _ => {}
                }
            }
            if !has_weight {
                return fail("No valid GGUF or complete SafeTensors export found");
            }
        }
    }
    let assert_lease = || -> Result<()> {
        if let Some(request) = lease {
            let current: Capture = serde_json::from_value(read_json(request)?)?;
            if c.deadline_ms <= now().saturating_add(10_000)
                || serde_json::to_value(current)? != serde_json::to_value(&c)?
            {
                return fail(
                    "Completed-save lease expired or was cancelled; no snapshot published",
                );
            }
        }
        Ok(())
    };
    assert_lease()?;
    let base = store_root(root)?;
    let id = uuid::Uuid::new_v4().to_string();
    let stage = base.join(format!(".staging-{id}"));
    fs::create_dir(&stage)?;
    let result = (|| {
        let payload = stage.join("checkpoint");
        fs::create_dir(&payload)?;
        copy_tree(&path, &payload, &c.files)?;
        let manifest = stage.join("manifest.json");
        create_json(&manifest, &c)?;
        let hash = hash_file(&manifest)?.0;
        assert_lease()?;
        // All bytes are private copies; publishing never touches the source tree.
        fs::rename(&stage, base.join(&id))?;
        let latest = snapshots(&connection(root)?)?
            .iter()
            .map(|s| s.created_ms)
            .max()
            .unwrap_or(0);
        Ok(Snapshot {
            id: id.clone(),
            source_id: source.id.clone(),
            source_root: source.root.clone(),
            created_ms: now().max(latest.saturating_add(1)),
            pinned: false,
            manifest_hash: hash,
            capture: c.clone(),
            boundary: boundary.into(),
            resume_test: None,
            restored_to: Vec::new(),
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

/// Manual fallback: the user confirms Unsloth has completed a save and is no longer writing.
/// Confirmation is recorded as evidence, not advertised as an automatically tested resume.
pub fn capture_saved(
    library: &Path,
    source_id: &str,
    relative: &Path,
    context: Value,
    confirmed: bool,
) -> Result<Snapshot> {
    if !confirmed {
        return fail("Complete Stop and Save in Unsloth and confirm saving has finished first");
    }
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let source = get_source(&db, source_id)?;
    if root_existing(&source.root)? != source.root {
        return fail("Workspace path changed; register its real path again");
    }
    if !safe_relative(relative) {
        return fail("Choose a checkpoint below the registered workspace");
    }
    let path = source.root.join(relative);
    if path_inside(&path, &source.root)? != path {
        return fail("Choose an ordinary checkpoint inside the registered workspace");
    }
    let state = read_json(&path.join("trainer_state.json")).ok();
    let kind = if path.join("trainer_state.json").exists() {
        "training_checkpoint"
    } else if path.join("adapter_config.json").is_file() {
        "adapter"
    } else {
        "standalone_export"
    };
    let c = Capture {
        schema_version: 1,
        request_id: uuid::Uuid::new_v4().to_string(),
        checkpoint: relative.into(),
        run_id: context
            .get("run_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        kind: kind.into(),
        step: if kind == "training_checkpoint" {
            state
                .and_then(|v| v["global_step"].as_u64())
                .ok_or("Missing global_step")?
        } else {
            0
        },
        runtime: context.get("runtime").cloned().unwrap_or(Value::Null),
        base_model: context.get("base_model").cloned().unwrap_or(Value::Null),
        run_context: context.get("run_context").cloned().unwrap_or(Value::Null),
        files: inventory(&path)?,
        deadline_ms: 0,
    };
    let s = capture_inner(&root, &source, c, "user_verified_save", None)?;
    save_snapshot(&db, &s)?;
    // Retention errors preserve the new archive; they are visible on the next poll.
    if let Err(e) = prune(&root, &db, &s.source_id, &s.capture.run_id) {
        let mut source = source;
        source.last_error = Some(format!("Snapshot saved; retention needs attention: {e}"));
        save_source(&db, &source)?;
    }
    Ok(s)
}
fn acknowledge(
    inbox: &Path,
    request_id: &str,
    status: &str,
    snapshot: Option<&str>,
    message: &str,
) -> Result<()> {
    uuid(request_id)?;
    let target = inbox.join(format!("{request_id}.ack.json"));
    if target.exists() {
        return Ok(());
    }
    let stage = inbox.join(format!(".ack-{}", uuid::Uuid::new_v4()));
    create_json(
        &stage,
        &json!({"request_id":request_id,"status":status,"snapshot_id":snapshot,"message":message}),
    )?;
    fs::rename(stage, target)?;
    Ok(())
}
/// Called periodically while the desktop app is open. The source opts in explicitly.
pub fn poll(library: &Path) -> Result<View> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let mut warnings = Vec::new();
    for mut source in sources(&db)? {
        let result = (|| -> Result<()> {
            if root_existing(&source.root)? != source.root {
                return fail("Workspace path changed; register its real path again");
            }
            let inbox = source.root.join(INBOX);
            if !inbox.exists() {
                return Ok(());
            }
            if !fs::symlink_metadata(&inbox)?.is_dir() {
                return fail("Helper inbox must be an ordinary directory");
            }
            let mut entries = fs::read_dir(&inbox)?.collect::<std::io::Result<Vec<_>>>()?;
            entries.sort_by_key(|e| e.file_name());
            let mut handled = 0;
            for entry in entries {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(id) = name.strip_suffix(".ready.json") else {
                    continue;
                };
                if uuid(id).is_err() {
                    warnings.push(format!("Ignored malformed helper request name: {name}"));
                    continue;
                }
                if inbox.join(format!("{id}.ack.json")).exists() {
                    continue;
                }
                handled += 1;
                if handled > 128 {
                    break;
                }
                // Crash recovery: publication/catalog insertion succeeded but acknowledgement did not.
                if let Some(s) = snapshots(&db)?
                    .into_iter()
                    .find(|s| s.source_id == source.id && s.capture.request_id == id)
                {
                    verify_snapshot(&root, &s)?;
                    acknowledge(&inbox, id, "captured", Some(&s.id), "")?;
                    continue;
                }
                if !source.automatic && !source.pending {
                    acknowledge(
                        &inbox,
                        id,
                        "skipped",
                        None,
                        "Automatic capture is off; request Capture next before the save",
                    )?;
                    continue;
                }
                let parsed =
                    read_json(&path).and_then(|v| Ok(serde_json::from_value::<Capture>(v)?));
                let capture = match parsed {
                    Ok(capture) => capture,
                    Err(error) => {
                        acknowledge(&inbox, id, "failed", None, &error.to_string())?;
                        return Err(error);
                    }
                };
                if capture.request_id != id {
                    acknowledge(
                        &inbox,
                        id,
                        "failed",
                        None,
                        "Request ID and file name differ",
                    )?;
                    return fail("Request ID and file name differ");
                }
                if source.automatic
                    && !source.pending
                    && !source.qualifications.iter().any(|q| {
                        q.runtime == capture.runtime
                            && q.base_model == capture.base_model
                            && q.run_id == capture.run_id
                    })
                {
                    acknowledge(&inbox,id,"failed",None,"This run/runtime/base combination has no recorded resume test; use Capture next save and test a restore first")?;
                    return fail(
                        "Automatic capture paused for an unverified run/runtime/base combination",
                    );
                }
                match capture_inner(&root, &source, capture, "cooperative_helper", Some(&path)) {
                    Ok(s) => {
                        save_snapshot(&db, &s)?;
                        source.pending = false;
                        source.last_error = None;
                        save_source(&db, &source)?;
                        acknowledge(&inbox, id, "captured", Some(&s.id), "")?;
                        if let Err(e) = prune(&root, &db, &source.id, &s.capture.run_id) {
                            warnings
                                .push(format!("Snapshot retained; retention needs attention: {e}"));
                        }
                    }
                    Err(e) => {
                        acknowledge(&inbox, id, "failed", None, &e.to_string())?;
                        return Err(e);
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            source.last_error = Some(e.to_string());
            warnings.push(format!("{}: {e}", source.root.display()));
            save_source(&db, &source)?;
        }
    }
    let snapshots = snapshots(&db)?;
    warnings.extend(storage_warnings(&root, &snapshots)?);
    Ok(View {
        sources: sources(&db)?,
        snapshots,
        suggested_roots: suggested_roots(),
        warnings,
    })
}
fn prune(root: &Path, db: &Connection, source: &str, run: &str) -> Result<()> {
    let group: Vec<_> = snapshots(db)?
        .into_iter()
        .filter(|s| s.source_id == source && s.capture.run_id == run)
        .collect();
    for s in group.into_iter().skip(3).filter(|s| !s.pinned) {
        // Remove only catalog-owned, checksum-verified archives. Never a training source.
        let path = verify_snapshot(root, &s)?;
        if fs::read_dir(&path)?.count() != 2 {
            return fail("Unexpected archive files; automatic removal skipped");
        }
        fs::remove_dir_all(&path)?;
        db.execute("DELETE FROM unsloth_snapshots WHERE id=?1", [s.id])?;
    }
    Ok(())
}
pub fn pin(library: &Path, id: &str, pinned: bool) -> Result<()> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let mut s = get_snapshot(&db, id)?;
    s.pinned = pinned;
    save_snapshot(&db, &s)
}
pub fn verify(library: &Path, id: &str) -> Result<()> {
    let root = root_existing(library)?;
    let db = connection(&root)?;
    verify_snapshot(&root, &get_snapshot(&db, id)?)?;
    Ok(())
}
/// A restore never overwrites a run or touches Unsloth's private database.
pub fn restore(library: &Path, id: &str, destination: &Path) -> Result<PathBuf> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let mut s = get_snapshot(&db, id)?;
    let archive = verify_snapshot(&root, &s)?;
    let target = root_existing(destination)?;
    disjoint(&root, &target)?;
    for source in sources(&db)? {
        disjoint(&source.root, &target)?;
    }
    if fs::read_dir(&target)?.next().is_some() {
        return fail("Choose an empty restore folder; existing files will never be overwritten");
    }
    let staging = target.join(format!(".staging-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&staging)?;
    let result = (|| -> Result<PathBuf> {
        let checkpoint = staging.join("checkpoint");
        fs::create_dir(&checkpoint)?;
        copy_tree(&archive.join("checkpoint"), &checkpoint, &s.capture.files)?;
        create_json(
            &staging.join("uma-restore.json"),
            &json!({"snapshot_id":s.id,"original_workspace":s.source_root,"capture":s.capture,"source_paths_are_historical":true,"resume_test_required":true}),
        )?;
        fs::write(staging.join("RESTORE.md"),"# Resume a training checkpoint\n\nThese are independent working files. The checkpoint subfolder contains the full captured tree. uma-restore.json contains the original runtime, base-model reference, run configuration and provenance. Resolve the exact base model/revision and recreate the compatible runtime first.\n\nUse your training runtime's explicit resume_from_checkpoint option with this checkpoint folder. Unsloth Desktop/Studio also needs an eligible run record under its output workspace; a folder copy does not recreate that record. Use the original run's supported resume flow, or your exported training script/configuration. UMA does not edit Unsloth's database or silently replace an existing run. Do not call an untested restore resumable.\n\nAdvance training beyond the captured step, then record the runtime and result in UMA. This verifies only the combination you tested.\n")?;
        let published = target.join(format!("uma-restore-{}", s.id));
        if published.exists() {
            return fail("Restore destination is occupied");
        }
        fs::rename(&staging, &published)?;
        Ok(published)
    })();
    match result {
        Ok(path) => {
            s.restored_to.push(path.clone());
            save_snapshot(&db, &s)?;
            Ok(path)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(staging);
            Err(e)
        }
    }
}
pub fn record_resume(
    library: &Path,
    id: &str,
    advanced_step: u64,
    runtime: &str,
    notes: &str,
) -> Result<()> {
    let root = root_existing(library)?;
    let _lock = lock_library(&root)?;
    let db = connection(&root)?;
    let mut s = get_snapshot(&db, id)?;
    verify_snapshot(&root, &s)?;
    if s.capture.kind != "training_checkpoint"
        || s.restored_to.is_empty()
        || advanced_step <= s.capture.step
        || runtime.trim().is_empty()
        || notes.trim().is_empty()
    {
        return fail("Restore first, then record the tested runtime, a later training step, and the observed result");
    }
    s.resume_test = Some(ResumeTest {
        advanced_step,
        runtime: runtime.into(),
        notes: notes.into(),
        recorded_ms: now(),
    });
    save_snapshot(&db, &s)?;
    if s.boundary == "cooperative_helper" {
        if let Ok(mut source) = get_source(&db, &s.source_id) {
            source.qualifications.retain(|q| {
                !(q.run_id == s.capture.run_id
                    && q.runtime == s.capture.runtime
                    && q.base_model == s.capture.base_model)
            });
            source.qualifications.push(Qualification {
                run_id: s.capture.run_id.clone(),
                runtime: s.capture.runtime.clone(),
                base_model: s.capture.base_model.clone(),
                snapshot_id: s.id.clone(),
                tested_ms: now(),
            });
            save_source(&db, &source)?;
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    View,
    Poll,
    Configure {
        path: PathBuf,
        automatic: bool,
    },
    Source {
        id: String,
        operation: String,
    },
    Inspect {
        path: PathBuf,
    },
    CaptureSaved {
        source_id: String,
        relative: PathBuf,
        context: Value,
        confirmed: bool,
    },
    Pin {
        id: String,
        pinned: bool,
    },
    Verify {
        id: String,
    },
    Restore {
        id: String,
        destination: PathBuf,
    },
    RecordResume {
        id: String,
        advanced_step: u64,
        runtime: String,
        notes: String,
    },
    ExportHelper {
        destination: PathBuf,
    },
}
pub fn dispatch(library: &Path, request: Request) -> Result<Value> {
    Ok(match request {
        Request::View => serde_json::to_value(view(library)?)?,
        Request::Poll => serde_json::to_value(poll(library)?)?,
        Request::Configure { path, automatic } => {
            serde_json::to_value(configure(library, &path, automatic)?)?
        }
        Request::Source { id, operation } => {
            source_action(library, &id, &operation)?;
            Value::Null
        }
        Request::Inspect { path } => serde_json::to_value(inspect(&path)?)?,
        Request::CaptureSaved {
            source_id,
            relative,
            context,
            confirmed,
        } => serde_json::to_value(capture_saved(
            library, &source_id, &relative, context, confirmed,
        )?)?,
        Request::Pin { id, pinned } => {
            pin(library, &id, pinned)?;
            Value::Null
        }
        Request::Verify { id } => {
            verify(library, &id)?;
            Value::Null
        }
        Request::Restore { id, destination } => {
            serde_json::to_value(restore(library, &id, &destination)?)?
        }
        Request::RecordResume {
            id,
            advanced_step,
            runtime,
            notes,
        } => {
            record_resume(library, &id, advanced_step, &runtime, &notes)?;
            Value::Null
        }
        Request::ExportHelper { destination } => {
            let destination = root_existing(&destination)?;
            let helper = destination.join("uma_unsloth.py");
            let text = include_str!("../../../helpers/uma_unsloth.py");
            if helper.exists() {
                return fail("uma_unsloth.py already exists; choose an empty helper folder");
            }
            use std::io::Write;
            let mut output = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&helper)?;
            output.write_all(text.as_bytes())?;
            output.sync_all()?;
            serde_json::to_value(helper)?
        }
    })
}
