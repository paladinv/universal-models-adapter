use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};
use walkdir::WalkDir;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Gguf,
    SafeTensors,
    Mlx,
    Checkpoint,
    Onnx,
    DrawThings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub path: PathBuf,
    pub hash: String,
    pub bytes: u64,
    pub format: Format,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bundle {
    pub id: String,
    pub name: String,
    pub format: Format,
    pub files: Vec<Artifact>,
    pub root: PathBuf,
    pub bytes: u64,
    #[serde(default)]
    pub source_boundary: Option<PathBuf>,
    #[serde(default)]
    pub provenance: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub media: Option<media::Identity>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scan {
    pub models: Vec<Bundle>,
    pub warnings: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Engine {
    pub id: String,
    pub name: String,
    pub detected: bool,
    pub root: Option<PathBuf>,
    #[serde(default)]
    pub scan_roots: Vec<PathBuf>,
    pub note: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mapping {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub hash: String,
    pub bytes: u64,
    pub backup: PathBuf,
    pub state: String,
    #[serde(default)]
    pub replaced: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Migration {
    pub id: String,
    pub root: PathBuf,
    #[serde(default)]
    pub model_folder: Option<PathBuf>,
    pub model: Bundle,
    pub entries: Vec<Mapping>,
    pub state: String,
    pub logical_bytes: u64,
    pub already_stored_bytes: u64,
    #[serde(default)]
    pub temporary_bytes: u64,
    #[serde(default)]
    pub potential_reclaim_bytes: u64,
    #[serde(default)]
    pub available_before: Option<u64>,
    #[serde(default)]
    pub available_after: Option<u64>,
    #[serde(default)]
    pub verification: Vec<guided::Verification>,
    #[serde(default)]
    pub allocation: Option<guided::Allocation>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub model_uses: Vec<media::ModelUse>,
    pub models: Vec<Bundle>,
    pub jobs: Vec<Migration>,
    pub attachments: Vec<Attachment>,
    pub backup_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub model_id: String,
    pub model_name: String,
    pub root: PathBuf,
    pub entries: Vec<AttachmentFile>,
    pub state: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentFile {
    pub shared: PathBuf,
    pub target: PathBuf,
    pub hash: String,
    pub owned: bool,
    pub state: String,
}

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into().into())
}

pub fn hash_file(path: &Path) -> Result<(String, u64)> {
    let mut file = File::open(path)?;
    let before = file.metadata()?;
    let identity = same_file::Handle::from_file(file.try_clone()?)?;
    if !before.is_file() {
        return fail("Expected a regular file");
    }
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut bytes = 0u64;
    progress::file("hashing", path, 0, before.len());
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        bytes += count as u64;
        progress::file("hashing", path, bytes, before.len());
    }
    let after = fs::metadata(path)?;
    if same_file::Handle::from_path(path)? != identity {
        return fail("File identity changed while hashing");
    }
    if before.len() != bytes || after.len() != bytes || before.modified()? != after.modified()? {
        return fail("Model changed while being hashed; retry after the engine stops writing");
    }
    Ok((hex::encode(digest.finalize()), bytes))
}

fn format_file(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "ckpt" | "pt" | "pth" | "bin"
    ) {
        let mut header = [0; 16];
        file.read_exact(&mut header).ok()?;
        if &header == b"SQLite format 3\0" {
            return Some(Format::DrawThings);
        }
        if header.starts_with(b"PK\x03\x04")
            || header.starts_with(&[0x80, 2])
            || header.starts_with(&[0x80, 3])
            || header.starts_with(&[0x80, 4])
            || header.starts_with(&[0x80, 5])
        {
            return Some(Format::Checkpoint);
        }
        return None;
    }
    if name.ends_with(".onnx") && len > 16 {
        let mut header = [0; 2];
        file.read_exact(&mut header).ok()?;
        if header[0] == 8 && header[1] > 0 {
            return Some(Format::Onnx);
        }
        return None;
    }
    if name.ends_with(".gguf") || name.starts_with("sha256-") {
        let mut header = [0; 24];
        if file.read_exact(&mut header).is_ok()
            && &header[..4] == b"GGUF"
            && matches!(u32::from_le_bytes(header[4..8].try_into().ok()?), 2 | 3)
            && u64::from_le_bytes(header[8..16].try_into().ok()?) > 0
            && len > 24
        {
            return Some(Format::Gguf);
        }
    }
    if name.ends_with(".safetensors") {
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        let n = u64::from_le_bytes(header);
        if n <= 1 || n > 100_000_000 || len < 8 + n {
            return None;
        }
        let mut json = vec![0u8; n as usize];
        file.read_exact(&mut json).ok()?;
        let tensors: serde_json::Value = serde_json::from_slice(&json).ok()?;
        let tensors = tensors.as_object()?;
        let remaining = len - 8 - n;
        let mut ranges = Vec::new();
        for (name, tensor) in tensors {
            if name == "__metadata__" {
                continue;
            }
            let offsets = tensor.get("data_offsets")?.as_array()?;
            if offsets.len() != 2
                || tensor.get("dtype")?.as_str().is_none()
                || tensor.get("shape")?.as_array().is_none()
            {
                return None;
            }
            let start = offsets[0].as_u64()?;
            let end = offsets[1].as_u64()?;
            if start > end || end > remaining {
                return None;
            }
            ranges.push((start, end));
        }
        ranges.sort();
        let mut end = 0;
        for (start, next) in ranges {
            if start != end {
                return None;
            }
            end = next;
        }
        if tensors.is_empty() || end != remaining {
            return None;
        }
        return Some(Format::SafeTensors);
    }
    None
}

fn path_inside(path: &Path, root: &Path) -> Result<PathBuf> {
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(root) {
        return fail(format!(
            "Path escapes the selected root: {}",
            path.display()
        ));
    }
    Ok(canonical)
}

fn model_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn bundle_display_name(root: &Path, name: String) -> String {
    // A Hugging Face snapshot directory is a revision, not the model's name.
    // Keep explicit filenames (including quantization variants) unchanged.
    if name == model_name(root)
        && root
            .parent()
            .is_some_and(|p| p.file_name().is_some_and(|n| n == "snapshots"))
    {
        root.parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("models--"))
            .and_then(|n| n.split_once("--"))
            .filter(|(owner, model)| !owner.is_empty() && !model.is_empty())
            .map(|(owner, model)| format!("{owner}/{model}"))
            .unwrap_or(name)
    } else {
        name
    }
}

fn bundle_from(
    root: &Path,
    paths: Vec<PathBuf>,
    format: Format,
    name: String,
    boundary: &Path,
) -> Result<Bundle> {
    let root = root.canonicalize()?;
    let name = bundle_display_name(&root, name);
    let mut files = Vec::new();
    let mut unique = BTreeSet::new();
    let mut paths = paths;
    paths.sort();
    for path in paths {
        let relative = path.strip_prefix(&root)?;
        if !safe_relative(relative) || !unique.insert(relative.to_owned()) {
            return fail("Unsafe or duplicate bundle path");
        }
        path_inside(&path, boundary)?;
        let (hash, bytes) = hash_file(&path)?;
        files.push(Artifact {
            path: relative.to_owned(),
            hash,
            bytes,
            format: format.clone(),
        });
    }
    let entries: Vec<_> = files
        .iter()
        .map(|file| (&file.path, &file.hash, file.bytes))
        .collect();
    let id = hex::encode(Sha256::digest(serde_json::to_vec(&entries)?));
    let bytes = files.iter().map(|file| file.bytes).sum();
    let media = media::identify(&root, &files, &format);
    Ok(Bundle {
        id,
        name,
        format,
        files,
        root,
        bytes,
        source_boundary: Some(boundary.to_owned()),
        provenance: None,
        license: None,
        media,
    })
}

fn checkpoint_format(value: &serde_json::Value) -> Format {
    if value
        .get("quantization")
        .is_some_and(|q| q.get("bits").is_some() && q.get("group_size").is_some())
        || value.get("mlx").is_some()
    {
        Format::Mlx
    } else {
        Format::SafeTensors
    }
}

fn checkpoint_bundle(directory: &Path, boundary: &Path) -> Result<Bundle> {
    let directory = directory.canonicalize()?;
    let config = directory.join("config.json");
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&config)?)?;
    let format = checkpoint_format(&value);
    let mut paths = Vec::new();
    for entry in WalkDir::new(&directory).follow_links(false) {
        let entry = entry?;
        if entry.file_name() == "trainer_state.json" || entry.file_name() == "adapter_config.json" {
            return fail("Training checkpoints and adapters must use Unsloth snapshots; model migration does not preserve training state");
        }
        if entry.path() == directory {
            continue;
        }
        if entry.file_type().is_symlink() {
            path_inside(entry.path(), boundary)?;
        }
        if !entry.path().is_file() {
            continue;
        }
        let path = entry.path();
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(
            extension,
            "json" | "safetensors" | "model" | "txt" | "jinja" | "tiktoken" | "vocab" | "md"
        ) || model_name(path).starts_with("LICENSE")
        {
            paths.push(path.to_owned());
        }
    }
    let weights: Vec<_> = paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "safetensors"))
        .collect();
    if weights.is_empty() || weights.iter().any(|p| format_file(p).is_none()) {
        return fail("Missing or invalid SafeTensors weights");
    }
    for path in &paths {
        if model_name(path).ends_with(".safetensors.index.json") {
            let index: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
            let map = index
                .get("weight_map")
                .and_then(|v| v.as_object())
                .ok_or("Invalid weight map")?;
            for value in map.values() {
                let relative = Path::new(value.as_str().ok_or("Invalid weight map target")?);
                if !safe_relative(relative)
                    || !weights
                        .iter()
                        .any(|file| **file == directory.join(relative))
                {
                    return fail("Missing or unsafe shard target");
                }
            }
        }
    }
    bundle_from(&directory, paths, format, model_name(&directory), boundary)
}

fn split_parts(name: &str) -> Option<(&str, u32, u32)> {
    let base = name.strip_suffix(".gguf")?;
    let (prefix, total) = base.rsplit_once("-of-")?;
    let (prefix, index) = prefix.rsplit_once('-')?;
    Some((prefix, index.parse().ok()?, total.parse().ok()?))
}
pub fn scan(root: &Path) -> Result<Scan> {
    scan_excluding(root, None)
}

fn scan_path_error(path: &Path, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        let guidance = if cfg!(target_os = "macos") {
            "In UMA, use Scan folders → Add folder to select it directly. If macOS still blocks it, allow Universal Models Adapter in System Settings → Privacy & Security → Full Disk Access, then scan again."
        } else {
            "Choose an accessible folder or grant your account read access, then scan again."
        };
        format!("Folder access denied: {}. {guidance}", path.display())
    } else {
        format!("{}: {error}", path.display())
    }
}

fn scan_excluding(root: &Path, excluded: Option<&Path>) -> Result<Scan> {
    progress::phase(format!("Finding model bundles in {}", root.display()));
    let canonical = root.canonicalize().map_err(|e| scan_path_error(root, &e))?;
    let mut models = Vec::new();
    let mut warnings = Vec::new();
    let mut checkpoints = BTreeSet::new();
    let mut standalone = Vec::new();
    let mut pipelines = BTreeSet::new();
    let mut gguf_groups: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for entry in WalkDir::new(&canonical)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            excluded != Some(e.path())
                && (e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
                && !(e.file_type().is_dir()
                    && unsloth::is_training_artifact(e.path())
                    && !media::media_adapter_directory(e.path()))
        })
    {
        let entry = match entry {
            Ok(v) => v,
            Err(e) => {
                warnings.push(match (e.path(), e.io_error()) {
                    (Some(path), Some(error)) => scan_path_error(path, error),
                    _ => e.to_string(),
                });
                continue;
            }
        };
        let path = entry.path();
        if entry.file_type().is_symlink() && path_inside(path, &canonical).is_err() {
            warnings.push(format!(
                "Symbolic link escapes selected folder: {}",
                path.display()
            ));
            continue;
        }
        if !path.is_file() {
            continue;
        }
        if path.file_name().is_some_and(|n| n == "model_index.json") {
            pipelines.insert(path.parent().unwrap().to_owned());
        }
        match format_file(path) {
            Some(Format::Gguf) => {
                if let Some(parent) = path.parent() {
                    gguf_groups
                        .entry(parent.to_owned())
                        .or_default()
                        .push(path.to_owned());
                }
            }
            Some(Format::SafeTensors) => {
                if let Some(parent) = path.parent() {
                    checkpoints.insert(parent.to_owned());
                }
            }
            Some(Format::Checkpoint | Format::Onnx | Format::DrawThings) => {
                standalone.push(path.to_owned())
            }
            _ if path
                .extension()
                .is_some_and(|e| e == "gguf" || e == "safetensors") =>
            {
                warnings.push(format!(
                    "Invalid, incomplete, or tokenizer-only model header: {}",
                    path.display()
                ))
            }
            _ => {}
        }
    }
    for (directory, files) in gguf_groups {
        let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        let mut auxiliary = Vec::new();
        for file in files {
            let name = model_name(&file);
            if name.to_ascii_lowercase().contains("mmproj") {
                auxiliary.push(file);
                continue;
            }
            let group = split_parts(&name)
                .map(|(prefix, _, _)| prefix.to_owned())
                .unwrap_or(name);
            groups.entry(group).or_default().push(file);
        }
        let only = groups.len() == 1;
        for (name, mut files) in groups {
            if let Some((_, _, total)) = split_parts(&model_name(&files[0])) {
                let parts: BTreeSet<_> = files
                    .iter()
                    .filter_map(|f| split_parts(&model_name(f)).map(|(_, i, t)| (i, t)))
                    .collect();
                if total == 0
                    || parts.len() != total as usize
                    || (1..=total).any(|i| !parts.contains(&(i, total)))
                {
                    warnings.push(format!("Incomplete split GGUF: {name}"));
                    continue;
                }
            }
            if only {
                files.extend(auxiliary.iter().cloned());
            }
            match bundle_from(&directory, files, Format::Gguf, name.clone(), &canonical) {
                Ok(m) => models.push(m),
                Err(e) => warnings.push(format!("{name}: {e}")),
            }
        }
        if !only && !auxiliary.is_empty() {
            warnings.push(format!(
                "Multiple GGUF models with unassigned projector files in {}",
                directory.display()
            ));
        }
    }
    for directory in checkpoints {
        if pipelines.iter().any(|p| directory.starts_with(p)) {
            continue;
        }
        let config = media::read_json(&directory.join("config.json"));
        let language = config
            .as_ref()
            .is_some_and(|v| v.get("_class_name").is_none())
            && !media::media_adapter_directory(&directory);
        if !language {
            let entries = fs::read_dir(&directory)?
                .map(|e| e.map(|e| e.path()))
                .collect::<std::io::Result<Vec<_>>>()?;
            let mut indexed = BTreeSet::new();
            for index in entries
                .iter()
                .filter(|p| model_name(p).ends_with(".safetensors.index.json"))
            {
                match media::indexed_bundle(index, &canonical) {
                    Ok(model) => {
                        indexed.extend(model.files.iter().map(|f| model.root.join(&f.path)));
                        models.push(model);
                    }
                    Err(e) => warnings.push(format!("{}: {e}", index.display())),
                }
            }
            for path in entries {
                if !indexed.contains(&path) && format_file(&path) == Some(Format::SafeTensors) {
                    standalone.push(path);
                }
            }
            continue;
        }
        match checkpoint_bundle(&directory, &canonical) {
            Ok(m) => models.push(m),
            Err(e) => warnings.push(format!("{}: {e}", directory.display())),
        }
    }
    for directory in &pipelines {
        if pipelines
            .iter()
            .any(|p| p != directory && directory.starts_with(p))
        {
            continue;
        }
        match media::pipeline_bundle(directory, &canonical) {
            Ok(model) => models.push(model),
            Err(e) => warnings.push(format!(
                "{}: {e} Folder: {}",
                bundle_display_name(directory, model_name(directory)),
                directory.display()
            )),
        }
    }
    for path in standalone {
        if pipelines.iter().any(|p| path.starts_with(p)) {
            continue;
        }
        // Incomplete numbered shards must never be treated as standalone models.
        let name = model_name(&path);
        if name.contains("-of-") && name.ends_with(".safetensors") {
            warnings.push(format!(
                "Use a complete indexed pipeline/checkpoint for shard {name}"
            ));
            continue;
        }
        match media::standalone(&path, &canonical) {
            Ok(model) => models.push(model),
            Err(e) => warnings.push(format!("{}: {e}", path.display())),
        }
    }
    models.sort_by(|a, b| a.root.cmp(&b.root).then(a.name.cmp(&b.name)));
    Ok(Scan { models, warnings })
}

fn db(root: &Path) -> Result<Connection> {
    let path = root.join("catalog.sqlite3");
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("Catalog path is a symbolic link");
    }
    let connection = Connection::open(path)?;
    connection.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS models(id TEXT PRIMARY KEY, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS attachments(id TEXT PRIMARY KEY, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS downloads(id TEXT PRIMARY KEY, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS benchmarks(id TEXT PRIMARY KEY, data TEXT NOT NULL);")?;
    Ok(connection)
}
fn save_job(connection: &Connection, job: &Migration) -> Result<()> {
    connection.execute(
        "INSERT INTO jobs(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![&job.id, serde_json::to_string(job)?],
    )?;
    Ok(())
}
fn job_by_id(connection: &Connection, id: &str) -> Result<Migration> {
    let data: String =
        connection.query_row("SELECT data FROM jobs WHERE id=?1", [id], |row| row.get(0))?;
    Ok(serde_json::from_str(&data)?)
}
fn root_existing(library: &Path) -> Result<PathBuf> {
    let root = library.canonicalize()?;
    if !root.is_dir() {
        return fail("Library must be an existing folder");
    }
    Ok(root)
}
pub fn available_space(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut value = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::statvfs(path.as_ptr(), value.as_mut_ptr()) } != 0 {
            return None;
        }
        let value = unsafe { value.assume_init() };
        Some((value.f_bavail as u64).saturating_mul(value.f_frsize as u64))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                directory: *const u16,
                available: *mut u64,
                total: *mut u64,
                total_free: *mut u64,
            ) -> i32;
        }
        let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        let result = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if result == 0 {
            None
        } else {
            Some(free)
        }
    }
}
fn lock_library(root: &Path) -> Result<File> {
    let path = root.join(".uma.lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("Library lock is a symbolic link");
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // A concurrently spawning process can briefly inherit a lock descriptor
    // before exec closes it. Allow that short contention without bypassing locks.
    for attempt in 0..=20 {
        match lock.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if attempt < 20 => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(_) => return fail("Another model operation is active for this library"),
        }
    }
    Ok(lock)
}
fn safe_store_dir(root: &Path, relative: &Path) -> Result<PathBuf> {
    if !safe_relative(relative) {
        return fail("Invalid library path");
    }
    let mut current = root.to_owned();
    for component in relative.components() {
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return fail("Library path is not a regular directory")
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&current)?,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

pub fn catalog(library: &Path) -> Result<Catalog> {
    let root = root_existing(library)?;
    let connection = db(&root)?;
    let mut statement = connection.prepare("SELECT data FROM models ORDER BY id")?;
    let models = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|r| Ok(serde_json::from_str(&r?)?))
        .collect::<Result<Vec<_>>>()?;
    let mut statement = connection.prepare("SELECT data FROM jobs ORDER BY rowid DESC")?;
    let jobs = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|r| Ok(serde_json::from_str(&r?)?))
        .collect::<Result<Vec<Migration>>>()?;
    let mut statement = connection.prepare("SELECT data FROM attachments ORDER BY rowid DESC")?;
    let attachments = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|r| Ok(serde_json::from_str(&r?)?))
        .collect::<Result<Vec<_>>>()?;
    let model_uses = media::model_uses(&root, &models)?;
    Ok(Catalog {
        model_uses,
        models,
        backup_bytes: guided::backup_bytes(&jobs)
            .saturating_add(optimization::retirement_backup_bytes(&root)?),
        jobs,
        attachments,
    })
}

pub fn preview(library: &Path, model: &Bundle) -> Result<Migration> {
    let root = root_existing(library)?;
    let actual = recheck_model(&root, model)?;
    plan_migration(&root, actual, Vec::new())
}

fn recheck_model(root: &Path, model: &Bundle) -> Result<Bundle> {
    let source_root = model.root.canonicalize()?;
    if source_root
        .ancestors()
        .any(|p| unsloth::is_training_artifact(p) && !media::media_adapter_directory(p))
    {
        return fail("Use independent Unsloth snapshots for training checkpoints and adapters");
    }
    if source_root.starts_with(root) || model.files.is_empty() {
        return fail("Select a nonempty model outside the library");
    }
    // Rebuild identity from on-disk files, never trust stale UI metadata.
    let boundary = model
        .source_boundary
        .as_ref()
        .unwrap_or(&source_root)
        .canonicalize()?;
    if !source_root.starts_with(&boundary) {
        return fail("Model folder escapes scan boundary");
    }
    if model.media.is_some() {
        let actual = if source_root.join("model_index.json").is_file() {
            media::pipeline_bundle(&source_root, &boundary)?
        } else if model.format == Format::Gguf {
            let mut paths = Vec::new();
            for f in &model.files {
                if !safe_relative(&f.path)
                    || format_file(&source_root.join(&f.path)) != Some(Format::Gguf)
                {
                    return fail("Invalid media GGUF bundle");
                }
                paths.push(source_root.join(&f.path));
            }
            bundle_from(
                &source_root,
                paths,
                model.format.clone(),
                model.name.clone(),
                &boundary,
            )?
        } else if model.name.ends_with(".safetensors.index.json") {
            if !safe_relative(Path::new(&model.name)) {
                return fail("Unsafe index name");
            }
            media::indexed_bundle(&source_root.join(&model.name), &boundary)?
        } else if source_root.join("config.json").is_file()
            && !source_root.join(&model.name).is_file()
        {
            checkpoint_bundle(&source_root, &boundary)?
        } else {
            if !safe_relative(Path::new(&model.name))
                || Path::new(&model.name).components().count() != 1
            {
                return fail("Unsafe media asset name");
            }
            media::standalone(&source_root.join(&model.name), &boundary)?
        };
        if actual.id != model.id {
            return fail("Media asset changed since scan; scan again");
        }
        return Ok(actual);
    }
    let actual = match model.format {
        Format::Gguf => {
            let paths = model
                .files
                .iter()
                .map(|file| source_root.join(&file.path))
                .collect::<Vec<_>>();
            if paths
                .iter()
                .any(|file| format_file(file) != Some(Format::Gguf))
            {
                return fail("Invalid GGUF bundle");
            }
            bundle_from(
                &source_root,
                paths,
                Format::Gguf,
                model.name.clone(),
                &boundary,
            )?
        }
        _ => checkpoint_bundle(&source_root, &boundary)?,
    };
    if actual.id != model.id {
        return fail("Model changed since scan; scan again");
    }
    Ok(actual)
}

fn plan_migration(
    root: &Path,
    actual: Bundle,
    copies: Vec<guided::ModelCopy>,
) -> Result<Migration> {
    let id = uuid::Uuid::new_v4().to_string();
    let mut entries = Vec::new();
    let mut already = 0;
    let mut temporary = 0;
    let mut new_hashes = BTreeSet::new();
    let mut stored = BTreeMap::new();
    let mut source_paths = BTreeSet::new();
    let mut mappings = BTreeSet::new();
    let mut verification = BTreeMap::<String, BTreeSet<PathBuf>>::new();
    let guided = !copies.is_empty();
    for (model, apps) in std::iter::once((&actual, &[][..]))
        .filter(|_| !guided)
        .chain(
            copies
                .iter()
                .map(|copy| (&copy.model, copy.apps.as_slice())),
        )
    {
        let boundary = model.source_boundary.as_deref().unwrap_or(&model.root);
        for artifact in &model.files {
            let source = path_inside(&model.root.join(&artifact.path), boundary)?;
            if source.starts_with(root) {
                return fail("Source resolves into the central library");
            }
            for app in apps {
                verification
                    .entry(app.clone())
                    .or_default()
                    .insert(model.root.join(&artifact.path));
            }
            let target = if model.id == actual.id {
                &artifact.path
            } else {
                &actual
                    .files
                    .iter()
                    .find(|file| file.hash == artifact.hash)
                    .ok_or("Copy has different content")?
                    .path
            };
            let destination = root.join("models").join(&actual.id).join(target);
            if !mappings.insert((source.clone(), destination.clone())) {
                continue;
            }
            let object = root.join("objects").join(&artifact.hash);
            let shared = *stored
                .entry(&artifact.hash)
                .or_insert_with(|| object.is_file() && verified(&object, &artifact.hash));
            if shared {
                already += artifact.bytes;
            } else if new_hashes.insert(&artifact.hash) {
                temporary += artifact.bytes;
            }
            if (guided || shared) && !same_file::is_same_file(&source, &object).unwrap_or(false) {
                source_paths.insert(source.clone());
            }
            let backup = source.with_file_name(format!(".uma-{id}-{}", entries.len()));
            entries.push(Mapping {
                source,
                destination,
                backup,
                hash: artifact.hash.clone(),
                bytes: artifact.bytes,
                state: "planned".into(),
                replaced: false,
            });
        }
    }
    let potential = guided::estimate_release(&source_paths);
    let job = Migration {
        id,
        root: root.to_owned(),
        model_folder: None,
        logical_bytes: entries.iter().map(|entry| entry.bytes).sum(),
        already_stored_bytes: already,
        temporary_bytes: temporary,
        potential_reclaim_bytes: if guided {
            potential.saturating_sub(temporary)
        } else {
            potential
        },
        available_before: available_space(root),
        available_after: None,
        verification: verification
            .into_iter()
            .map(|(app, paths)| guided::Verification {
                app,
                paths,
                confirmed: false,
            })
            .collect(),
        allocation: Some(guided::Allocation::default()),
        model: actual,
        entries,
        state: "preview".into(),
    };
    save_job(&db(&job.root)?, &job)?;
    Ok(job)
}

fn verified(path: &Path, hash: &str) -> bool {
    hash_file(path).is_ok_and(|(value, _)| value == hash)
}

fn ensure_payload(root: &Path, entry: &Mapping) -> Result<()> {
    let parent = entry
        .destination
        .parent()
        .ok_or("Missing destination parent")?;
    safe_store_dir(root, parent.strip_prefix(root)?)?;
    if entry.destination.exists() {
        if fs::symlink_metadata(&entry.destination)?
            .file_type()
            .is_symlink()
            || !verified(&entry.destination, &entry.hash)
        {
            return fail("Destination has unexpected contents");
        }
        return Ok(());
    }
    let objects = safe_store_dir(root, Path::new("objects"))?;
    let object = objects.join(&entry.hash);
    if object.exists() {
        if fs::symlink_metadata(&object)?.file_type().is_symlink()
            || !verified(&object, &entry.hash)
        {
            return fail("Object integrity check failed");
        }
    } else {
        let stage = objects.join(format!(".stage-{}", uuid::Uuid::new_v4()));
        let mut input = File::open(&entry.source)?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&stage)?;
        let result = (|| -> Result<()> {
            progress::copy(&mut input, &mut output, &entry.source, entry.bytes)?;
            output.sync_all()?;
            if !verified(&stage, &entry.hash) {
                return fail("Copy integrity check failed");
            }
            fs::hard_link(&stage, &object)?;
            Ok(())
        })();
        drop(output);
        let _ = fs::remove_file(&stage);
        result?;
    }
    fs::hard_link(&object, &entry.destination)?;
    if !verified(&entry.destination, &entry.hash) {
        return fail("Shared destination verification failed");
    }
    Ok(())
}

/// Stage and replace source paths with hard links. Backups remain until the user confirms engine inference.
pub fn apply(library: &Path, id: &str) -> Result<Migration> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut job = job_by_id(&connection, id)?;
    if !matches!(job.state.as_str(), "preview" | "applying") {
        return fail("Job is not pending");
    }
    if job
        .entries
        .iter()
        .any(|entry| entry.source.ancestors().any(unsloth::is_training_artifact))
    {
        return fail("A migration source now contains training state; preserve its originals and use an independent Unsloth snapshot");
    }
    if job.state == "preview"
        && available_space(&root).is_some_and(|space| space < job.temporary_bytes)
    {
        return fail(
            "Insufficient free space for verified staging. Choose a larger library volume.",
        );
    }
    if job.state == "preview" {
        let sources: BTreeSet<_> = job.entries.iter().map(|entry| &entry.source).collect();
        let mut statement = connection.prepare("SELECT data FROM jobs WHERE id <> ?1")?;
        for row in statement.query_map([id], |row| row.get::<_, String>(0))? {
            let other: Migration = serde_json::from_str(&row?)?;
            if matches!(
                other.state.as_str(),
                "applying"
                    | "awaiting_verification"
                    | "finalizing"
                    | "rolling_back"
                    | "undoing_complete"
            ) && other
                .entries
                .iter()
                .any(|entry| sources.contains(&entry.source))
            {
                return fail("Finish the active migration for these model paths first");
            }
        }
    }
    job.state = "applying".into();
    save_job(&connection, &job)?;
    for index in 0..job.entries.len() {
        let item = job.entries[index].clone();
        if item.state == "linked" {
            continue;
        }
        if !verified(&item.source, &item.hash) && !verified(&item.backup, &item.hash) {
            return fail("Original changed or disappeared; restore or rescan");
        }
        let object = root.join("objects").join(&item.hash);
        if !object.exists() && !item.destination.exists() {
            if let Some(allocation) = &mut job.allocation {
                allocation.staging_entry = Some(index);
                save_job(&connection, &job)?;
            }
        }
        ensure_payload(&root, &item)?;
        if let Some(allocation) = &mut job.allocation {
            if allocation.staging_entry == Some(index) {
                match guided::file_allocation(&object) {
                    Some((bytes, _)) => allocation.staged_bytes += bytes,
                    None => allocation.unavailable = true,
                }
                allocation.staging_entry = None;
                save_job(&connection, &job)?;
            }
        }
        if !item.backup.exists()
            && same_file::is_same_file(&item.source, &item.destination).unwrap_or(false)
        {
            job.entries[index].state = "linked".into();
            save_job(&connection, &job)?;
            continue;
        }
        let link_stage = item.backup.with_extension("link");
        // Test the link before renaming the original. Cross-volume/permission failures leave it untouched.
        if !link_stage.exists()
            && !same_file::is_same_file(&item.source, &item.destination).unwrap_or(false)
        {
            make_reference(&item.destination, &link_stage)
                .map_err(|e| format!("Cannot create a model reference on this volume (Windows may require Developer Mode): {e}"))?;
        }
        if link_stage.exists() && !same_file::is_same_file(&link_stage, &item.destination)? {
            return fail("Unexpected link staging file");
        }
        if !item.backup.exists() {
            if !verified(&item.source, &item.hash) {
                return fail("Source verification failed");
            }
            fs::rename(&item.source, &item.backup)?;
        }
        if !item.source.exists() {
            fs::rename(&link_stage, &item.source)?;
        }
        if !same_file::is_same_file(&item.source, &item.destination)?
            || !verified(&item.source, &item.hash)
            || !verified(&item.backup, &item.hash)
        {
            return fail("Shared path or backup verification failed");
        }
        if link_stage.exists() {
            fs::remove_file(&link_stage)?;
        }
        job.entries[index].state = "linked".into();
        job.entries[index].replaced = true;
        save_job(&connection, &job)?;
    }
    job.model.root = job
        .model_folder
        .clone()
        .unwrap_or_else(|| root.join("models").join(&job.model.id));
    job.model.source_boundary = Some(root.clone());
    connection.execute(
        "INSERT INTO models(id,data) VALUES (?1,?2) ON CONFLICT(id) DO NOTHING",
        params![&job.model.id, serde_json::to_string(&job.model)?],
    )?;
    job.state = "awaiting_verification".into();
    save_job(&connection, &job)?;
    Ok(job)
}

pub fn finalize(library: &Path, id: &str) -> Result<Migration> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut job = job_by_id(&connection, id)?;
    if !matches!(job.state.as_str(), "awaiting_verification" | "finalizing") {
        return fail("Job is not ready for verified cleanup");
    }
    if job.verification.iter().any(|check| !check.confirmed) {
        return fail("Confirm successful inference in each application before releasing backups");
    }
    media::require_dependency_validation(&root, &job.model)?;
    let sources: BTreeSet<_> = job
        .entries
        .iter()
        .filter_map(|entry| entry.source.canonicalize().ok())
        .collect();
    for path in job.verification.iter().flat_map(|check| &check.paths) {
        if !path
            .canonicalize()
            .is_ok_and(|resolved| sources.contains(&resolved))
        {
            return fail(
                "An application model path changed; restore the verified path before cleanup",
            );
        }
    }
    for entry in &job.entries {
        if !same_file::is_same_file(&entry.destination, &entry.source).unwrap_or(false)
            || !verified(&entry.destination, &entry.hash)
            || !verified(&entry.source, &entry.hash)
        {
            return fail("Source and shared content must be verified before cleanup");
        }
    }
    job.state = "finalizing".into();
    save_job(&connection, &job)?;
    for index in 0..job.entries.len() {
        let entry = &job.entries[index];
        let backup_exists = entry.backup.try_exists()?;
        if backup_exists {
            if !verified(&entry.backup, &entry.hash) {
                return fail("Backup changed; cleanup stopped");
            }
            if let Some(allocation) = &mut job.allocation {
                let bytes = match guided::file_allocation(&entry.backup) {
                    Some((bytes, 1)) => bytes,
                    Some(_) => 0,
                    None => {
                        allocation.unavailable = true;
                        0
                    }
                };
                allocation.pending_removal = Some((index, bytes));
                save_job(&connection, &job)?;
            }
            fs::remove_file(&entry.backup)?;
        }
        if let Some(allocation) = &mut job.allocation {
            if let Some((pending_index, bytes)) = allocation.pending_removal {
                if pending_index == index {
                    allocation.released_bytes += bytes;
                    allocation.pending_removal = None;
                    save_job(&connection, &job)?;
                }
            }
        }
    }
    job.available_after = available_space(&root);
    job.state = "complete".into();
    save_job(&connection, &job)?;
    Ok(job)
}

pub fn rollback(library: &Path, id: &str) -> Result<Migration> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut job = job_by_id(&connection, id)?;
    if matches!(job.state.as_str(), "complete" | "undoing_complete") {
        let needed: u64 = job
            .entries
            .iter()
            .filter(|e| e.replaced && e.state != "restored")
            .map(|e| e.bytes)
            .sum();
        if available_space(&root).is_some_and(|space| space < needed) {
            return fail("Insufficient space to restore independent copies");
        }
        job.state = "undoing_complete".into();
        save_job(&connection, &job)?;
        for index in 0..job.entries.len() {
            let entry = job.entries[index].clone();
            if !entry.replaced || entry.state == "restored" {
                continue;
            }
            if !verified(&entry.destination, &entry.hash) || !verified(&entry.source, &entry.hash) {
                return fail("Shared or original path changed, cannot undo safely");
            }
            if same_file::is_same_file(&entry.source, &entry.destination)? {
                let staged = entry.backup.with_extension("undo");
                if staged.exists() {
                    if fs::symlink_metadata(&staged)?.file_type().is_symlink() {
                        return fail("Unsafe staged undo path");
                    }
                    if !verified(&staged, &entry.hash) {
                        fs::remove_file(&staged)?;
                    }
                }
                if !staged.exists() {
                    let mut input = File::open(&entry.destination)?;
                    let mut output = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&staged)?;
                    progress::copy(&mut input, &mut output, &entry.destination, entry.bytes)?;
                    output.sync_all()?;
                    drop(output);
                }
                if !verified(&staged, &entry.hash)
                    || !same_file::is_same_file(&entry.source, &entry.destination)?
                {
                    return fail("Undo verification failed");
                }
                fs::rename(&staged, &entry.source)?;
            }
            if !verified(&entry.source, &entry.hash) {
                return fail("Restored copy failed verification");
            }
            job.entries[index].state = "restored".into();
            save_job(&connection, &job)?;
        }
        job.state = "rolled_back".into();
        save_job(&connection, &job)?;
        return Ok(job);
    }
    if job.state == "finalizing" {
        return fail("Finish verified cleanup before restoring independent copies");
    }
    job.state = "rolling_back".into();
    save_job(&connection, &job)?;
    for item in job.entries.iter().rev() {
        let link_stage = item.backup.with_extension("link");
        if link_stage.exists()
            && same_file::is_same_file(&link_stage, &item.destination).unwrap_or(false)
        {
            fs::remove_file(&link_stage)?;
        }
        if item.backup.exists() {
            if !verified(&item.backup, &item.hash) {
                return fail("Backup changed; preserve all files for manual repair");
            }
            if item.source.exists() {
                if !verified(&item.source, &item.hash) {
                    return fail("Source changed; preserve all files for manual repair");
                }
                fs::remove_file(&item.source)?;
            }
            fs::rename(&item.backup, &item.source)?;
        }
    }
    job.state = "rolled_back".into();
    save_job(&connection, &job)?;
    Ok(job)
}

pub fn engines() -> Vec<Engine> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    let ollama = std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".ollama/models"));
    let lm = home.join(".lmstudio/models");
    let hf = unsloth::huggingface_root(&home);
    let specs = [
        (
            "lmstudio",
            "LM Studio",
            Some(lm),
            "GGUF; MLX on supported Apple Silicon",
        ),
        (
            "ollama",
            "Ollama",
            Some(ollama),
            "GGUF blobs; transformed imports may use extra storage",
        ),
        ("llamacpp", "llama.cpp", None, "Direct GGUF path"),
        ("koboldcpp", "KoboldCpp", None, "Direct GGUF path"),
        (
            "unsloth",
            "Unsloth Desktop / Studio",
            Some(hf.clone()),
            "GGUF, compatible SafeTensors and Apple Silicon MLX. Add the central library under On Device → Custom folders. Manage training artifacts in Unsloth checkpoints.",
        ),
        (
            "vllm",
            "vLLM",
            Some(hf.clone()),
            "SafeTensors; conditional GGUF/runtime",
        ),
        (
            "transformers",
            "Transformers",
            Some(hf.clone()),
            "Complete compatible SafeTensors checkpoint",
        ),
        (
            "mlx",
            "MLX-LM",
            Some(hf),
            "MLX checkpoint on compatible hardware",
        ),
    ];
    let mut result: Vec<Engine> = specs
        .into_iter()
        .map(|(id, name, root, note)| {
            let mut roots = root.iter().cloned().collect::<Vec<_>>();
            if id == "unsloth" {
                roots.extend(unsloth::suggested_roots());
                roots.sort();
                roots.dedup();
            }
            let scan_roots = roots.into_iter().filter(|p| p.is_dir()).collect::<Vec<_>>();
            Engine {
                id: id.into(),
                name: name.into(),
                detected: !scan_roots.is_empty(),
                root: scan_roots.first().cloned().or(root),
                scan_roots,
                note: note.into(),
            }
        })
        .collect();
    result.extend(media::apps::discovered(&home).into_iter().map(|app| Engine {
        id: app.id, name: app.name, detected: app.installed, root: app.folders.iter().find(|f| f.exists).map(|f| f.path.clone()),
        scan_roots: app.folders.into_iter().filter(|f| f.exists).map(|f| f.path).collect(),
        note: "Media assets: use Media models for role/family checks, native integration, and generation verification".into(),
    }));
    result
}

pub fn compatibility(format: &Format) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for engine in engines() {
        let status = match (&engine.id[..], format) {
            ("lmstudio" | "llamacpp" | "koboldcpp" | "ollama", Format::Gguf) => "candidate",
            ("vllm", Format::Gguf) => "conditional",
            ("unsloth", Format::Gguf | Format::SafeTensors) => "candidate",
            ("unsloth", Format::Mlx) => "conditional",
            ("vllm" | "transformers", Format::SafeTensors) => "candidate",
            ("lmstudio" | "mlx", Format::Mlx)
                if cfg!(target_os = "macos") && cfg!(target_arch = "aarch64") =>
            {
                "candidate"
            }
            ("ollama", Format::SafeTensors | Format::Mlx) => "conversion_required",
            _ => "unsupported",
        };
        map.insert(engine.id, status.into());
    }
    map
}

pub mod benchmark;
pub mod companion;
pub mod download;
pub mod guided;
pub mod hardware;
mod health;
pub mod media;
pub mod optimization;
pub mod playground;
pub mod progress;
pub mod unsloth;
pub use health::{inspect_health, inspect_model_health, repair_reference, Health, ReferenceRepair};

fn store_attachment(connection: &Connection, attachment: &Attachment) -> Result<()> {
    connection.execute("INSERT INTO attachments(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![&attachment.id,serde_json::to_string(attachment)?])?;
    Ok(())
}
fn attachment_by_id(connection: &Connection, id: &str) -> Result<Attachment> {
    let data: String =
        connection.query_row("SELECT data FROM attachments WHERE id=?1", [id], |row| {
            row.get(0)
        })?;
    Ok(serde_json::from_str(&data)?)
}
/// Prepare explicit engine-folder references without modifying consumer paths.
pub fn plan_attachment(library: &Path, model_id: &str, destination: &Path) -> Result<Attachment> {
    let root = root_existing(library)?;
    let target = root_existing(destination)?;
    if target.starts_with(&root) || root.starts_with(&target) {
        return fail("Choose an engine folder distinct from the library");
    }
    let model = catalog(&root)?
        .models
        .into_iter()
        .find(|m| m.id == model_id)
        .ok_or("Model not found")?;
    let mut entries = Vec::new();
    for file in &model.files {
        if !safe_relative(&file.path) {
            return fail("Unsafe file path");
        }
        let shared = model.root.join(&file.path);
        path_inside(&shared, &root)?;
        if !verified(&shared, &file.hash) {
            return fail("Shared model failed verification");
        }
        let path = target.join(&file.path);
        let owned = match fs::symlink_metadata(&path) {
            Ok(_) if same_file::is_same_file(&path, &shared).unwrap_or(false) => false,
            Ok(_) => return fail(format!("Target already exists: {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => return Err(e.into()),
        };
        entries.push(AttachmentFile {
            shared,
            target: path,
            hash: file.hash.clone(),
            owned,
            state: "planned".into(),
        });
    }
    let attachment = Attachment {
        id: uuid::Uuid::new_v4().to_string(),
        model_id: model.id,
        model_name: model.name,
        root: target,
        entries,
        state: "preview".into(),
    };
    store_attachment(&db(&root)?, &attachment)?;
    Ok(attachment)
}
fn make_reference(source: &Path, target: &Path) -> Result<&'static str> {
    if fs::hard_link(source, target).is_ok() {
        return Ok("hard_link");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(source, target)?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(source, target)?;
    Ok("symbolic_link")
}
pub fn apply_attachment(library: &Path, id: &str) -> Result<Attachment> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut attachment = attachment_by_id(&connection, id)?;
    if attachment.state == "detached" {
        return fail("Create a fresh attachment after detaching");
    }
    if attachment.root.canonicalize()? != attachment.root {
        return fail("Engine folder changed");
    }
    attachment.state = "applying".into();
    store_attachment(&connection, &attachment)?;
    for index in 0..attachment.entries.len() {
        let entry = attachment.entries[index].clone();
        path_inside(&entry.shared, &root)?;
        if !verified(&entry.shared, &entry.hash) {
            return fail("Shared model failed verification");
        }
        let parent = entry.target.parent().ok_or("Missing target parent")?;
        if parent != attachment.root {
            safe_store_dir(&attachment.root, parent.strip_prefix(&attachment.root)?)?;
        }
        let state = match fs::symlink_metadata(&entry.target) {
            Ok(m) if same_file::is_same_file(&entry.shared, &entry.target).unwrap_or(false) => {
                if m.file_type().is_symlink() {
                    "symbolic_link"
                } else {
                    "hard_link"
                }
            }
            Ok(_) => return fail("Conflicting engine file; no existing file was replaced"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                make_reference(&entry.shared, &entry.target)?
            }
            Err(e) => return Err(e.into()),
        };
        if !same_file::is_same_file(&entry.shared, &entry.target)? {
            return fail("File reference verification failed");
        }
        attachment.entries[index].state = state.into();
        store_attachment(&connection, &attachment)?;
    }
    attachment.state = "attached".into();
    store_attachment(&connection, &attachment)?;
    Ok(attachment)
}
pub fn detach(library: &Path, id: &str) -> Result<Attachment> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut attachment = attachment_by_id(&connection, id)?;
    if attachment.root.canonicalize()? != attachment.root {
        return fail("Engine folder changed");
    }
    for entry in &attachment.entries {
        if !entry.owned || entry.state == "planned" {
            continue;
        }
        if let Some(parent) = entry.target.parent() {
            if parent.canonicalize()? != parent {
                return fail("Reference parent changed");
            }
        }
        if entry.target.symlink_metadata().is_ok() {
            let meta = fs::symlink_metadata(&entry.target)?;
            let matches = if meta.file_type().is_symlink() {
                fs::read_link(&entry.target)? == entry.shared
            } else {
                same_file::is_same_file(&entry.target, &entry.shared).unwrap_or(false)
            };
            if !matches {
                return fail("Engine file changed; preserve it for manual review");
            }
            fs::remove_file(&entry.target)?;
        }
    }
    attachment.state = "detached".into();
    store_attachment(&connection, &attachment)?;
    Ok(attachment)
}
