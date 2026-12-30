//! Generation records reference immutable setup identities; credentials are not persisted.
use super::*;
use std::{
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Process(std::process::Child);
impl std::ops::Deref for Process {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Process {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub fn setup_runtime(library: &Path, python: &Path, cancel: &AtomicBool) -> Result<Value> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    if !python.is_file() {
        return fail("Choose an installed Python 3.10+ interpreter");
    }
    let work = safe_store_dir(&root, Path::new("tools/media-diffusers"))?;
    let environment = work.join("environment");
    let log = File::create(work.join("setup.log"))?;
    let execute = |mut command: Command| -> Result<()> {
        let mut child = Process(
            command
                .stdout(Stdio::from(log.try_clone()?))
                .stderr(Stdio::from(log.try_clone()?))
                .spawn()?,
        );
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return fail(
                    "Runtime setup canceled; retry to continue in the isolated environment",
                );
            }
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    fail(format!(
                        "Runtime setup failed; inspect {}",
                        work.join("setup.log").display()
                    ))
                };
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    if fs::symlink_metadata(&environment).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
        return fail("Runtime environment is not a regular directory");
    }
    let executable = environment.join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    });
    if !executable.is_file() {
        let mut command = Command::new(python);
        command.args(["-m", "venv"]).arg(&environment);
        execute(command)?;
    }
    let mut pip = Command::new(&executable);
    pip.args([
        "-m",
        "pip",
        "install",
        "diffusers==0.44.0",
        "torch>=2.6",
        "transformers>=4.57,<6",
        "accelerate",
        "safetensors",
        "peft",
        "Pillow",
        "soundfile",
        "imageio[ffmpeg]",
        "av",
    ])
    .env("PIP_CACHE_DIR", work.join("pip-cache"))
    .env("PIP_DISABLE_PIP_VERSION_CHECK", "1");
    execute(pip)?;
    let result = Command::new(&executable)
        .args(["-m", "pip", "freeze"])
        .output()?;
    if !result.status.success() {
        return fail("Could not record installed runtime versions");
    }
    fs::write(work.join("requirements-resolved.txt"), &result.stdout)?;
    let manifest = json!({"executable":executable,"requirements":work.join("requirements-resolved.txt"),"diffusers":"0.44.0","status":"installed; generation compatibility remains unverified","log":work.join("setup.log")});
    fs::write(
        work.join("runtime.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(manifest)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Parameters {
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub seconds: f64,
    pub steps: u32,
    pub seed: u64,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub batch: u32,
    #[serde(default)]
    pub offload: bool,
    #[serde(default)]
    pub tiled: bool,
}
impl Parameters {
    pub fn validate(&self) -> Result<()> {
        if !["", "auto", "cpu", "cuda", "mps"].contains(&self.device.as_str()) {
            return fail("Choose auto, CPU, CUDA, or Apple MPS acceleration");
        }
        if self.prompt.trim().is_empty()
            || self.prompt.len() > 32768
            || self.negative_prompt.len() > 32768
        {
            return fail("Enter a prompt up to 32768 bytes");
        }
        if !(64..=4096).contains(&self.width)
            || !(64..=4096).contains(&self.height)
            || self.width % 8 != 0
            || self.height % 8 != 0
        {
            return fail("Dimensions must be multiples of 8 between 64 and 4096");
        }
        if self.frames == 0
            || self.frames > 1024
            || !self.seconds.is_finite()
            || !(0.1..=600.).contains(&self.seconds)
            || !(1..=200).contains(&self.steps)
            || self.batch > 8
        {
            return fail("Invalid duration, frame, batch, or step limit");
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub setup_id: String,
    pub runtime: String,
    pub executable: Option<PathBuf>,
    pub endpoint: Option<String>,
    pub parameters: Parameters,
    #[serde(default)]
    pub workflow: Option<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub setup: Setup,
    pub runtime: String,
    pub parameters: Parameters,
    pub state: String,
    pub created: u64,
    pub elapsed_ms: u64,
    pub outputs: Vec<PathBuf>,
    pub error: Option<String>,
    #[serde(default)]
    pub metrics: Value,
    #[serde(default)]
    pub app_version: Option<String>,
    #[serde(default)]
    pub evidence: Option<String>,
}
pub fn history(library: &Path) -> Result<Vec<Record>> {
    let db = connection(library)?;
    let mut statement = db.prepare("SELECT data FROM media_jobs ORDER BY rowid DESC LIMIT 200")?;
    let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}
fn save(library: &Path, record: &Record) -> Result<()> {
    connection(library)?.execute("INSERT INTO media_jobs(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![record.id,serde_json::to_string(record)?])?;
    Ok(())
}

pub fn discard_work(library: &Path, id: &str) -> Result<()> {
    uuid::Uuid::parse_str(id)?;
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let record = history(&root)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("Job not found")?;
    if !record.runtime.starts_with("derive:") || record.state == "running" {
        return fail("Only finished or failed derivation working files can be discarded");
    }
    let work = root.join("media-output").join(id).join("derived");
    for path in [
        root.join("media-output"),
        root.join("media-output").join(id),
    ] {
        if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return fail("Working directory contains a symbolic link; inspect it manually");
        }
    }
    if !work.exists() {
        return Ok(());
    }
    let boundary = root.join("media-output").join(id).canonicalize()?;
    if !boundary.starts_with(&root) || work.canonicalize()?.parent() != Some(boundary.as_path()) {
        return fail("Working folder escaped its job directory");
    }
    for entry in WalkDir::new(&work).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_symlink() {
            return fail("Working folder contains a link; inspect it manually");
        }
    }
    fs::remove_dir_all(work)?;
    Ok(())
}
pub fn estimate(setup: &Setup, models: &[Bundle], p: &Parameters) -> Result<Value> {
    p.validate()?;
    let status = check(setup, models);
    let temporal = match setup.modality.as_str() {
        "video" => p.frames as f64,
        "audio" => (p.seconds / 10.).max(1.),
        _ => 1.,
    };
    let spatial = if setup.modality == "audio" {
        1.
    } else {
        (p.width as f64 * p.height as f64 / (512. * 512.)).max(0.25)
    };
    let activations = (1024.
        * 1024.
        * 1024.
        * spatial
        * temporal
        * p.batch.max(1) as f64
        * if p.tiled { 0.5 } else { 1. }) as u64;
    let working = status.unique_bytes.saturating_add(activations);
    Ok(
        json!({"weight_bytes":status.unique_bytes,"working_bytes_low":working,"working_bytes_high":working.saturating_mul(3),"gpu_weight_bytes":if p.offload {Value::Null}else{json!(status.unique_bytes)},"confidence":"low","note":"Heuristic range, not a fit guarantee. Architecture, attention, dtype, codec, sampler, and offloading can materially change memory. Offload moves weights to RAM; tiled decoding may lower activation memory. Compare with measured results."}),
    )
}

fn endpoint(base: &str) -> Result<String> {
    let u = url::Url::parse(base)?;
    if u.scheme() != "http"
        || !matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
    {
        return fail("Use a local http://127.0.0.1:port runtime endpoint");
    }
    Ok(base.trim_end_matches('/').to_owned())
}
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(5))
        .build()
}

pub fn generate(library: &Path, request: Request, cancel: &AtomicBool) -> Result<Record> {
    request.parameters.validate()?;
    let root = root_existing(library)?;
    let setup = setups(&root)?
        .into_iter()
        .find(|s| s.id == request.setup_id)
        .ok_or("Setup not found")?;
    let models = catalog(&root)?.models;
    let status = check(&setup, &models);
    if !status.ready {
        return fail(format!(
            "Setup needs attention: {}",
            status
                .issues
                .into_iter()
                .chain(status.unknown)
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    for c in &setup.components {
        if let Some(m) = models.iter().find(|m| m.id == c.asset_id) {
            for f in &m.files {
                let path = m.root.join(&f.path);
                path_inside(&path, &root)?;
                if !verified(&path, &f.hash) {
                    return fail(format!("Asset changed or missing: {}", path.display()));
                }
            }
        }
    }
    let mut record = Record {
        id: uuid::Uuid::new_v4().to_string(),
        setup,
        runtime: request.runtime.clone(),
        parameters: request.parameters.clone(),
        state: "running".into(),
        created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        elapsed_ms: 0,
        outputs: vec![],
        error: None,
        metrics: json!({}),
        app_version: None,
        evidence: None,
    };
    save(&root, &record)?;
    let output = safe_store_dir(&root, &Path::new("media-output").join(&record.id))?;
    let start = Instant::now();
    let result = match request.runtime.as_str() {
        "diffusers" => python(
            &request,
            &record.setup,
            &models,
            &output,
            cancel,
            &mut record.metrics,
        ),
        "comfyui" => comfy(
            &request,
            &record.setup,
            &models,
            &output,
            cancel,
            &mut record.metrics,
        ),
        "a1111" => a1111(
            &request,
            &record.setup,
            &models,
            &output,
            cancel,
            &mut record.metrics,
        ),
        _ => fail(
            "This runtime uses guided generation; record validation with the installed app version",
        ),
    };
    record.elapsed_ms = start.elapsed().as_millis() as u64;
    match result {
        Ok(paths) => {
            record.outputs = paths;
            record.state = "complete".into();
        }
        Err(e) => {
            record.state = if cancel.load(Ordering::Relaxed) {
                "canceled"
            } else {
                "failed"
            }
            .into();
            record.error = Some(e.to_string());
        }
    }
    save(&root, &record)?;
    Ok(record)
}

fn python(
    request: &Request,
    setup: &Setup,
    models: &[Bundle],
    output: &Path,
    cancel: &AtomicBool,
    metrics: &mut Value,
) -> Result<Vec<PathBuf>> {
    let executable=request.executable.as_ref().ok_or("Choose a Python environment with torch, diffusers, transformers, accelerate, Pillow, and media export dependencies installed")?;
    if !executable.is_file() {
        return fail("Python executable not found");
    }
    let inputs = setup
        .components
        .iter()
        .filter_map(|c| {
            models
                .iter()
                .find(|m| m.id == c.asset_id)
                .map(|m| json!({"role":c.role,"model":m}))
        })
        .collect::<Vec<_>>();
    let input = output.join("request.json");
    fs::write(
        &input,
        serde_json::to_vec(
            &json!({"setup":setup,"components":inputs,"parameters":request.parameters,"output":output}),
        )?,
    )?;
    let mut child = Process(
        Command::new(executable)
            .args(["-u", "-c", include_str!("worker.py")])
            .arg(&input)
            .env("HF_HUB_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .stdout(Stdio::from(File::create(output.join("run.json"))?))
            .stderr(Stdio::from(File::create(output.join("runtime.log"))?))
            .spawn()?,
    );
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return fail("Generation canceled; partial outputs retained in its job directory");
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return fail(format!(
                    "Runtime failed ({status}); inspect {}",
                    output.join("runtime.log").display()
                ));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let data =
        read_json(&output.join("run.json")).ok_or("Runtime did not return a generation record")?;
    *metrics = data.get("metrics").cloned().unwrap_or(json!({}));
    let mut paths = Vec::new();
    for name in data["outputs"]
        .as_array()
        .ok_or("Runtime returned no output list")?
    {
        let name = Path::new(name.as_str().ok_or("Invalid output name")?);
        if !safe_relative(name) {
            return fail("Unsafe runtime output path");
        }
        let path = output.join(name);
        path_inside(&path, output)?;
        paths.push(path);
    }
    if paths.is_empty() {
        return fail("Runtime produced no media outputs");
    }
    Ok(paths)
}

fn comfy(
    request: &Request,
    setup: &Setup,
    models: &[Bundle],
    output: &Path,
    cancel: &AtomicBool,
    metrics: &mut Value,
) -> Result<Vec<PathBuf>> {
    let base = endpoint(
        request
            .endpoint
            .as_deref()
            .ok_or("Enter the local ComfyUI endpoint")?,
    )?;
    let workflow=request.workflow.as_ref().filter(|v| v.is_object()).ok_or("Paste a ComfyUI API workflow with the exact shared component filenames and desired prompt/parameters")?;
    let mut references = BTreeSet::new();
    for node in workflow.as_object().unwrap().values() {
        if let Some(inputs) = node.get("inputs").and_then(Value::as_object) {
            for (name, value) in inputs {
                if [
                    "ckpt_name",
                    "unet_name",
                    "vae_name",
                    "clip_name",
                    "lora_name",
                    "model_name",
                ]
                .iter()
                .any(|key| name.starts_with(key))
                {
                    if let Some(value) = value.as_str() {
                        references.insert(model_name(Path::new(value)));
                    }
                }
            }
        }
    }
    let mut expected = BTreeSet::new();
    for c in setup.components.iter().filter(|c| !c.optional) {
        if let Some(model) = models.iter().find(|m| m.id == c.asset_id) {
            for f in &model.files {
                if matches!(
                    f.path.extension().and_then(|s| s.to_str()),
                    Some("safetensors" | "gguf" | "ckpt" | "pt" | "pth" | "bin")
                ) {
                    expected.insert(model_name(&f.path));
                }
            }
        }
    }
    if expected.is_empty() || !expected.is_subset(&references) {
        return fail("Workflow model filenames do not match all required setup weights. Use standalone assets and their exact loader filenames, or validate this custom workflow in ComfyUI.");
    }
    let client = agent();
    let result: Value = client
        .post(&format!("{base}/prompt"))
        .send_json(json!({"prompt":workflow,"client_id":uuid::Uuid::new_v4().to_string()}))?
        .into_json()?;
    let id = result["prompt_id"]
        .as_str()
        .ok_or("ComfyUI rejected the workflow")?;
    let started = Instant::now();
    let history = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = client
                .post(&format!("{base}/queue"))
                .send_json(json!({"delete":[id]}));
            return fail("Stopped tracking and removed this queued prompt. An already running ComfyUI prompt may finish in ComfyUI; other clients were not interrupted.");
        }
        if started.elapsed() > Duration::from_secs(7200) {
            return fail("ComfyUI generation timed out; inspect the app queue");
        }
        let value: Value = client
            .get(&format!("{base}/history/{id}"))
            .call()?
            .into_json()?;
        if let Some(entry) = value.get(id) {
            if entry["status"]["status_str"] == "error" {
                return fail(format!(
                    "ComfyUI workflow failed: {}",
                    entry["status"]["messages"]
                ));
            }
            if entry["status"]["completed"] == true {
                break entry.clone();
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    fs::write(
        output.join("workflow.json"),
        serde_json::to_vec_pretty(workflow)?,
    )?;
    fs::write(
        output.join("history.json"),
        serde_json::to_vec_pretty(&history)?,
    )?;
    *metrics = json!({"runtime":"ComfyUI","prompt_id":id,"generation_ms":started.elapsed().as_millis(),"parameters_source":"API workflow; request form values are not substituted","memory":"unavailable","filename_bindings":references,"runtime_version":"unverified"});
    let mut paths = Vec::new();
    if let Some(nodes) = history["outputs"].as_object() {
        for node in nodes.values() {
            for key in ["images", "audio", "videos", "gifs"] {
                for item in node[key].as_array().into_iter().flatten() {
                    let Some(name) = item["filename"].as_str() else {
                        continue;
                    };
                    if !safe_relative(Path::new(name)) {
                        return fail("Unsafe ComfyUI output name");
                    }
                    let mut url = url::Url::parse(&format!("{base}/view"))?;
                    url.query_pairs_mut()
                        .append_pair("filename", name)
                        .append_pair("subfolder", item["subfolder"].as_str().unwrap_or(""))
                        .append_pair("type", item["type"].as_str().unwrap_or("output"));
                    let response = client.get(url.as_str()).call()?;
                    let path = output.join(format!(
                        "{}-{}",
                        paths.len(),
                        Path::new(name).file_name().unwrap().to_string_lossy()
                    ));
                    let mut bytes = response.into_reader().take(2 * 1024 * 1024 * 1024 + 1);
                    let mut f = File::create(&path)?;
                    if std::io::copy(&mut bytes, &mut f)? > 2 * 1024 * 1024 * 1024 {
                        return fail("Media output exceeds 2 GiB export limit");
                    }
                    paths.push(path);
                }
            }
        }
    }
    if paths.is_empty() {
        return fail(
            "Workflow completed without supported media outputs; inspect saved history.json",
        );
    }
    Ok(paths)
}

fn a1111(
    request: &Request,
    setup: &Setup,
    models: &[Bundle],
    output: &Path,
    cancel: &AtomicBool,
    metrics: &mut Value,
) -> Result<Vec<PathBuf>> {
    if setup.modality != "image" {
        return fail("The A1111 API connector supports images; use ComfyUI or a supported Diffusers pipeline for other modalities");
    }
    if setup
        .components
        .iter()
        .any(|c| !["weights", "pipeline"].contains(&c.role.as_str()))
    {
        return fail("Use an explicit ComfyUI workflow or guided validation for setups with separate VAE, encoder, or LoRA components");
    }
    let base = endpoint(
        request
            .endpoint
            .as_deref()
            .ok_or("Enter a local A1111-compatible endpoint")?,
    )?;
    let asset = setup
        .components
        .iter()
        .find(|c| c.role == "weights")
        .and_then(|c| models.iter().find(|m| m.id == c.asset_id))
        .ok_or("Select single-file checkpoint weights")?;
    let weight = asset
        .files
        .iter()
        .find(|f| format_file(&asset.root.join(&f.path)).is_some())
        .ok_or("No checkpoint weights")?;
    let available: Value = agent()
        .get(&format!("{base}/sdapi/v1/sd-models"))
        .call()?
        .into_json()?;
    let loaded=available.as_array().and_then(|models|models.iter().find(|m|m["sha256"].as_str()==Some(&weight.hash))).ok_or("The local API does not advertise these exact checkpoint bytes. Refresh its model list or use guided validation.")?;
    let filename = loaded["title"]
        .as_str()
        .ok_or("API model title missing")?
        .to_owned();
    let p = &request.parameters;
    // Synchronous APIs have no per-client cancel. Run the request in a joined worker;
    // do not use the server's global interrupt endpoint against unrelated jobs.
    let url = format!("{base}/sdapi/v1/txt2img");
    let payload = json!({"prompt":p.prompt,"negative_prompt":p.negative_prompt,"width":p.width,"height":p.height,"steps":p.steps,"seed":p.seed,"batch_size":p.batch.max(1),"override_settings":{"sd_model_checkpoint":filename},"override_settings_restore_afterwards":true});
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result: std::result::Result<Value, String> = (|| {
            Ok(ureq::AgentBuilder::new()
                .redirects(0)
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(Duration::from_secs(7200))
                .build()
                .post(&url)
                .send_json(payload)
                .map_err(|e| e.to_string())?
                .into_json()
                .map_err(|e| e.to_string())?)
        })();
        let _ = tx.send(result);
    });
    let value = loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(v) => {
                let _ = worker.join();
                break v.map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.into() })?;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if cancel.load(Ordering::Relaxed) {
                    *metrics = json!({"cancel_requested":true,"note":"A1111 has no per-job cancellation. Awaiting this job to finish; global interrupt is not used."});
                }
            }
            Err(_) => return fail("A1111 request worker stopped"),
        }
    };
    // Decode in the selected Python environment; no untrusted code is evaluated.
    let executable = request
        .executable
        .as_ref()
        .ok_or("Choose Python to decode the returned image data")?;
    fs::write(output.join("response.json"), serde_json::to_vec(&value)?)?;
    let status=Command::new(executable).args(["-c","import json,base64,pathlib,sys; p=pathlib.Path(sys.argv[1]); d=json.loads((p/'response.json').read_text()); [(p/('image-%d.png'%i)).write_bytes(base64.b64decode(s.split(',')[-1],validate=True)) for i,s in enumerate(d['images'])] "]).arg(output).status()?;
    if !status.success() {
        return fail("Could not decode API image outputs");
    }
    *metrics = json!({"runtime":"A1111-compatible API","info":value["info"],"memory":"unavailable","cancel_requested":cancel.load(Ordering::Relaxed)});
    let paths = fs::read_dir(output)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return fail("API returned no images");
    }
    Ok(paths)
}

pub fn record_validation(
    library: &Path,
    setup_id: &str,
    app: &str,
    version: &str,
    evidence: &str,
) -> Result<Record> {
    if version.trim().is_empty() || evidence.trim().is_empty() {
        return fail("Enter the installed app version and the actual generation result");
    }
    let setup = setups(library)?
        .into_iter()
        .find(|s| s.id == setup_id)
        .ok_or("Setup not found")?;
    if !check(&setup, &catalog(library)?.models).ready {
        return fail(
            "Resolve setup and encoder compatibility before recording generation validation",
        );
    }
    if !apps::profiles().iter().any(|p| p.id == app) {
        return fail("Unknown application");
    }
    let record = Record {
        id: uuid::Uuid::new_v4().to_string(),
        setup,
        runtime: app.into(),
        parameters: Parameters {
            prompt: "Guided validation; see evidence".into(),
            negative_prompt: String::new(),
            width: 512,
            height: 512,
            frames: 1,
            seconds: 1.,
            steps: 1,
            seed: 0,
            device: "cpu".into(),
            batch: 1,
            offload: false,
            tiled: false,
        },
        state: "guided_verified".into(),
        created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        elapsed_ms: 0,
        outputs: vec![],
        error: None,
        metrics: json!({"automated":false}),
        app_version: Some(version.into()),
        evidence: Some(evidence.into()),
    };
    save(library, &record)?;
    Ok(record)
}

pub fn derive(
    library: &Path,
    setup_id: &str,
    recipe: &str,
    executable: &Path,
    cancel: &AtomicBool,
) -> Result<Record> {
    if !["fp16", "bf16", "merge_lora", "int8", "nf4"].contains(&recipe) {
        return fail("No validated recipe for this operation");
    }
    let root = root_existing(library)?;
    let setup = setups(&root)?
        .into_iter()
        .find(|s| s.id == setup_id)
        .ok_or("Setup not found")?;
    let models = catalog(&root)?.models;
    let check = check(&setup, &models);
    if !check.ready {
        return fail("Resolve setup issues before deriving a variant");
    }
    let components = setup
        .components
        .iter()
        .filter_map(|c| models.iter().find(|m| m.id == c.asset_id).map(|m| (c, m)))
        .collect::<Vec<_>>();
    for (_, m) in &components {
        for f in &m.files {
            path_inside(&m.root.join(&f.path), &root)?;
            if !verified(&m.root.join(&f.path), &f.hash) {
                return fail("Source asset changed");
            }
        }
    }
    let base = components
        .iter()
        .find(|(c, _)| ["pipeline", "weights"].contains(&c.role.as_str()))
        .ok_or("No base weights")?
        .1;
    if !base.root.join("model_index.json").is_file() && base.format != Format::SafeTensors {
        return fail("Precision recipes require SafeTensors or a complete Diffusers pipeline");
    }
    if components
        .iter()
        .any(|(c, _)| !["weights", "pipeline", "lora"].contains(&c.role.as_str()))
    {
        return fail("This recipe does not replace separate VAE or encoder components; derive those assets independently or use a complete pipeline");
    }
    if ["int8", "nf4"].contains(&recipe)
        && (setup.family != "flux" || !base.root.join("model_index.json").is_file())
    {
        return fail("Quantization is supported only for complete FLUX pipelines with a compatible CUDA bitsandbytes runtime");
    }
    let id = uuid::Uuid::new_v4().to_string();
    let work = safe_store_dir(&root, &Path::new("media-output").join(&id))?;
    let out = safe_store_dir(&work, Path::new("derived"))?;
    let input = work.join("derive.json");
    fs::write(
        &input,
        serde_json::to_vec(
            &json!({"components":components.iter().map(|(c,m)|json!({"role":c.role,"model":m})).collect::<Vec<_>>(),"recipe":recipe,"family":setup.family,"output":out}),
        )?,
    )?;
    let mut record = Record {
        id,
        setup,
        runtime: format!("derive:{recipe}"),
        parameters: Parameters {
            prompt: "Derived variant".into(),
            negative_prompt: String::new(),
            width: 512,
            height: 512,
            frames: 1,
            seconds: 1.,
            steps: 1,
            seed: 0,
            device: "cpu".into(),
            batch: 1,
            offload: false,
            tiled: false,
        },
        state: "running".into(),
        created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        elapsed_ms: 0,
        outputs: vec![],
        error: None,
        metrics: json!({"source_asset":base.id,"recipe":recipe}),
        app_version: None,
        evidence: None,
    };
    save(&root, &record)?;
    let start = Instant::now();
    let result = (|| -> Result<Vec<Bundle>> {
        let mut child = Process(
            Command::new(executable)
                .args(["-u", "-c", include_str!("derive.py")])
                .arg(&input)
                .env("HF_HUB_OFFLINE", "1")
                .stdout(Stdio::from(File::create(work.join("recipe-result.json"))?))
                .stderr(Stdio::from(File::create(work.join("runtime.log"))?))
                .spawn()?,
        );
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return fail("Derivation canceled; originals retained");
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return fail(format!(
                        "Recipe failed; inspect {}",
                        work.join("runtime.log").display()
                    ));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let scan = scan(&out)?;
        if scan.models.is_empty() {
            return fail(format!(
                "Derived output failed validation: {}",
                scan.warnings.join("; ")
            ));
        }
        let _guard = lock_library(&root)?;
        let mut published = Vec::new();
        let db = db(&root)?;
        let transaction = db.unchecked_transaction()?;
        for mut model in scan.models {
            let target = root.join("models").join(&model.id);
            for f in &model.files {
                ensure_payload(
                    &root,
                    &Mapping {
                        source: model.root.join(&f.path),
                        destination: target.join(&f.path),
                        hash: f.hash.clone(),
                        bytes: f.bytes,
                        backup: PathBuf::new(),
                        state: "derived".into(),
                        replaced: false,
                    },
                )?;
            }
            model.root = target;
            model.source_boundary = Some(root.clone());
            model.provenance = Some(serde_json::to_string(
                &json!({"source_setup":record.setup,"recipe":recipe,"job":record.id,"validation":"generation pending"}),
            )?);
            transaction.execute(
                "INSERT INTO models(id,data) VALUES (?1,?2) ON CONFLICT(id) DO NOTHING",
                params![model.id, serde_json::to_string(&model)?],
            )?;
            published.push(model);
        }
        transaction.commit()?;
        Ok(published)
    })();
    record.elapsed_ms = start.elapsed().as_millis() as u64;
    match result {
        Ok(models) => {
            record.state = "awaiting_validation".into();
            record.metrics["derived_asset_ids"] =
                json!(models.iter().map(|m| &m.id).collect::<Vec<_>>());
        }
        Err(e) => {
            record.state = if cancel.load(Ordering::Relaxed) {
                "canceled"
            } else {
                "failed"
            }
            .into();
            record.error = Some(e.to_string());
        }
    }
    save(&root, &record)?;
    Ok(record)
}
