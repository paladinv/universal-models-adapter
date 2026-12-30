//! Media assets, reusable model setups, and application capabilities.
use crate::*;
use serde_json::{json, Value};
pub mod apps;
pub mod jobs;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Identity {
    pub modality: String,
    pub role: String,
    pub family: Option<String>,
    pub evidence: Vec<String>,
    pub confidence: String,
}

pub(crate) fn read_json(path: &Path) -> Option<Value> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    serde_json::from_reader(file).ok()
}

pub fn is_media(model: &Bundle) -> bool {
    model.media.is_some()
}

pub(crate) fn media_adapter_directory(path: &Path) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    path.join("adapter_config.json").is_file()
        && (text.contains("lora")
            || read_json(&path.join("adapter_config.json")).is_some_and(|v| {
                let v = v.to_string().to_lowercase();
                ["diffusion", "flux", "sdxl", "wan", "audio"]
                    .iter()
                    .any(|s| v.contains(s))
            }))
        && ![
            "trainer_state.json",
            "optimizer.pt",
            "optimizer_state.safetensors",
            "uma-restore.json",
        ]
        .iter()
        .any(|n| path.join(n).exists())
}

/// Inspect metadata without loading tensors or deserializing executable checkpoints.
pub(crate) fn identify(root: &Path, files: &[Artifact], format: &Format) -> Option<Identity> {
    let config = read_json(&root.join("config.json")).unwrap_or(Value::Null);
    let pipeline = read_json(&root.join("model_index.json"));
    let paths = files
        .iter()
        .map(|f| f.path.to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let context = format!("{}/ {paths}", root.display()).to_lowercase();
    let mut metadata = config.to_string().to_lowercase();
    let mut evidence = Vec::new();
    if let Some(p) = &pipeline {
        metadata.push_str(&p.to_string().to_lowercase());
        evidence.push("model_index.json".into());
    }
    if let Some(file) = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "safetensors"))
    {
        if let Ok(mut f) = File::open(root.join(&file.path)) {
            let mut prefix = [0u8; 8];
            if f.read_exact(&mut prefix).is_ok() {
                let n = u64::from_le_bytes(prefix);
                if n <= 16 * 1024 * 1024 {
                    if let Ok(value) = serde_json::from_reader::<_, Value>(f.take(n)) {
                        if let Some(m) = value.get("__metadata__") {
                            metadata.push_str(&m.to_string().to_lowercase());
                            evidence.push("SafeTensors metadata".into());
                        }
                        if let Some(map) = value.as_object() {
                            metadata.push_str(
                                &map.keys()
                                    .take(128)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                                    .to_lowercase(),
                            );
                        }
                    }
                }
            }
        }
    }
    let combined = format!("{metadata} {context}");
    let contains = |words: &[&str]| words.iter().any(|s| combined.contains(s));
    let family = [
        (
            "wan",
            vec![
                "wanpipeline",
                "wantransformer",
                "wan2",
                "wan_",
                "wan-",
                "wanvideo",
            ],
        ),
        ("hunyuan_video", vec!["hunyuanvideo", "hunyuan_video"]),
        ("ltx_video", vec!["ltxvideo", "ltx-video", "ltx2"]),
        ("cogvideo", vec!["cogvideo"]),
        ("mochi", vec!["mochipipeline", "mochi-", "mochi_"]),
        ("cosmos", vec!["cosmospipeline", "cosmos-", "cosmos_"]),
        ("minimax_h3", vec!["minimax_h3", "minimax-h3", "fasth3_"]),
        ("z_image", vec!["zimagepipeline", "z_image", "z-image"]),
        ("stable_video", vec!["stablevideodiffusion", "animatediff"]),
        (
            "flux",
            vec![
                "fluxpipeline",
                "fluxtransformer",
                "flux1",
                "flux.1",
                "flux_",
            ],
        ),
        (
            "sdxl",
            vec!["stablediffusionxl", "sdxl", "stable-diffusion-xl"],
        ),
        (
            "stable_diffusion",
            vec![
                "stablediffusionpipeline",
                "stable-diffusion-v1",
                "sd_v1",
                "sd15",
            ],
        ),
        (
            "stable_audio",
            vec!["stableaudio", "stable_audio", "stable-audio"],
        ),
        ("ace_step", vec!["ace-step", "ace_step", "acestep"]),
        ("audio_ldm", vec!["audioldm", "audio_ldm"]),
        ("audiocraft", vec!["audiocraft", "musicgen", "audiogen"]),
        ("rvc", vec!["rvc", "retrieval-based-voice"]),
        (
            "tts",
            vec![
                "f5-tts",
                "f5tts",
                "kokoro",
                "piper",
                "xtts",
                "bark",
                "vits",
                "phonontts",
            ],
        ),
    ]
    .into_iter()
    .find(|(_, words)| contains(words))
    .map(|(family, _)| family.to_owned());
    let role = if pipeline.is_some() {
        "pipeline"
    } else if contains(&[
        "lora_down",
        "lora_up",
        "lora_a.",
        "lora_b.",
        "/loras/",
        "lora_",
    ]) {
        "lora"
    } else if contains(&["controlnet", "control_net"]) {
        "controlnet"
    } else if contains(&["ipadapter", "ip_adapter"]) {
        "conditioning"
    } else if contains(&["vocoder", "hifigan"]) {
        "vocoder"
    } else if contains(&["/vae/", "/vae ", "autoencoder", "vae.", "vae_"]) {
        "vae"
    } else if contains(&["text_encoder", "text_encoders", "clip_l", "clip_g", "t5xxl"]) {
        "text_encoder"
    } else if contains(&["audio_encoder", "audio_encoders", "encodec", "dac_model"]) {
        "audio_codec"
    } else if contains(&["upscale", "esrgan", "swinir"]) {
        "upscaler"
    } else if contains(&["/embeddings/", "emb_params", "string_to_param"]) {
        "embedding"
    } else if contains(&["hubert", "contentvec", "rmvpe"]) {
        "feature_encoder"
    } else {
        "weights"
    };
    let explicit = pipeline.is_some()
        || config.get("_class_name").is_some()
        || family.is_some()
        || role != "weights";
    let language_config = root.join("config.json").is_file() && config.get("_class_name").is_none();
    if !explicit && language_config && matches!(format, Format::SafeTensors | Format::Mlx) {
        return None;
    }
    if !explicit && matches!(format, Format::Gguf | Format::Mlx) {
        return None;
    }
    let modality = match family.as_deref() {
        _ if contains(&["audio_vae", "audio-vae"]) => "audio",
        Some(
            "wan" | "hunyuan_video" | "ltx_video" | "cogvideo" | "mochi" | "cosmos"
            | "stable_video" | "minimax_h3",
        ) => "video",
        Some("stable_audio" | "ace_step" | "audio_ldm" | "audiocraft" | "rvc" | "tts") => "audio",
        Some("flux" | "sdxl" | "stable_diffusion" | "z_image") => "image",
        _ if matches!(role, "vocoder" | "audio_codec" | "feature_encoder") => "audio",
        _ if pipeline.is_some()
            || matches!(role, "vae" | "controlnet" | "upscaler" | "conditioning") =>
        {
            "image"
        }
        _ => "unknown",
    };
    if evidence.is_empty() {
        evidence.push("Filename/folder hints; confirm the model family before generation".into());
    }
    Some(Identity {
        modality: modality.into(),
        role: role.into(),
        family,
        confidence: "unverified".into(),
        evidence,
    })
}

pub(crate) fn eligible(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "safetensors"
            | "gguf"
            | "ckpt"
            | "pt"
            | "pth"
            | "bin"
            | "onnx"
            | "json"
            | "yaml"
            | "yml"
            | "txt"
            | "model"
            | "vocab"
            | "merges"
            | "index"
            | "bpe"
            | "md"
    ) || model_name(path).to_uppercase().starts_with("LICENSE")
}

pub(crate) fn pipeline_bundle(directory: &Path, boundary: &Path) -> Result<Bundle> {
    let index = read_json(&directory.join("model_index.json"))
        .ok_or("Invalid pipeline model_index.json")?;
    let object = index.as_object().ok_or("Invalid pipeline index")?;
    if index["_class_name"].as_str().is_none() {
        return fail("Pipeline class is missing");
    }
    // A model hub may cache the index while browsing, before downloading weights.
    // Validate declared paths before distinguishing this from a partial download.
    for (name, value) in object {
        if !name.starts_with('_') && value.is_array() && !safe_relative(Path::new(name)) {
            return fail(format!("Unsafe pipeline component path: {name}"));
        }
    }
    let mut paths = Vec::new();
    for e in WalkDir::new(directory).follow_links(false) {
        let e = e?;
        if e.path().is_file() && eligible(e.path()) {
            path_inside(e.path(), boundary)?;
            if e.path().extension().is_some_and(|s| s == "safetensors")
                && format_file(e.path()).is_none()
            {
                return fail("Invalid pipeline SafeTensors payload");
            }
            paths.push(e.path().to_owned());
        }
    }
    if !paths.iter().any(|p| format_file(p).is_some()) {
        return fail("Metadata-only cache entry; no model weights downloaded. Not included as a usable model. Complete the download in the owning app, then scan again if you want to use it.");
    }
    for (name, value) in object {
        if name.starts_with('_')
            || !value.is_array()
            || value
                .as_array()
                .is_some_and(|v| v.iter().all(Value::is_null))
        {
            continue;
        }
        if !directory.join(name).is_dir() {
            return fail(format!("Incomplete model download: missing component '{name}'. Complete the pipeline download in the owning app, then scan again."));
        }
        let component = directory.join(name);
        let members = WalkDir::new(&component)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .map(|e| e.path().to_owned())
            .collect::<Vec<_>>();
        let needs_weights = ![
            "scheduler",
            "tokenizer",
            "tokenizer_2",
            "tokenizer_3",
            "feature_extractor",
            "processor",
            "image_processor",
            "video_processor",
        ]
        .contains(&name.as_str());
        if needs_weights && !members.iter().any(|p| format_file(p).is_some()) {
            return fail(format!("Missing weights for pipeline component: {name}"));
        }
        if needs_weights && !component.join("config.json").is_file() {
            return fail(format!(
                "Missing config.json for pipeline component: {name}"
            ));
        }
        if members.is_empty() {
            return fail(format!("Empty pipeline component: {name}"));
        }
    }
    validate_indexes(&paths)?;
    bundle_from(
        directory,
        paths,
        Format::SafeTensors,
        model_name(directory),
        boundary,
    )
}

fn validate_indexes(paths: &[PathBuf]) -> Result<()> {
    let mut indexed = BTreeSet::new();
    for path in paths
        .iter()
        .filter(|p| model_name(p).ends_with(".safetensors.index.json"))
    {
        let value = read_json(path).ok_or("Invalid SafeTensors index")?;
        let map = value["weight_map"]
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or("Missing weight map")?;
        for name in map.values() {
            let relative = Path::new(name.as_str().ok_or("Invalid shard name")?);
            let target = path.parent().ok_or("Missing index parent")?.join(relative);
            if !safe_relative(relative)
                || !paths.contains(&target)
                || format_file(&target) != Some(Format::SafeTensors)
            {
                return fail(format!(
                    "Missing, invalid, or unsafe shard referenced by {}",
                    path.display()
                ));
            }
            indexed.insert(target);
        }
    }
    for path in paths {
        let name = model_name(path);
        if name.ends_with(".safetensors") && name.contains("-of-") && !indexed.contains(path) {
            return fail(format!(
                "Numbered shard requires its complete index: {name}"
            ));
        }
    }
    Ok(())
}

pub(crate) fn indexed_bundle(index: &Path, boundary: &Path) -> Result<Bundle> {
    let root = index.parent().ok_or("Index has no parent")?;
    let value = read_json(index).ok_or("Invalid SafeTensors index")?;
    let map = value["weight_map"]
        .as_object()
        .ok_or("Missing weight map")?;
    let mut paths = BTreeSet::from([index.to_owned()]);
    for member in map.values() {
        let relative = Path::new(member.as_str().ok_or("Invalid shard target")?);
        if !safe_relative(relative) {
            return fail("Unsafe shard path");
        }
        paths.insert(root.join(relative));
    }
    for name in ["config.json", "adapter_config.json"] {
        if root.join(name).is_file() {
            paths.insert(root.join(name));
        }
    }
    let paths = paths.into_iter().collect::<Vec<_>>();
    validate_indexes(&paths)?;
    bundle_from(
        root,
        paths,
        Format::SafeTensors,
        model_name(index),
        boundary,
    )
}

pub(crate) fn standalone(path: &Path, boundary: &Path) -> Result<Bundle> {
    let format = format_file(path).ok_or("Invalid asset header")?;
    let directory = path.parent().ok_or("Missing model folder")?;
    let mut paths = vec![path.to_owned()];
    // Only matching sidecars belong to a standalone asset. Do not absorb unrelated weights.
    for ext in ["json", "yaml", "yml", "index"] {
        let sidecar = path.with_extension(ext);
        if sidecar != path && sidecar.is_file() {
            paths.push(sidecar);
        }
    }
    // Component folders use shared configuration names.
    for name in [
        "config.json",
        "adapter_config.json",
        "preprocessor_config.json",
    ] {
        let config = directory.join(name);
        if config.is_file() && !paths.contains(&config) {
            paths.push(config);
        }
    }
    bundle_from(directory, paths, format, model_name(path), boundary)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Component {
    pub asset_id: String,
    pub role: String,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub compatibility_evidence: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setup {
    pub id: String,
    pub name: String,
    pub modality: String,
    pub family: String,
    pub components: Vec<Component>,
    #[serde(default)]
    pub family_confirmed: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub ready: bool,
    pub issues: Vec<String>,
    pub unknown: Vec<String>,
    pub unique_bytes: u64,
}

pub fn check(setup: &Setup, models: &[Bundle]) -> Check {
    let mut result = Check {
        ready: false,
        issues: vec![],
        unknown: vec![],
        unique_bytes: 0,
    };
    if setup.name.trim().is_empty() || setup.components.is_empty() {
        result
            .issues
            .push("A setup needs a name and at least one component".into());
    }
    if !["image", "video", "audio"].contains(&setup.modality.as_str()) {
        result.issues.push("Choose image, video, or audio".into());
    }
    if !setup.family_confirmed || setup.family.trim().is_empty() {
        result.unknown.push("Confirm the base model family".into());
    }
    let mut hashes = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for component in &setup.components {
        if !seen.insert((&component.asset_id, &component.role)) {
            result.issues.push("Duplicate setup component".into());
        }
        let Some(model) = models.iter().find(|m| m.id == component.asset_id) else {
            if !component.optional {
                result.issues.push(format!(
                    "Missing {} asset {}",
                    component.role, component.asset_id
                ));
            }
            continue;
        };
        if component.role == "text_encoder" {
            if component.compatibility_evidence.trim().is_empty() {
                result.unknown.push(format!("Confirm {} encoder compatibility: exact revision, tokenizer/configuration, format/precision and target setup", model.name));
            }
        } else if let Some(identity) = &model.media {
            if let Some(family) = &identity.family {
                if family != &setup.family {
                    result.issues.push(format!(
                        "{} belongs to {family}, not {}",
                        model.name, setup.family
                    ));
                }
            } else if !setup.family_confirmed {
                result
                    .unknown
                    .push(format!("{} has an unknown base family", model.name));
            }
        } else {
            result.issues.push(format!("{} is a language model; it can only be linked here as a text_encoder with confirmed compatibility",model.name));
        }
        for f in &model.files {
            if !safe_relative(&f.path)
                || !model.root.join(&f.path).is_file()
                || fs::metadata(model.root.join(&f.path)).is_ok_and(|m| m.len() != f.bytes)
            {
                result
                    .issues
                    .push(format!("Missing or changed component file: {}", model.name));
            }
            if hashes.insert(&f.hash) {
                result.unique_bytes += f.bytes;
            }
        }
    }
    if !setup
        .components
        .iter()
        .any(|c| ["weights", "pipeline"].contains(&c.role.as_str()) && !c.optional)
    {
        result
            .issues
            .push("Select required model weights or a pipeline".into());
    }
    result.ready = result.issues.is_empty() && result.unknown.is_empty();
    result
}

fn connection(library: &Path) -> Result<Connection> {
    let db = db(&root_existing(library)?)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS media_setups(id TEXT PRIMARY KEY,data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS media_jobs(id TEXT PRIMARY KEY,data TEXT NOT NULL);")?;
    Ok(db)
}
pub fn setups(library: &Path) -> Result<Vec<Setup>> {
    let db = connection(library)?;
    let mut statement = db.prepare("SELECT data FROM media_setups ORDER BY rowid DESC")?;
    let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}
pub fn save_setup(library: &Path, mut setup: Setup) -> Result<Setup> {
    let _guard = lock_library(&root_existing(library)?)?;
    if setup.id.is_empty() {
        setup.id = uuid::Uuid::new_v4().to_string();
    }
    setup.name = setup.name.trim().to_owned();
    setup.family = setup.family.trim().to_ascii_lowercase();
    uuid::Uuid::parse_str(&setup.id)?;
    let status = check(&setup, &catalog(library)?.models);
    if !status.issues.is_empty() {
        return fail(status.issues.join("; "));
    }
    connection(library)?.execute("INSERT INTO media_setups(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![setup.id,serde_json::to_string(&setup)?])?;
    Ok(setup)
}

pub fn delete_setup(library: &Path, id: &str) -> Result<()> {
    uuid::Uuid::parse_str(id)?;
    let _guard = lock_library(&root_existing(library)?)?;
    connection(library)?.execute("DELETE FROM media_setups WHERE id=?1", [id])?;
    Ok(())
}

pub fn update_identity(library: &Path, id: &str, mut identity: Identity) -> Result<Bundle> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    if !["image", "video", "audio", "unknown"].contains(&identity.modality.as_str())
        || ![
            "weights",
            "pipeline",
            "vae",
            "lora",
            "text_encoder",
            "controlnet",
            "conditioning",
            "embedding",
            "upscaler",
            "audio_codec",
            "vocoder",
            "feature_encoder",
        ]
        .contains(&identity.role.as_str())
    {
        return fail("Choose a supported modality and component role");
    }
    if identity.evidence.iter().all(|s| s.trim().is_empty()) {
        return fail("Describe the documentation or working setup that confirms this identity");
    }
    identity.family = identity
        .family
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    identity.confidence = "user_confirmed".into();
    let mut model = catalog(&root)?
        .models
        .into_iter()
        .find(|m| m.id == id && m.media.is_some())
        .ok_or("Media asset not found")?;
    model.media = Some(identity);
    db(&root)?.execute(
        "UPDATE models SET data=?1 WHERE id=?2",
        params![serde_json::to_string(&model)?, id],
    )?;
    Ok(model)
}
/// Dependency edges are independent of whether an asset is classified as a chat or media model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUse {
    pub asset_id: String,
    pub bound_asset_id: String,
    pub setup_id: String,
    pub setup_name: String,
    pub modality: String,
    pub role: String,
    pub validated: bool,
}
fn weight_hashes(model: &Bundle) -> BTreeSet<String> {
    model
        .files
        .iter()
        .filter(|f| {
            let ext = f
                .path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_lowercase();
            ["safetensors", "gguf", "bin", "pt", "pth", "ckpt", "onnx"].contains(&ext.as_str())
                || (model.format == Format::Gguf
                    && f.path
                        .file_name()
                        .is_some_and(|v| v.to_string_lossy().starts_with("sha256-")))
        })
        .map(|f| f.hash.clone())
        .collect()
}
pub fn model_uses(library: &Path, models: &[Bundle]) -> Result<Vec<ModelUse>> {
    let setups = setups(library)?;
    if setups.is_empty() {
        return Ok(vec![]);
    }
    let history = jobs::history(library)?;
    let hashes: BTreeMap<_, _> = models
        .iter()
        .map(|m| (m.id.clone(), weight_hashes(m)))
        .collect();
    let mut uses = vec![];
    for setup in setups {
        let validated = check(&setup, models).ready
            && history.iter().any(|job| {
                matches!(job.state.as_str(), "complete" | "guided_verified")
                    && !job.runtime.starts_with("derive:")
                    && serde_json::to_value(&job.setup).ok() == serde_json::to_value(&setup).ok()
            });
        for component in &setup.components {
            let Some(bound) = hashes.get(&component.asset_id) else {
                continue;
            };
            for model in models {
                if model.id == component.asset_id
                    || hashes.get(&model.id).is_some_and(|h| !h.is_disjoint(bound))
                {
                    uses.push(ModelUse {
                        asset_id: model.id.clone(),
                        bound_asset_id: component.asset_id.clone(),
                        setup_id: setup.id.clone(),
                        setup_name: setup.name.clone(),
                        modality: setup.modality.clone(),
                        role: component.role.clone(),
                        validated,
                    });
                }
            }
        }
    }
    Ok(uses)
}
pub fn uses_for(library: &Path, model: &Bundle) -> Result<Vec<ModelUse>> {
    let mut models = catalog(library)?.models;
    if !models.iter().any(|m| m.id == model.id) {
        models.push(model.clone());
    }
    Ok(model_uses(library, &models)?
        .into_iter()
        .filter(|u| u.asset_id == model.id)
        .collect())
}
pub(crate) fn require_dependency_validation(library: &Path, model: &Bundle) -> Result<()> {
    let pending: BTreeSet<_> = uses_for(library, model)?
        .into_iter()
        .filter(|u| !u.validated)
        .map(|u| u.setup_name)
        .collect();
    if !pending.is_empty() {
        return fail(format!("Generate and validate each dependent media setup before releasing recovery backups: {}",pending.into_iter().collect::<Vec<_>>().join(", ")));
    }
    Ok(())
}

pub fn overview(library: &Path) -> Result<Value> {
    let models = catalog(library)?.models;
    let setups = setups(library)?
        .into_iter()
        .map(|s| json!({"check":check(&s,&models),"setup":s}))
        .collect::<Vec<_>>();
    Ok(json!({"apps":apps::profiles(),"setups":setups,"jobs":jobs::history(library)?}))
}

pub fn search(query: &str, modality: &str) -> Result<Value> {
    let tag = match modality {
        "image" => "text-to-image",
        "video" => "text-to-video",
        "speech" => "text-to-speech",
        "audio" => "text-to-audio",
        _ => return fail("Choose a media modality"),
    };
    let mut url = url::Url::parse("https://huggingface.co/api/models")?;
    url.query_pairs_mut()
        .append_pair("search", query)
        .append_pair("pipeline_tag", tag)
        .append_pair("sort", "downloads")
        .append_pair("direction", "-1")
        .append_pair("limit", "30");
    Ok(ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_read(std::time::Duration::from_secs(30))
        .build()
        .get(url.as_str())
        .call()?
        .into_json()?)
}

pub fn output(library: &Path, job: &str, index: usize) -> Result<String> {
    let root = root_existing(library)?;
    let record = jobs::history(&root)?
        .into_iter()
        .find(|j| j.id == job)
        .ok_or("Media job not found")?;
    let path = record.outputs.get(index).ok_or("Output not found")?;
    path_inside(path, &root.join("media-output").join(job).canonicalize()?)?;
    let mime = match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        _ => return fail("Open this output with its native application"),
    };
    let mut file = File::open(path)?;
    if file.metadata()?.len() > 64 * 1024 * 1024 {
        return fail(format!(
            "Preview limit is 64 MiB; open {} in a media player",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return fail("Output grew beyond preview limit");
    }
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        encoded.push(ALPHABET[(n >> 18) as usize] as char);
        encoded.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        encoded.push(if chunk.len() > 1 {
            ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    Ok(format!("data:{mime};base64,{encoded}"))
}

/// Export an independent, verified setup for document providers and other machines.
pub fn export_setup(library: &Path, setup_id: &str, destination: &Path) -> Result<PathBuf> {
    let root = root_existing(library)?;
    let target = root_existing(destination)?;
    if target.starts_with(&root) || root.starts_with(&target) {
        return fail("Choose an export folder outside the central library");
    }
    let setup = setups(&root)?
        .into_iter()
        .find(|s| s.id == setup_id)
        .ok_or("Setup not found")?;
    let models = catalog(&root)?.models;
    let status = check(&setup, &models);
    if !status.ready {
        return fail("Resolve setup dependencies before export");
    }
    let output = target.join(format!("uma-setup-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&output)?;
    let mut components = Vec::new();
    let mut copied = BTreeSet::new();
    for c in &setup.components {
        let Some(model) = models.iter().find(|m| m.id == c.asset_id) else {
            continue;
        };
        let mut paths = Vec::new();
        if !safe_relative(Path::new(&model.id)) {
            return fail("Unsafe asset identifier");
        }
        for f in &model.files {
            if !safe_relative(&f.path) {
                return fail("Unsafe asset file");
            }
            let source = model.root.join(&f.path);
            path_inside(&source, &root)?;
            if !verified(&source, &f.hash) {
                return fail("Source changed before export");
            }
            let relative = Path::new("assets").join(&model.id).join(&f.path);
            let path = output.join(&relative);
            if copied.insert(relative.clone()) {
                safe_store_dir(&output, relative.parent().ok_or("Missing parent")?)?;
                let mut input = File::open(&source)?;
                let mut out = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?;
                std::io::copy(&mut input, &mut out)?;
                out.sync_all()?;
                if hash_file(&path)? != (f.hash.clone(), f.bytes) {
                    return fail(
                        "Export verification failed; incomplete folder retained for inspection",
                    );
                }
            }
            paths.push(relative);
        }
        components
            .push(json!({"asset_id":c.asset_id,"role":c.role,"optional":c.optional,"files":paths}));
    }
    let manifest = json!({"schema_version":1,"name":setup.name,"modality":setup.modality,"family":setup.family,"family_confirmed":setup.family_confirmed,"components":components});
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("uma-setup.json"))?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec_pretty(&manifest)?)?;
    file.sync_all()?;
    Ok(output)
}
