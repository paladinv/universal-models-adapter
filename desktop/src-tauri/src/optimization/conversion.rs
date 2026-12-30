use super::*;
use std::{
    io::{Read, Seek, SeekFrom},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const WORKER: &str = include_str!("worker.py");
pub(super) const LLAMA_COMMIT: &str = "7b923e60af99239b876f33c192b736623ab573cf";

fn u32le(file: &mut File) -> Result<u32> {
    let mut b = [0; 4];
    file.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn u64le(file: &mut File) -> Result<u64> {
    let mut b = [0; 8];
    file.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}
fn string(file: &mut File) -> Result<String> {
    let size = u64le(file)?;
    if size > 1024 * 1024 {
        return fail("Oversized GGUF string");
    }
    let mut b = vec![0; size as usize];
    file.read_exact(&mut b)?;
    Ok(String::from_utf8(b)?)
}
fn skip(file: &mut File, kind: u32, depth: u8) -> Result<()> {
    if depth > 4 {
        return fail("Nested GGUF metadata is too deep");
    }
    let bytes = match kind {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4 | 5 | 6 => 4,
        10..=12 => 8,
        8 => {
            string(file)?;
            return Ok(());
        }
        9 => {
            let ty = u32le(file)?;
            let count = u64le(file)?;
            if count > 1_000_000 {
                return fail("GGUF metadata array is too large");
            }
            for _ in 0..count {
                skip(file, ty, depth + 1)?;
            }
            return Ok(());
        }
        _ => return fail("Unknown GGUF metadata type"),
    };
    file.seek(SeekFrom::Current(bytes))?;
    Ok(())
}
pub(super) fn gguf_labels(path: &Path) -> Result<BTreeMap<String, String>> {
    let mut file = File::open(path)?;
    let mut magic = [0; 4];
    file.read_exact(&mut magic)?;
    if &magic != b"GGUF" || !matches!(u32le(&mut file)?, 2 | 3) {
        return fail("Invalid GGUF header");
    }
    u64le(&mut file)?;
    let fields = u64le(&mut file)?;
    if fields > 100_000 {
        return fail("Too many GGUF metadata fields");
    }
    let mut labels = BTreeMap::new();
    for _ in 0..fields {
        let key = string(&mut file)?;
        let kind = u32le(&mut file)?;
        if kind == 8
            && matches!(
                key.as_str(),
                "general.name" | "general.author" | "general.url" | "general.source.url"
            )
        {
            labels.insert(key, string(&mut file)?);
        } else {
            skip(&mut file, kind, 0)?;
        }
    }
    Ok(labels)
}
fn gguf_properties(path: &Path) -> Result<(bool, String)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(8))?;
    let tensors = u64le(&mut file)?;
    let fields = u64le(&mut file)?;
    if tensors == 0 || tensors > 200_000 || fields > 100_000 {
        return fail("Unverified GGUF structure");
    }
    let mut architecture = String::new();
    for _ in 0..fields {
        let key = string(&mut file)?;
        let kind = u32le(&mut file)?;
        if key == "general.architecture" && kind == 8 {
            architecture = string(&mut file)?;
        } else {
            skip(&mut file, kind, 0)?;
        }
    }
    let mut float = true;
    for _ in 0..tensors {
        string(&mut file)?;
        let dimensions = u32le(&mut file)?;
        if dimensions > 4 {
            return fail("Invalid GGUF tensor dimensions");
        }
        file.seek(SeekFrom::Current(i64::from(dimensions) * 8))?;
        float &= matches!(u32le(&mut file)?, 0 | 1 | 30);
        u64le(&mut file)?;
    }
    Ok((float, architecture))
}
pub(super) fn properties(model: &Bundle) -> (bool, bool, String) {
    if model.format == Format::Gguf {
        let multimodal = model
            .files
            .iter()
            .any(|f| f.path.to_string_lossy().to_lowercase().contains("mmproj"));
        let result = model
            .files
            .iter()
            .filter(|f| !f.path.to_string_lossy().to_lowercase().contains("mmproj"))
            .map(|f| gguf_properties(&model.root.join(&f.path)))
            .collect::<Result<Vec<_>>>();
        return match result {
            Ok(v) => (
                !v.is_empty() && v.iter().all(|v| v.0),
                multimodal,
                v.first().map(|v| v.1.clone()).unwrap_or_default(),
            ),
            Err(_) => (false, multimodal, "Unverified GGUF metadata".into()),
        };
    }
    let config = fs::read(model.root.join("config.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .unwrap_or(Value::Null);
    let architecture = config["model_type"]
        .as_str()
        .unwrap_or("unknown")
        .to_owned();
    let multimodal = [
        "vision_config",
        "audio_config",
        "audio_encoder",
        "image_token_index",
        "vision_tower",
    ]
    .iter()
    .any(|k| config.get(k).is_some())
        || architecture.contains("vl")
        || architecture.contains("llava")
        || architecture.contains("omni");
    let mut floating =
        config.get("quantization").is_none() && config.get("quantization_config").is_none();
    let mut weights = 0;
    for weight in model
        .files
        .iter()
        .filter(|f| f.path.extension().is_some_and(|e| e == "safetensors"))
    {
        let checked = (|| -> Result<bool> {
            let mut file = File::open(model.root.join(&weight.path))?;
            let size = u64le(&mut file)?;
            if size > 100_000_000 {
                return fail("Oversized tensor header");
            }
            let mut header = vec![0; size as usize];
            file.read_exact(&mut header)?;
            let header: Value = serde_json::from_slice(&header)?;
            Ok(header.as_object().is_some_and(|t| {
                t.iter()
                    .filter(|(k, _)| *k != "__metadata__")
                    .all(|(_, v)| {
                        matches!(v["dtype"].as_str(), Some("F16" | "F32" | "BF16" | "F64"))
                    })
            }))
        })();
        floating &= checked.unwrap_or(false);
        weights += 1;
    }
    (floating && weights > 0, multimodal, architecture)
}

pub(super) fn read_log(path: &Path) -> String {
    read_since(path, 0)
}
fn read_since(path: &Path, offset: u64) -> String {
    (|| -> Result<String> {
        let mut f = File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(offset.max(len.saturating_sub(32 * 1024))))?;
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        Ok(String::from_utf8_lossy(&data).into_owned())
    })()
    .unwrap_or_default()
}
fn terminate(child: &mut std::process::Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}
pub(super) fn command_output(
    executable: &Path,
    args: &[String],
    work: &Path,
    cancel: &AtomicBool,
    offline: bool,
) -> Result<(bool, String)> {
    crate::progress::phase(format!(
        "Running {} · waiting for tool output",
        executable.file_name().unwrap_or_default().to_string_lossy()
    ));
    if !executable.is_file() {
        return fail(format!("Executable not found: {}", executable.display()));
    }
    let log_path = work.join("run.log");
    if fs::symlink_metadata(&log_path).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("Unsafe execution log");
    }
    let log_offset = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let mut cmd = Command::new(std::path::absolute(executable)?);
    cmd.args(args)
        .current_dir(work)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    if offline {
        cmd.env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .env("HF_DATASETS_OFFLINE", "1");
    }
    cmd.env_remove("HF_TOKEN")
        .env_remove("HUGGING_FACE_HUB_TOKEN")
        .env("PYTHONUNBUFFERED", "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd.spawn()?;
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(24 * 3600) {
            terminate(&mut child);
            return fail("Execution interrupted; original models are retained. Resume restarts an incomplete conversion.");
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status.success(), read_since(&log_path, log_offset))),
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                terminate(&mut child);
                return Err(e.into());
            }
        }
    }
}
pub(super) fn command(
    executable: &Path,
    args: &[String],
    work: &Path,
    cancel: &AtomicBool,
    offline: bool,
) -> Result<String> {
    let (ok, output) = command_output(executable, args, work, cancel, offline)?;
    if !ok {
        return fail(format!("Tool failed. {}", output));
    }
    Ok(output)
}
fn managed_dir(plan: &Plan, profile: &str) -> PathBuf {
    plan.library.join("optimization-tools").join(profile)
}
fn python_in(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "venv/Scripts/python.exe"
    } else {
        "venv/bin/python"
    })
}
fn python(plan: &Plan, profile: &str) -> Result<PathBuf> {
    let managed = managed_dir(plan, profile);
    let path = python_in(&managed);
    if managed.join("ready.json").is_file() && path.is_file() {
        return Ok(path);
    }
    plan.tools
        .python
        .clone()
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            "Select an installed Python interpreter or enable the matching managed tool setup"
                .into()
        })
}
fn worker(
    plan: &Plan,
    action: &Action,
    python: &Path,
    request: Value,
    cancel: &AtomicBool,
    offline: bool,
) -> Result<()> {
    let work = working_dir(plan, action)?;
    let script = work.join("worker.py");
    let input = work.join("request.json");
    for file in [&script, &input] {
        if fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
            return fail("Unsafe worker path");
        }
    }
    fs::write(&script, WORKER)?;
    fs::write(&input, serde_json::to_vec(&request)?)?;
    command(
        python,
        &[
            "-I".into(),
            script.to_string_lossy().into(),
            input.to_string_lossy().into(),
        ],
        &work,
        cancel,
        offline,
    )?;
    Ok(())
}
pub(super) fn setup(plan: &Plan, action: &Action, cancel: &AtomicBool) -> Result<()> {
    let profile = action.settings.recipe.as_str();
    if !matches!(profile, "gguf" | "merge" | "mlx" | "mlx_vlm") {
        return fail("Unknown managed tool profile");
    }
    if profile.starts_with("mlx") && !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64")) {
        return fail("This managed MLX profile requires Apple Silicon");
    }
    let dir = safe_store_dir(
        &plan.library,
        &PathBuf::from("optimization-tools").join(profile),
    )?;
    let _guard = {
        let p = dir.join("setup.lock");
        if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            return fail("Unsafe tool lock");
        }
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(p)?;
        f.try_lock().map_err(|_| "Tool setup is already active")?;
        f
    };
    let py = plan
        .tools
        .python
        .as_ref()
        .ok_or("Select a base Python interpreter for managed setup")?;
    worker(
        plan,
        action,
        py,
        json!({"operation":"setup","profile":profile,"directory":dir,"llama_commit":LLAMA_COMMIT}),
        cancel,
        false,
    )
}

pub(super) fn run(plan: &Plan, action: &Action, cancel: &AtomicBool) -> Result<Bundle> {
    let model = if action.kind == "merge" {
        plan.models
            .iter()
            .find(|m| m.key == action.settings.base_key)
            .ok_or("Choose the original base")?
            .bundle()
            .clone()
    } else {
        resolved_model(plan, action)?
    };
    validate_bundle(&model)?;
    if !properties(&model).0 {
        return fail(
            "Unverified or quantized input precision; a full-precision source is required",
        );
    }
    let modality = properties(&model).1;
    let prof = profile(action, model_for_action(plan, action));
    let py = python(
        plan,
        if action.kind == "merge" {
            "merge"
        } else if action.settings.recipe.starts_with("mlx") && modality {
            "mlx_vlm"
        } else {
            prof
        },
    )?;
    let work = working_dir(plan, action)?;
    let output = work.join("output");
    if fs::symlink_metadata(&output).is_ok_and(|m| m.file_type().is_symlink()) {
        return fail("Unsafe conversion output");
    }
    let managed = managed_dir(plan, "gguf");
    let converter = plan.tools.converter.clone().or_else(|| {
        managed
            .join("llama.cpp/convert_hf_to_gguf.py")
            .is_file()
            .then(|| managed.join("llama.cpp/convert_hf_to_gguf.py"))
    });
    let quantizer = plan.tools.quantizer.clone().or_else(|| {
        [
            managed.join("llama.cpp/build/bin/llama-quantize"),
            managed.join("llama.cpp/build/bin/Release/llama-quantize.exe"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    });
    let adapter = plan.adapters.iter().find(|a| a.id == action.model_key);
    if let Some(adapter) = adapter {
        for file in &adapter.files {
            if hash_file(&adapter.root.join(&file.path))? != (file.hash.clone(), file.bytes) {
                return fail("Adapter changed since scan; rescan before merging");
            }
        }
    }
    if available_space(&plan.library).is_some_and(|free| free < model.bytes.saturating_mul(4)) {
        return fail("Insufficient temporary disk space for conservative conversion staging");
    }
    worker(
        plan,
        action,
        &py,
        json!({"operation":if action.kind=="merge"{"merge"}else{"convert"},"source":model.root,"source_id":model.id,"source_files":model.files,"recipe":action.settings.recipe,"output":output,"converter":converter,"quantizer":quantizer,"multimodal":modality,"adapter":adapter,"base_provenance":action.settings.base_provenance}),
        cancel,
        true,
    )?;
    // The worker performs local reload; filesystem validation independently checks the published bundle.
    let scan = scan(&output)?;
    if !scan.warnings.is_empty() || scan.models.len() != 1 {
        return fail(format!(
            "Converted output is incomplete or ambiguous: {}",
            scan.warnings.join("; ")
        ));
    }
    let mut model = scan.models.into_iter().next().unwrap();
    let target = output_folder(plan, action)?;
    let _guard = lock_library(&plan.library)?;
    for artifact in &model.files {
        let mapping = Mapping {
            source: model.root.join(&artifact.path),
            destination: target.join(&artifact.path),
            hash: artifact.hash.clone(),
            bytes: artifact.bytes,
            backup: PathBuf::new(),
            state: "planned".into(),
            replaced: false,
        };
        ensure_payload(&plan.library, &mapping)?;
    }
    model.root = target;
    model.source_boundary = Some(plan.library.clone());
    model.provenance = Some(format!(
        "UMA recipe {} from {}. {}",
        action.settings.recipe, action.model_key, action.settings.base_provenance
    ));
    let db = crate::db(&plan.library)?;
    // Do not replace the root of an already cataloged identical variant.
    db.execute(
        "INSERT INTO models(id,data) VALUES(?1,?2) ON CONFLICT(id) DO NOTHING",
        params![model.id, serde_json::to_string(&model)?],
    )?;
    // Publication has been hash checked. Retain the small provenance and logs,
    // not independent multi-GB snapshots of inputs and conversion intermediates.
    for name in ["source-input", "adapter-input", "output"] {
        let path = work.join(name);
        if path.exists() && !fs::symlink_metadata(&path)?.file_type().is_symlink() {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(model)
}

pub(super) fn discard_staging(plan: &Plan, action: &Action) -> Result<()> {
    let work = working_dir(plan, action)?;
    for name in ["source-input", "adapter-input", "output"] {
        let path = work.join(name);
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return fail("Unexpected conversion working path; preserve it for manual recovery");
            }
            fs::remove_dir_all(path)?;
        }
    }
    let intermediate = work.join("converted-f16.gguf");
    if let Ok(metadata) = fs::symlink_metadata(&intermediate) {
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return fail("Unexpected conversion intermediate");
        }
        fs::remove_file(intermediate)?;
    }
    Ok(())
}
