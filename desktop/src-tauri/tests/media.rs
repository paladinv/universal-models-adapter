//! Structural media fixtures exercise storage and orchestration, not inference quality.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use uma_core::{
    self as core,
    media::{self, Component, Setup},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.build/qa")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn dir(&self, n: &str) -> PathBuf {
        let p = self.0.join(n);
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn weights(path: &Path, key: &str, seed: u8) {
    let header =
        serde_json::json!({key:{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}).to_string();
    let mut f = fs::File::create(path).unwrap();
    f.write_all(&(header.len() as u64).to_le_bytes()).unwrap();
    f.write_all(header.as_bytes()).unwrap();
    f.write_all(&[seed; 4]).unwrap();
}
fn central(library: &Path, source: &Path) -> core::Bundle {
    let model = core::scan(source).unwrap().models.remove(0);
    let plan = core::preview(library, &model).unwrap();
    core::apply(library, &plan.id).unwrap().model
}
fn setup(model: &core::Bundle) -> Setup {
    Setup {
        id: String::new(),
        name: "Media setup".into(),
        modality: "image".into(),
        family: "sdxl".into(),
        family_confirmed: true,
        components: vec![Component {
            asset_id: model.id.clone(),
            role: "weights".into(),
            optional: false,
            compatibility_evidence: String::new(),
        }],
    }
}
fn params() -> media::jobs::Parameters {
    media::jobs::Parameters {
        prompt: "Synthetic test".into(),
        negative_prompt: String::new(),
        width: 512,
        height: 512,
        frames: 17,
        seconds: 4.,
        steps: 2,
        seed: 0,
        device: "cpu".into(),
        batch: 1,
        offload: false,
        tiled: false,
    }
}

#[test]
fn standalone_roles_and_opaque_containers_are_preserved() {
    let f = Fixture::new();
    let source = f.dir("loras");
    weights(
        &source.join("sdxl_style.safetensors"),
        "lora_unet.down.weight",
        1,
    );
    fs::write(source.join("sdxl_style.json"), "{\"source\":\"fixture\"}").unwrap();
    let scan = core::scan(&source).unwrap();
    assert_eq!(scan.models.len(), 1);
    let model = &scan.models[0];
    assert_eq!(model.files.len(), 2);
    assert_eq!(model.media.as_ref().unwrap().role, "lora");
    assert_eq!(
        model.media.as_ref().unwrap().family.as_deref(),
        Some("sdxl")
    );
    let opaque = f.dir("rvc");
    fs::write(
        opaque.join("voice.pth"),
        [b"PK\x03\x04".as_slice(), &[0u8; 64]].concat(),
    )
    .unwrap();
    fs::write(opaque.join("voice.index"), b"index fixture").unwrap();
    let model = core::scan(&opaque).unwrap().models.remove(0);
    assert_eq!(model.format, core::Format::Checkpoint);
    assert_eq!(model.files.len(), 2);
    assert_eq!(model.media.unwrap().modality, "audio");
}

#[test]
fn standalone_migration_sharing_repair_and_rollback_keep_bytes() {
    let f = Fixture::new();
    let source = f.dir("vae");
    let lib = f.dir("library");
    let target = f.dir("ComfyUI/models/vae");
    weights(
        &source.join("sdxl_vae.safetensors"),
        "decoder.conv_in.weight",
        3,
    );
    let before = core::hash_file(&source.join("sdxl_vae.safetensors")).unwrap();
    let scanned = core::scan(&source).unwrap().models.remove(0);
    let job = core::preview(&lib, &scanned).unwrap();
    let job = core::apply(&lib, &job.id).unwrap();
    assert!(job.model.media.is_some());
    assert_eq!(
        core::hash_file(&source.join("sdxl_vae.safetensors")).unwrap(),
        before
    );
    let preview = media::apps::share_preview(&lib, &job.model.id, "comfyui", &target).unwrap();
    let id = preview["attachment"]["id"].as_str().unwrap();
    let attachment = core::apply_attachment(&lib, id).unwrap();
    assert!(same_file::is_same_file(
        &target.join("sdxl_vae.safetensors"),
        &job.model.root.join("sdxl_vae.safetensors")
    )
    .unwrap());
    core::detach(&lib, &attachment.id).unwrap();
    assert!(!target.join("sdxl_vae.safetensors").exists());
    core::rollback(&lib, &job.id).unwrap();
    assert_eq!(
        core::hash_file(&source.join("sdxl_vae.safetensors")).unwrap(),
        before
    );
}

#[test]
fn pipelines_require_components_and_do_not_duplicate_child_assets() {
    let f = Fixture::new();
    let p = f.dir("sdxl-pipeline");
    let unet = f.dir("sdxl-pipeline/unet");
    weights(
        &unet.join("diffusion_pytorch_model.safetensors"),
        "conv_in.weight",
        1,
    );
    fs::write(
        unet.join("config.json"),
        "{\"_class_name\":\"UNet2DConditionModel\"}",
    )
    .unwrap();
    fs::write(p.join("model_index.json"),r#"{"_class_name":"StableDiffusionXLPipeline","unet":["diffusers","UNet2DConditionModel"],"vae":["diffusers","AutoencoderKL"]}"#).unwrap();
    let invalid = core::scan(&p).unwrap();
    assert!(invalid.models.is_empty());
    assert!(invalid.warnings.iter().any(|w| w.contains("vae")));
    let vae = f.dir("sdxl-pipeline/vae");
    weights(
        &vae.join("diffusion_pytorch_model.safetensors"),
        "decoder.conv.weight",
        2,
    );
    fs::write(
        vae.join("config.json"),
        r#"{"_class_name":"AutoencoderKL"}"#,
    )
    .unwrap();
    let scan = core::scan(&p).unwrap();
    assert_eq!(scan.models.len(), 1);
    assert_eq!(scan.models[0].media.as_ref().unwrap().role, "pipeline");
    assert_eq!(scan.models[0].files.len(), 5);
    let lib = f.dir("library");
    let model = central(&lib, &p);
    assert!(model.root.join("unet/config.json").is_file());
}

#[test]
fn indexed_media_components_require_every_shard_and_recheck_before_migration() {
    let f = Fixture::new();
    let source = f.dir("text_encoders");
    let library = f.dir("library");
    weights(
        &source.join("t5-00001-of-00002.safetensors"),
        "encoder.weight",
        1,
    );
    fs::write(source.join("model.safetensors.index.json"),r#"{"weight_map":{"a":"t5-00001-of-00002.safetensors","b":"t5-00002-of-00002.safetensors"}}"#).unwrap();
    assert!(core::scan(&source).unwrap().models.is_empty());
    weights(
        &source.join("t5-00002-of-00002.safetensors"),
        "encoder.weight",
        2,
    );
    let scan = core::scan(&source).unwrap();
    assert_eq!(scan.models.len(), 1);
    assert_eq!(scan.models[0].files.len(), 3);
    assert!(core::preview(&library, &scan.models[0]).is_ok());
    fs::remove_file(source.join("t5-00002-of-00002.safetensors")).unwrap();
    assert!(core::preview(&library, &scan.models[0]).is_err());
}

#[test]
fn setup_dependencies_family_mismatch_and_unknowns_are_visible() {
    let f = Fixture::new();
    let s = f.dir("weights");
    let lib = f.dir("lib");
    weights(&s.join("sdxl.safetensors"), "weight", 7);
    let model = central(&lib, &s);
    let mut value = setup(&model);
    assert!(media::check(&value, std::slice::from_ref(&model)).ready);
    value.family = "flux".into();
    assert!(!media::check(&value, std::slice::from_ref(&model))
        .issues
        .is_empty());
    value.family = "sdxl".into();
    value.family_confirmed = false;
    assert!(!media::check(&value, std::slice::from_ref(&model))
        .unknown
        .is_empty());
    value.family_confirmed = true;
    value.components.push(Component {
        asset_id: "missing".into(),
        role: "vae".into(),
        optional: false,
        compatibility_evidence: String::new(),
    });
    assert!(!media::check(&value, std::slice::from_ref(&model)).ready);
    assert!(media::save_setup(&lib, value).is_err());
}

#[test]
fn persisted_setup_export_is_independent_complete_and_hash_verified() {
    let f = Fixture::new();
    let s = f.dir("weights");
    let lib = f.dir("lib");
    let dest = f.dir("mobile");
    weights(&s.join("sdxl.safetensors"), "weight", 4);
    let model = central(&lib, &s);
    let saved = media::save_setup(&lib, setup(&model)).unwrap();
    assert_eq!(media::setups(&lib).unwrap()[0].id, saved.id);
    let output = media::export_setup(&lib, &saved.id, &dest).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("uma-setup.json")).unwrap()).unwrap();
    let relative = manifest["components"][0]["files"][0].as_str().unwrap();
    let original = model.root.join(&model.files[0].path);
    assert_eq!(
        core::hash_file(&output.join(relative)).unwrap(),
        core::hash_file(&original).unwrap()
    );
    assert!(!same_file::is_same_file(&output.join(relative), &original).unwrap());
    assert!(media::export_setup(&lib, &saved.id, &lib).is_err());
    media::delete_setup(&lib, &saved.id).unwrap();
    assert!(media::setups(&lib).unwrap().is_empty());
}

#[test]
fn explicit_download_selection_never_fetches_competing_variants() {
    use core::download::{select, RemoteFile, Repository};
    let repo = Repository {
        repo: "owner/media".into(),
        revision: "abc".into(),
        license: "fixture".into(),
        files: [
            "vae/fp16.safetensors",
            "vae/fp32.safetensors",
            "model_index.json",
        ]
        .into_iter()
        .map(|n| RemoteFile {
            name: n.into(),
            bytes: Some(32),
            sha256: None,
        })
        .collect(),
    };
    let selected = select(
        &repo,
        r#"media:["vae/fp16.safetensors","model_index.json"]"#,
    )
    .unwrap();
    assert_eq!(selected.len(), 2);
    assert!(!selected.iter().any(|f| f.name.contains("fp32")));
    assert!(select(&repo, r#"media:["../escape.safetensors"]"#).is_err());
    assert!(select(&repo, r#"media:["model_index.json","model_index.json"]"#).is_err());
}

#[test]
fn estimates_respond_to_video_frames_batch_and_offloading_without_claiming_fit() {
    let f = Fixture::new();
    let s = f.dir("weights");
    let lib = f.dir("lib");
    weights(&s.join("sdxl.safetensors"), "weight", 4);
    let model = central(&lib, &s);
    let mut setup = setup(&model);
    setup.modality = "video".into();
    let mut p = params();
    let low = media::jobs::estimate(&setup, std::slice::from_ref(&model), &p).unwrap();
    p.frames = 65;
    p.batch = 2;
    p.offload = true;
    let high = media::jobs::estimate(&setup, &[model], &p).unwrap();
    assert!(high["working_bytes_high"].as_u64() > low["working_bytes_high"].as_u64());
    assert!(high["gpu_weight_bytes"].is_null());
    assert_eq!(high["confidence"], "low");
}

#[test]
fn guided_records_require_version_and_evidence_and_runtime_rejects_remote_endpoints() {
    let f = Fixture::new();
    let s = f.dir("weights");
    let lib = f.dir("lib");
    weights(&s.join("sdxl.safetensors"), "weight", 4);
    let model = central(&lib, &s);
    let setup = media::save_setup(&lib, setup(&model)).unwrap();
    assert!(media::jobs::record_validation(&lib, &setup.id, "invokeai", "", "claimed").is_err());
    let record = media::jobs::record_validation(
        &lib,
        &setup.id,
        "invokeai",
        "fixture-1",
        "Synthetic orchestration evidence; no inference claim",
    )
    .unwrap();
    assert_eq!(record.state, "guided_verified");
    let preview = media::apps::share_preview(&lib, &model.id, "unsloth", &s).unwrap();
    assert_eq!(preview["state"], "guided");
    assert!(preview["attachment"].is_null());
    assert!(media::jobs::record_validation(&lib, &setup.id, "unsloth", "fixture", "").is_err());
    let validation = media::jobs::record_validation(
        &lib,
        &setup.id,
        "unsloth",
        "fixture-1",
        "Synthetic Unsloth integration fixture; no inference claim",
    )
    .unwrap();
    assert_eq!(validation.runtime, "unsloth");
    assert_eq!(validation.state, "guided_verified");
    let record = media::jobs::generate(
        &lib,
        media::jobs::Request {
            setup_id: setup.id,
            runtime: "comfyui".into(),
            executable: None,
            endpoint: Some("https://outside.example".into()),
            parameters: params(),
            workflow: Some(serde_json::json!({})),
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(record.state, "failed");
    assert!(record.error.unwrap().contains("local"));
    assert_eq!(media::jobs::history(&lib).unwrap().len(), 3);
}

#[test]
fn app_profiles_keep_managed_imports_and_installed_evidence_distinct() {
    let f = Fixture::new();
    f.dir("ComfyUI/models");
    let configs = f.dir("Library/Application Support/Comfy Desktop/instance-model-paths");
    let shared = f.dir("Shared models");
    let vae = f.dir("Shared models/vae");
    let loras = f.dir("Shared models/loras");
    fs::write(configs.join("installed.yaml"), format!("desktop:\n  base_path: '{}'\n  is_default: true\n  vae: vae/\n  loras: |-\n    loras/\n    missing/\n", shared.display())).unwrap();
    let apps = media::apps::discovered(&f.0);
    assert_eq!(apps.len(), 16);
    let comfy = apps.iter().find(|a| a.id == "comfyui").unwrap();
    assert_eq!(comfy.installed, !comfy.evidence.is_empty());
    assert!(!comfy
        .evidence
        .iter()
        .any(|e| e == &format!("Application: {}", f.0.join("ComfyUI/models").display())));
    assert!(comfy.folders.iter().any(|f| f.exists));
    assert!(comfy.folders.iter().any(|f| f.path == vae));
    assert!(comfy.folders.iter().any(|f| f.path == loras));
    assert!(!comfy.folders.iter().any(|f| f.path.ends_with("missing")));
    let profiles = media::apps::profiles();
    let unsloth = profiles.iter().find(|a| a.id == "unsloth").unwrap();
    assert_eq!(unsloth.integration, "guided_path");
    assert_eq!(unsloth.generation, "guided");
    let discovered = core::optimization::discovery::discover_at(&f.0);
    assert_eq!(discovered.iter().filter(|a| a.id == "unsloth").count(), 1);
    assert_eq!(
        profiles
            .iter()
            .find(|a| a.id == "invokeai")
            .unwrap()
            .integration,
        "managed_import"
    );
    assert_eq!(
        profiles
            .iter()
            .find(|a| a.id == "stabilitymatrix")
            .unwrap()
            .integration,
        "existing_library"
    );
}

#[test]
fn host_media_names_and_tts_architecture_have_candidate_identities() {
    let f = Fixture::new();
    let models = f.dir("models");
    for (name, modality, role, family) in [
        (
            "minimax_h3_video_vae_fp16.safetensors",
            "video",
            "vae",
            "minimax_h3",
        ),
        (
            "minimax_h3_audio_vae_fp32.safetensors",
            "audio",
            "vae",
            "minimax_h3",
        ),
        (
            "fasth3_omniref_int8.safetensors",
            "video",
            "weights",
            "minimax_h3",
        ),
        (
            "z_image_turbo_bf16.safetensors",
            "image",
            "weights",
            "z_image",
        ),
    ] {
        let folder = models.join(name.trim_end_matches(".safetensors"));
        fs::create_dir(&folder).unwrap();
        weights(&folder.join(name), "weight", 4);
        let scan = core::scan(&folder).unwrap();
        let identity = scan.models[0].media.as_ref().unwrap();
        assert_eq!(identity.modality, modality, "{name}");
        assert_eq!(identity.role, role, "{name}");
        assert_eq!(identity.family.as_deref(), Some(family), "{name}");
        assert_eq!(identity.confidence, "unverified");
    }
    let tts = f.dir("phonon");
    weights(&tts.join("model.safetensors"), "weight", 4);
    fs::write(
        tts.join("config.json"),
        r#"{"architectures":["GradiumPhononTTSForConditionalGeneration"]}"#,
    )
    .unwrap();
    let scan = core::scan(&tts).unwrap();
    assert_eq!(scan.models[0].media.as_ref().unwrap().modality, "audio");
}

#[cfg(unix)]
#[test]
fn scanner_does_not_follow_media_components_outside_selected_root() {
    let f = Fixture::new();
    let source = f.dir("models");
    let outside = f.dir("outside");
    weights(&outside.join("sdxl.safetensors"), "weight", 5);
    std::os::unix::fs::symlink(
        outside.join("sdxl.safetensors"),
        source.join("sdxl.safetensors"),
    )
    .unwrap();
    let scan = core::scan(&source).unwrap();
    assert!(scan.models.is_empty());
    assert!(!scan.warnings.is_empty());
}

#[test]
fn identity_corrections_preserve_file_hashes_and_require_evidence() {
    let f = Fixture::new();
    let source = f.dir("weights");
    let library = f.dir("library");
    weights(&source.join("model.safetensors"), "weight", 8);
    let model = central(&library, &source);
    let mut identity = model.media.clone().unwrap();
    identity.family = Some("flux".into());
    identity.evidence = vec![];
    assert!(media::update_identity(&library, &model.id, identity.clone()).is_err());
    identity.evidence = vec!["Synthetic metadata correction fixture".into()];
    let updated = media::update_identity(&library, &model.id, identity).unwrap();
    assert_eq!(updated.media.unwrap().confidence, "user_confirmed");
    assert_eq!(updated.files[0].hash, model.files[0].hash);
    assert_eq!(
        core::catalog(&library).unwrap().models[0]
            .media
            .as_ref()
            .unwrap()
            .family
            .as_deref(),
        Some("flux")
    );
}

#[test]
#[ignore = "Requires a local Python Diffusers environment and an explicitly supplied synthetic pipeline"]
fn installed_diffusers_generates_and_derives_from_shared_pipeline() {
    let python = PathBuf::from(std::env::var("UMA_MEDIA_PYTHON").expect("UMA_MEDIA_PYTHON"));
    let fixture = PathBuf::from(std::env::var("UMA_MEDIA_PIPELINE").expect("UMA_MEDIA_PIPELINE"));
    let f = Fixture::new();
    let source = f.dir("synthetic-pipeline");
    let library = f.dir("library");
    for e in walkdir::WalkDir::new(&fixture) {
        let e = e.unwrap();
        let relative = e.path().strip_prefix(&fixture).unwrap();
        if relative.as_os_str().is_empty() {
            continue;
        }
        if e.file_type().is_dir() {
            fs::create_dir_all(source.join(relative)).unwrap();
        } else {
            fs::copy(e.path(), source.join(relative)).unwrap();
        }
    }
    let model = central(&library, &source);
    let mut setup = setup(&model);
    setup.family = model
        .media
        .as_ref()
        .unwrap()
        .family
        .clone()
        .expect("Pipeline family");
    setup.components[0].role = "pipeline".into();
    let setup = media::save_setup(&library, setup).unwrap();
    let mut parameters = params();
    parameters.width = 64;
    parameters.height = 64;
    parameters.steps = 2;
    parameters.device = "cpu".into();
    let record = media::jobs::generate(
        &library,
        media::jobs::Request {
            setup_id: setup.id.clone(),
            runtime: "diffusers".into(),
            executable: Some(python.clone()),
            endpoint: None,
            parameters,
            workflow: None,
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        record.state,
        "complete",
        "{:?}\n{}",
        record.error,
        fs::read_to_string(
            library
                .join("media-output")
                .join(&record.id)
                .join("runtime.log")
        )
        .unwrap_or_default()
    );
    assert_eq!(record.outputs.len(), 1);
    assert!(fs::metadata(&record.outputs[0]).unwrap().len() > 100);
    assert!(media::output(&library, &record.id, 0)
        .unwrap()
        .starts_with("data:image/png;base64,"));
    let variant = media::jobs::derive(
        &library,
        &setup.id,
        "fp16",
        &python,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(variant.state, "awaiting_validation", "{:?}", variant.error);
    assert!(variant.metrics["derived_asset_ids"]
        .as_array()
        .is_some_and(|v| !v.is_empty()));
    for file in &model.files {
        assert_eq!(
            core::hash_file(&model.root.join(&file.path)).unwrap(),
            (file.hash.clone(), file.bytes)
        );
    }
}

#[test]
fn shared_language_encoder_tracks_consumers_and_guards_cleanup() {
    let f = Fixture::new();
    let lib = f.dir("library");
    let source = f.dir("language-checkpoint");
    fs::write(source.join("config.json"), r#"{"model_type":"llama"}"#).unwrap();
    weights(&source.join("model.safetensors"), "weight", 101);
    let encoder = central(&lib, &source);
    assert!(encoder.media.is_none());
    let image_source = f.dir("image");
    weights(&image_source.join("sdxl.safetensors"), "weight", 102);
    let image = central(&lib, &image_source);
    let video_source = f.dir("video");
    weights(&video_source.join("wan.safetensors"), "weight", 103);
    let video = central(&lib, &video_source);
    let destination = f.dir("comfy-text-encoders");
    assert!(media::apps::share_preview(&lib, &encoder.id, "comfyui", &destination).is_err());
    let mut first = setup(&image);
    first.name = "Image with shared language encoder".into();
    first.components.push(Component {
        asset_id: encoder.id.clone(),
        role: "text_encoder".into(),
        optional: false,
        compatibility_evidence: String::new(),
    });
    assert!(!media::check(&first, &core::catalog(&lib).unwrap().models).ready);
    first.components[1].compatibility_evidence = "Synthetic binding: original revision, FP32, matching tokenizer/config and image workflow; no real compatibility claim".into();
    let first = media::save_setup(&lib, first).unwrap();
    let mut second = setup(&video);
    second.name = "Video with the same encoder".into();
    second.modality = "video".into();
    second.family = "wan".into();
    second.components.push(first.components[1].clone());
    let second = media::save_setup(&lib, second).unwrap();
    let catalog = core::catalog(&lib).unwrap();
    assert!(catalog
        .models
        .iter()
        .find(|m| m.id == encoder.id)
        .unwrap()
        .media
        .is_none());
    assert_eq!(catalog.models.len(), 3); // two generators and one shared encoder, never one per setup
    assert_eq!(
        media::check(&first, &catalog.models).unique_bytes,
        image.bytes + encoder.bytes
    );
    let uses: Vec<_> = catalog
        .model_uses
        .iter()
        .filter(|u| u.asset_id == encoder.id)
        .collect();
    assert_eq!(uses.len(), 2);
    assert!(uses
        .iter()
        .all(|u| u.role == "text_encoder" && !u.validated));
    let preview = media::apps::share_preview(&lib, &encoder.id, "comfyui", &destination).unwrap();
    assert!(preview["attachment"].is_object());
    let job = catalog
        .jobs
        .iter()
        .find(|j| j.model.id == encoder.id)
        .unwrap();
    let backups: Vec<_> = job.entries.iter().map(|e| e.backup.clone()).collect();
    assert!(core::finalize(&lib, &job.id)
        .unwrap_err()
        .to_string()
        .contains("dependent media setup"));
    assert!(backups.iter().all(|p| p.exists()));
    // Matching weight bytes under another filename retain both dependencies;
    // a precision/weight variant sharing only config bytes does not.
    let alias_dir = f.dir("alias");
    fs::copy(
        encoder.root.join("model.safetensors"),
        alias_dir.join("text_encoder.safetensors"),
    )
    .unwrap();
    let alias = core::scan(&alias_dir).unwrap().models.remove(0);
    assert_eq!(media::uses_for(&lib, &alias).unwrap().len(), 2);
    let mut changed = encoder.clone();
    changed.id = "different-precision".into();
    changed
        .files
        .iter_mut()
        .find(|a| a.path.to_string_lossy().ends_with("safetensors"))
        .unwrap()
        .hash = "different-weight-bytes".into();
    assert!(media::uses_for(&lib, &changed).unwrap().is_empty());
    media::jobs::record_validation(
        &lib,
        &first.id,
        "comfyui",
        "synthetic-1",
        "Synthetic generation evidence, no inference claim",
    )
    .unwrap();
    assert!(core::finalize(&lib, &job.id).is_err()); // video still unverified
    media::jobs::record_validation(
        &lib,
        &second.id,
        "comfyui",
        "synthetic-1",
        "Synthetic video generation evidence, no inference claim",
    )
    .unwrap();
    let mut revised = first.clone();
    revised.components[1]
        .compatibility_evidence
        .push_str("; binding revised");
    let revised = media::save_setup(&lib, revised).unwrap();
    assert!(core::finalize(&lib, &job.id).is_err()); // stale generation evidence
    media::jobs::record_validation(
        &lib,
        &revised.id,
        "comfyui",
        "synthetic-1",
        "Synthetic revised setup validation",
    )
    .unwrap();
    core::finalize(&lib, &job.id).unwrap();
    assert!(backups.iter().all(|p| !p.exists()));
    assert!(encoder.root.join("model.safetensors").is_file());
}
