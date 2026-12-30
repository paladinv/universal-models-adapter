use super::*;

// Parse model search paths as data; never execute or rewrite app configuration.
fn comfy_search_paths(config: &Path, roots: &mut Vec<PathBuf>) {
    let Ok(file) = File::open(config) else { return };
    if !file.metadata().is_ok_and(|m| m.len() <= 1024 * 1024) {
        return;
    }
    let Ok(value) = serde_yaml::from_reader::<_, Value>(file) else {
        return;
    };
    let Some(sections) = value.as_object() else {
        return;
    };
    for section in sections.values().filter_map(Value::as_object) {
        let base = section
            .get("base_path")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let base = match base {
            Some(path) if path.is_absolute() => path,
            Some(path) => config.parent().unwrap_or(Path::new(".")).join(path),
            None => config.parent().unwrap_or(Path::new(".")).to_owned(),
        };
        for (key, value) in section {
            if matches!(
                key.as_str(),
                "base_path" | "is_default" | "all_model_folders"
            ) {
                continue;
            }
            if let Some(paths) = value.as_str() {
                for path in paths.lines().map(str::trim).filter(|p| !p.is_empty()) {
                    let path = base.join(path);
                    if path.is_dir() {
                        roots.push(path);
                    }
                }
            }
        }
        if section.get("all_model_folders").and_then(Value::as_bool) == Some(true) && base.is_dir()
        {
            roots.push(base);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub folders: Vec<String>,
    pub integration: String,
    pub generation: String,
    pub verification: String,
    pub note: String,
}

pub fn profiles() -> Vec<Profile> {
    [
        ("comfyui","ComfyUI",vec!["ComfyUI/models","comfyui/models"],"role_folders","comfyui","Choose the matching checkpoints, diffusion_models, vae, loras, text_encoders, or audio_encoders folder. Existing extra_model_paths.yaml stays intact."),
        ("drawthings","Draw Things",vec!["Library/Containers/com.liuliu.draw-things/Data/Documents/Models"],"managed_import","guided","Use the app's model import or a configured native model directory. PyTorch .ckpt and native Draw Things .ckpt are distinct representations."),
        ("a1111","AUTOMATIC1111",vec!["stable-diffusion-webui/models","stable-diffusion-webui/embeddings"],"role_folders","a1111","Choose the app's Stable-diffusion, VAE, Lora, or embeddings directory. Enable the local --api interface for image generation."),
        ("invokeai","InvokeAI",vec!["invokeai/models",".invokeai/models"],"managed_import","guided","Use Model Manager to register the central path with in-place installation when available; verify the registry after importing."),
        ("wangp","WanGP",vec!["WanGP/ckpts","WanGP/loras","Wan2GP/ckpts"],"role_folders","guided","Keep model definitions, high/low phases, LoRA JSON configuration, and preset references together."),
        ("stabilitymatrix","Stability Matrix",vec!["StabilityMatrix/Data/Models","StabilityMatrix/Models"],"existing_library","guided","Add its existing shared library as a scan root. Keep Stability Matrix as owner; configure the consuming package and verify there."),
        ("forge","Forge",vec!["stable-diffusion-webui-forge/models"],"role_folders","a1111","Select the matching model role directory. API model-family support depends on the installed Forge version."),
        ("sdnext","SD.Next",vec!["automatic/models","sdnext/models"],"role_folders","a1111","Respect configured root and shared component folders; verify the installed API and loader version."),
        ("swarmui","SwarmUI",vec!["SwarmUI/Models"],"role_folders","guided","Configure ModelRoot or choose the matching existing role folder. Generate through the app or its ComfyUI backend."),
        ("diffusers","Diffusers",vec![".cache/huggingface/hub"],"pipeline_path","diffusers","Use a complete local pipeline. Runtime and architecture support are determined by the installed Diffusers environment."),
        ("unsloth","Unsloth Desktop / Studio",vec![".unsloth","unsloth"],"guided_path","guided","Add the central model path through the installed release's custom-folder or native model picker. Select the image, video, or audio backend and retain matching weights, VAE, encoders/codecs, and LoRAs. Verify formats and dependencies for that backend; record the version and actual output. Use Unsloth checkpoints for training-state capture and restore."),
        ("stable_audio","Stable Audio Tools",vec!["stable-audio-tools/checkpoints"],"guided_path","guided","Load the checkpoint with its matching model config and optional pretransform/VAE in the app."),
        ("audiocraft","AudioCraft",vec![".cache/audiocraft"],"guided_path","guided","Preserve the model cache and Hugging Face codec dependencies. Use the installed application for validation."),
        ("ace_step","ACE-Step",vec!["ACE-Step/checkpoints"],"guided_path","guided","Keep the checkpoint bundle, tokenizer, encoders, and compatible LoRA dependencies together."),
        ("tts_webui","TTS-WebUI",vec!["TTS-WebUI/models","tts-generation-webui/data/models"],"guided_path","guided","Identify the extension backend and version. Use its model selector; each backend has different asset requirements."),
        ("rvc","RVC",vec!["Retrieval-based-Voice-Conversion-WebUI/assets/weights","RVC/assets/weights"],"role_folders","guided","Keep voice weights, matching retrieval index, Hubert/content encoder, and pitch model. Load each from its expected directory."),
    ].into_iter().map(|(id,name,folders,integration,generation,note)| Profile {
        id:id.into(),name:name.into(),folders:folders.into_iter().map(str::to_owned).collect(),integration:integration.into(),generation:generation.into(),verification:"unverified; record installed version and actual generation".into(),note:note.into()
    }).collect()
}

pub fn discovered(home: &Path) -> Vec<optimization::discovery::App> {
    profiles().into_iter().map(|p| {
        let mut roots = p.folders.iter().map(|f| home.join(f)).collect::<Vec<_>>();
        if p.id == "unsloth" {
            roots.push(crate::unsloth::huggingface_root(home));
        }
        if p.id == "comfyui" {
            fn installations(value:&Value, roots:&mut Vec<PathBuf>) {
                match value {
                    Value::Object(map)=>{if let Some(path)=map.get("installPath").and_then(Value::as_str){let path=PathBuf::from(path);if path.is_absolute(){for models in [path.join("ComfyUI/models"),path.join("models")]{if models.is_dir(){roots.push(models);}}}}for child in map.values(){installations(child,roots);}},
                    Value::Array(values)=>for child in values{installations(child,roots)},_=>{}
                }
            }
            if let Some(value)=read_json(&home.join("Library/Application Support/Comfy Desktop/installations.json")){installations(&value,&mut roots);}
            for root in roots.clone() {
                if let Some(parent) = root.parent() { comfy_search_paths(&parent.join("extra_model_paths.yaml"), &mut roots); }
            }
            let configs = home.join("Library/Application Support/Comfy Desktop/instance-model-paths");
            if let Ok(entries) = fs::read_dir(configs) {
                for entry in entries.take(256).flatten() {
                    if entry.path().extension().is_some_and(|e| e == "yaml" || e == "yml") { comfy_search_paths(&entry.path(), &mut roots); }
                }
            }
            roots.sort();roots.dedup();
        }
        let mut evidence = Vec::new();
        for root in &roots {
            if let Some(parent) = root.parent() {
                for marker in ["main.py","webui.py","launch.py","pyproject.toml","package.json","wgp.py"] {
                    if parent.join(marker).is_file() { evidence.push(format!("Application marker: {}",parent.join(marker).display())); }
                }
            }
        }
        if p.id == "comfyui" {
            for name in ["ComfyUI.app", "Comfy Desktop.app"] {
                for root in [PathBuf::from("/Applications").join(name), home.join("Applications").join(name)] {
                    if root.is_dir() { evidence.push(format!("Application: {}",root.display())); }
                }
            }
        }
        if p.id == "drawthings" {
            for root in [PathBuf::from("/Applications/Draw Things.app"),home.join("Applications/Draw Things.app")] {
                if root.is_dir() { evidence.push(format!("Application: {}",root.display())); }
            }
        }
        if p.id == "unsloth" {
            for root in [PathBuf::from("/Applications/Unsloth.app"),home.join("Applications/Unsloth.app")] {
                if root.is_dir() { evidence.push(format!("Application: {}",root.display())); }
            }
        }
        optimization::discovery::App { id:p.id,name:p.name.clone(),installed:!evidence.is_empty(),evidence,executable:None,
            folders:roots.into_iter().map(|path| optimization::discovery::Folder { exists:path.is_dir(),path,app:p.name.clone(),source:"Known default or app model search-path configuration; custom folders can be added".into() }).collect() }
    }).collect()
}

pub fn role_folder(app: &str, role: &str) -> Option<&'static str> {
    match (app, role) {
        ("comfyui", "vae") => Some("vae"),
        ("comfyui", "lora") => Some("loras"),
        ("comfyui", "text_encoder") => Some("text_encoders"),
        ("comfyui", "audio_codec") => Some("audio_encoders"),
        ("comfyui", "controlnet") => Some("controlnet"),
        ("comfyui", "embedding") => Some("embeddings"),
        ("comfyui", "upscaler") => Some("upscale_models"),
        ("comfyui", "conditioning") => Some("ipadapter"),
        ("comfyui", "weights") => Some("diffusion_models"),
        ("a1111" | "forge" | "sdnext", "vae") => Some("VAE"),
        ("a1111" | "forge" | "sdnext", "lora") => Some("Lora"),
        ("a1111" | "forge" | "sdnext", "weights") => Some("Stable-diffusion"),
        ("swarmui", "weights") => Some("Stable-Diffusion"),
        ("swarmui", "lora") => Some("Lora"),
        ("wangp", "lora") => Some("loras"),
        ("wangp", "weights") => Some("ckpts"),
        ("rvc", "weights") => Some("assets/weights"),
        _ => None,
    }
}

pub fn share_preview(library: &Path, asset: &str, app: &str, destination: &Path) -> Result<Value> {
    let profile = profiles()
        .into_iter()
        .find(|p| p.id == app)
        .ok_or("Unknown media application")?;
    let model = catalog(library)?
        .models
        .into_iter()
        .find(|m| m.id == asset)
        .ok_or("Asset not found")?;
    let identity = if let Some(identity) = &model.media {
        identity.clone()
    } else {
        if !uses_for(library, &model)?
            .iter()
            .any(|u| u.role == "text_encoder")
        {
            return fail("Link this language model as a compatible text encoder in a media setup before media sharing");
        }
        Identity {
            modality: "unknown".into(),
            role: "text_encoder".into(),
            family: None,
            evidence: vec![
                "Shared encoder dependency; verify generation in the target application".into(),
            ],
            confidence: "unverified".into(),
        }
    };
    let folder = role_folder(app, &identity.role);
    if folder.is_none() || !["role_folders"].contains(&profile.integration.as_str()) {
        return Ok(
            json!({"state":"guided","instructions":profile.note,"path":model.root,"role":identity.role,"attachment":null}),
        );
    }
    // The user explicitly chooses the role folder; never overwrite app configuration.
    let attachment = plan_attachment(library, asset, destination)?;
    Ok(
        json!({"state":"preview","instructions":profile.note,"suggested_folder":folder,"attachment":attachment,"compatibility":"unverified; generate in the target app before backup release"}),
    )
}
