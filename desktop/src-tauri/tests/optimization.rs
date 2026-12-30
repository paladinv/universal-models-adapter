//! Plan orchestration and recovery with synthetic model structures; no inference claims.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use uma_core::{
    catalog,
    guided::ScanFolder,
    hash_file,
    optimization::{self, Edit, Plan},
    scan,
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
    fn dir(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn gguf(path: &Path, seed: u8) {
    let mut f = fs::File::create(path).unwrap();
    f.write_all(b"GGUF").unwrap();
    f.write_all(&3u32.to_le_bytes()).unwrap();
    f.write_all(&1u64.to_le_bytes()).unwrap();
    f.write_all(&0u64.to_le_bytes()).unwrap();
    // One actual F32 tensor descriptor, so precision is determined from metadata, not the filename.
    f.write_all(&1u64.to_le_bytes()).unwrap();
    f.write_all(b"x").unwrap();
    f.write_all(&1u32.to_le_bytes()).unwrap();
    f.write_all(&1u64.to_le_bytes()).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&0u64.to_le_bytes()).unwrap();
    f.write_all(&vec![seed; 8192]).unwrap();
}
fn checkpoint(path: &Path, multimodal: bool) {
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join("config.json"),
        if multimodal {
            r#"{"model_type":"llava","vision_config":{}}"#
        } else {
            r#"{"model_type":"llama"}"#
        },
    )
    .unwrap();
    let header = br#"{"weight":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
    let mut file = fs::File::create(path.join("model.safetensors")).unwrap();
    file.write_all(&(header.len() as u64).to_le_bytes())
        .unwrap();
    file.write_all(header).unwrap();
    file.write_all(&[0; 4]).unwrap();
    fs::write(path.join("tokenizer.json"), "{}").unwrap();
}
fn central_only(mut plan: Plan) -> Plan {
    let edits = plan
        .actions
        .iter()
        .map(|a| Edit {
            id: a.id.clone(),
            selected: a.kind == "centralize",
            settings: a.settings.clone(),
        })
        .collect();
    let tools = plan.tools.clone();
    plan = optimization::edit(&plan.library, &plan.id, plan.revision, edits, tools).unwrap();
    plan
}
fn basic() -> (Fixture, PathBuf, PathBuf, Plan) {
    let f = Fixture::new();
    let lib = f.dir("library");
    let src = f.dir("source");
    gguf(&src.join("model.gguf"), 7);
    let plan = optimization::scan_plan(
        &lib,
        vec![ScanFolder {
            path: src.clone(),
            app: "Fixture app".into(),
        }],
    )
    .unwrap();
    (f, lib, src, central_only(plan))
}
#[test]
fn scan_and_edit_are_review_only_and_unique_models_are_included() {
    let (_f, lib, src, plan) = basic();
    let original = hash_file(&src.join("model.gguf")).unwrap();
    assert_eq!(plan.models.len(), 1);
    assert!(plan.models[0].floating_point);
    assert_eq!(plan.actions.iter().filter(|a| a.selected).count(), 1);
    assert!(!lib.join("objects").exists());
    assert!(!lib.join("models").exists());
    assert!(catalog(&lib).unwrap().jobs.is_empty());
    assert_eq!(hash_file(&src.join("model.gguf")).unwrap(), original);
    assert_eq!(optimization::list(&lib).unwrap().len(), 1);
    assert!(plan
        .actions
        .iter()
        .filter(|a| matches!(a.kind.as_str(), "convert" | "merge" | "retire" | "setup"))
        .all(|a| !a.selected));
}
#[test]
fn revision_guard_and_destination_escape_prevent_execution() {
    let (_f, lib, src, mut plan) = basic();
    let id = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap()
        .id
        .clone();
    let mut settings = plan
        .actions
        .iter()
        .find(|a| a.id == id)
        .unwrap()
        .settings
        .clone();
    settings.destination = "../outside".into();
    let old = plan.revision;
    plan = optimization::edit(
        &lib,
        &plan.id,
        old,
        vec![Edit {
            id: id.clone(),
            selected: true,
            settings,
        }],
        plan.tools.clone(),
    )
    .unwrap();
    assert!(optimization::edit(&lib, &plan.id, old, vec![], plan.tools.clone()).is_err());
    let result =
        optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(false))
            .unwrap();
    assert_eq!(
        result.actions.iter().find(|a| a.id == id).unwrap().state,
        "blocked"
    );
    assert!(src.join("model.gguf").is_file());
    assert!(!lib.join("objects").exists());
}
#[test]
fn plan_execution_verification_cleanup_and_reload() {
    let (_f, lib, src, plan) = basic();
    assert!(optimization::execute(
        &lib,
        &plan.id,
        plan.revision,
        false,
        &AtomicBool::new(false)
    )
    .is_err());
    let plan = optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(false))
        .unwrap();
    let action = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap();
    assert_eq!(action.state, "awaiting_verification");
    let id = action.id.clone();
    assert!(optimization::finish_action(&lib, &plan.id, &id, false).is_err());
    assert!(optimization::verify_action(&lib, &plan.id, &id, vec![], false).is_err());
    let plan = optimization::verify_action(&lib, &plan.id, &id, vec!["Fixture app".into()], false)
        .unwrap();
    let output = plan
        .actions
        .iter()
        .find(|a| a.id == id)
        .unwrap()
        .output
        .clone()
        .unwrap();
    assert!(
        same_file::is_same_file(src.join("model.gguf"), output.root.join("model.gguf")).unwrap()
    );
    let plan = optimization::finish_action(&lib, &plan.id, &id, false).unwrap();
    assert!(
        plan.actions
            .iter()
            .find(|a| a.id == id)
            .unwrap()
            .cleanup_complete
    );
    assert_eq!(
        optimization::load(&lib, &plan.id).unwrap().revision,
        plan.revision
    );
    assert_eq!(catalog(&lib).unwrap().backup_bytes, 0);
}
#[test]
fn source_changes_fail_without_mutating_originals_and_independent_actions_continue() {
    let (f, lib, src, _plan) = basic();
    let second = f.dir("second");
    gguf(&second.join("other.gguf"), 8);
    let plan = optimization::scan_plan(
        &lib,
        vec![
            ScanFolder {
                path: src.clone(),
                app: "A".into(),
            },
            ScanFolder {
                path: second.clone(),
                app: "B".into(),
            },
        ],
    )
    .unwrap();
    let plan = central_only(plan);
    fs::write(src.join("model.gguf"), "changed").unwrap();
    let plan = optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(false))
        .unwrap();
    assert!(plan
        .actions
        .iter()
        .any(|a| a.kind == "centralize" && a.state == "failed"));
    assert!(plan
        .actions
        .iter()
        .any(|a| a.kind == "centralize" && a.state == "awaiting_verification"));
    assert_eq!(
        fs::read_to_string(src.join("model.gguf")).unwrap(),
        "changed"
    );
}
#[test]
fn overlapping_roots_and_existing_hard_links_do_not_create_phantom_savings() {
    let f = Fixture::new();
    let lib = f.dir("library");
    let root = f.dir("models");
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    gguf(&root.join("one.gguf"), 9);
    fs::hard_link(root.join("one.gguf"), nested.join("renamed.gguf")).unwrap();
    let plan = optimization::scan_plan(
        &lib,
        vec![
            ScanFolder {
                path: root,
                app: "A".into(),
            },
            ScanFolder {
                path: nested,
                app: "B".into(),
            },
        ],
    )
    .unwrap();
    assert_eq!(plan.models.len(), 1);
    assert_eq!(plan.models[0].copies.len(), 2);
    assert_eq!(plan.estimates.recoverable_after_cleanup, 0);
}
#[test]
fn interrupted_plan_resumes_and_rolls_back_source_references() {
    let (_f, lib, src, plan) = basic();
    let original = hash_file(&src.join("model.gguf")).unwrap();
    let plan =
        optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(true)).unwrap();
    assert_eq!(plan.state, "paused");
    assert!(catalog(&lib).unwrap().jobs.is_empty());
    let plan = optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(false))
        .unwrap();
    let action = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap();
    let output = action.output.clone().unwrap();
    let plan = optimization::finish_action(&lib, &plan.id, &action.id, true).unwrap();
    assert!(plan
        .actions
        .iter()
        .any(|a| a.kind == "centralize" && a.state == "rolled_back"));
    assert_eq!(hash_file(&src.join("model.gguf")).unwrap(), original);
    assert!(
        !same_file::is_same_file(src.join("model.gguf"), output.root.join("model.gguf")).unwrap()
    );
}
#[cfg(unix)]
#[test]
fn symbolic_source_references_can_be_verified_and_cleaned_up() {
    let f = Fixture::new();
    let lib = f.dir("library");
    let src = f.dir("source");
    gguf(&src.join("model.gguf"), 11);
    let copy = uma_core::guided::ModelCopy {
        model: scan(&src).unwrap().models.remove(0),
        apps: vec!["Fixture".into()],
        on_library_volume: true,
    };
    let job = uma_core::guided::preview_copies(&lib, vec![copy]).unwrap();
    let entry = &job.entries[0];
    // Simulate the reference used when the source is on another filesystem volume.
    std::os::unix::fs::symlink(&entry.destination, entry.backup.with_extension("link")).unwrap();
    let job = uma_core::apply(&lib, &job.id).unwrap();
    assert!(fs::symlink_metadata(&job.entries[0].source)
        .unwrap()
        .file_type()
        .is_symlink());
    uma_core::guided::record_verification(&lib, &job.id, &[0]).unwrap();
    uma_core::finalize(&lib, &job.id).unwrap();
    assert!(!entry.backup.exists());
}
#[test]
fn adapters_need_original_base_provenance_and_modalities_need_checks() {
    let f = Fixture::new();
    let lib = f.dir("library");
    let base = f.dir("base");
    checkpoint(&base, true);
    let adapter = f.dir("adapter");
    fs::write(adapter.join("adapter_config.json"),r#"{"peft_type":"LORA","base_model_name_or_path":"owner/base","revision":"original-commit"}"#).unwrap();
    fs::copy(
        base.join("model.safetensors"),
        adapter.join("adapter_model.safetensors"),
    )
    .unwrap();
    let plan = optimization::scan_plan(
        &lib,
        vec![
            ScanFolder {
                path: base,
                app: "Fixture".into(),
            },
            ScanFolder {
                path: adapter,
                app: "Unsloth".into(),
            },
        ],
    )
    .unwrap();
    assert_eq!(plan.adapters.len(), 1);
    assert!(plan.models[0].multimodal);
    let merge = plan.actions.iter().find(|a| a.kind == "merge").unwrap();
    assert!(merge.blocked_reason.is_some());
    let plan = central_only(plan);
    let plan = optimization::execute(&lib, &plan.id, plan.revision, true, &AtomicBool::new(false))
        .unwrap();
    let central = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap();
    assert!(optimization::verify_action(
        &lib,
        &plan.id,
        &central.id,
        vec!["Fixture".into()],
        false
    )
    .is_err());
    optimization::verify_action(&lib, &plan.id, &central.id, vec!["Fixture".into()], true).unwrap();
}
#[cfg(unix)]
#[test]
fn symlinked_destination_does_not_escape_library() {
    let (f, lib, _src, plan) = basic();
    let outside = f.dir("outside");
    std::os::unix::fs::symlink(&outside, lib.join("models")).unwrap();
    let plan =
        optimization::edit(&lib, &plan.id, plan.revision, vec![], plan.tools.clone()).unwrap();
    assert!(plan
        .actions
        .iter()
        .filter(|a| a.kind == "centralize")
        .all(|a| a.blocked_reason.is_some()));
}

#[test]
#[ignore = "Requires an explicitly supplied local full-precision fixture, Apple Silicon, and installed MLX-LM"]
fn installed_mlx_tools_convert_and_generate_without_touching_originals() {
    use std::process::Command;
    let source = PathBuf::from(
        std::env::var_os("UMA_OPTIMIZATION_SOURCE").expect("Set UMA_OPTIMIZATION_SOURCE"),
    );
    let python = PathBuf::from(
        std::env::var_os("UMA_OPTIMIZATION_PYTHON").expect("Set UMA_OPTIMIZATION_PYTHON"),
    );
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let original = scan(&source).unwrap().models.remove(0);
    let plan = optimization::scan_plan(
        &library,
        vec![ScanFolder {
            path: source.clone(),
            app: "QA runtime".into(),
        }],
    )
    .unwrap();
    let convert_id = plan
        .actions
        .iter()
        .find(|a| a.kind == "convert" && a.source_action.is_none())
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| {
            let mut settings = a.settings.clone();
            if a.id == convert_id {
                settings.recipe = "mlx_4".into();
            }
            Edit {
                id: a.id.clone(),
                selected: a.id == convert_id,
                settings,
            }
        })
        .collect();
    let mut tools = plan.tools.clone();
    tools.python = Some(python.clone());
    let plan = optimization::edit(&library, &plan.id, plan.revision, edits, tools).unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let action = plan.actions.iter().find(|a| a.id == convert_id).unwrap();
    assert_eq!(action.state, "awaiting_verification", "{:?}", action.error);
    let output = action.output.as_ref().unwrap();
    assert_eq!(output.format, uma_core::Format::Mlx);
    let generated=Command::new(&python).args(["-I","-c","import sys; import mlx.core as mx; mx.set_default_device(mx.cpu); from mlx_lm import load, generate; model, tokenizer=load(sys.argv[1]); print(generate(model,tokenizer,prompt='hello',max_tokens=4,verbose=False))"]).arg(&output.root).output().unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    assert!(!generated.stdout.is_empty());
    for file in &original.files {
        assert_eq!(
            hash_file(&source.join(&file.path)).unwrap(),
            (file.hash.clone(), file.bytes)
        );
    }
    optimization::verify_action(
        &library,
        &plan.id,
        &convert_id,
        vec!["local runtime".into()],
        false,
    )
    .unwrap();
}

#[test]
fn retirement_requires_verified_variant_and_remains_recoverable() {
    let (_fixture, library, source, plan) = basic();
    let conversion = plan
        .actions
        .iter()
        .find(|a| a.kind == "convert" && a.source_action.is_none())
        .unwrap()
        .id
        .clone();
    let retirement = plan
        .actions
        .iter()
        .find(|a| a.kind == "retire")
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| Edit {
            id: a.id.clone(),
            selected: a.id == conversion || a.id == retirement,
            settings: a.settings.clone(),
        })
        .collect();
    let mut plan =
        optimization::edit(&library, &plan.id, plan.revision, edits, plan.tools.clone()).unwrap();
    // A verified derived result, representing a completed conversion journal entry.
    let derived = library.join("models/derived");
    fs::create_dir_all(&derived).unwrap();
    gguf(&derived.join("derived.gguf"), 22);
    let output = scan(&derived).unwrap().models.remove(0);
    let action = plan
        .actions
        .iter_mut()
        .find(|a| a.id == conversion)
        .unwrap();
    action.state = "complete".into();
    action.output = Some(output);
    action.verified_apps.insert("Fixture app".into());
    rusqlite::Connection::open(library.join("catalog.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE optimization_plans SET data=?1 WHERE id=?2",
            rusqlite::params![serde_json::to_string(&plan).unwrap(), plan.id],
        )
        .unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let action = plan.actions.iter().find(|a| a.id == retirement).unwrap();
    assert_eq!(action.state, "complete", "{:?}", action.error);
    assert!(!source.join("model.gguf").exists());
    assert!(action.retired_files[0].backup.exists());
    assert!(catalog(&library).unwrap().backup_bytes > 0);
    optimization::finish_action(&library, &plan.id, &retirement, true).unwrap();
    assert!(source.join("model.gguf").exists());
}

#[test]
#[ignore = "Requires explicit local full-precision model, adapter fixture, and PEFT environment"]
fn installed_peft_merges_adapter_and_matches_original_adapter_inference() {
    use std::process::Command;
    let source = PathBuf::from(
        std::env::var_os("UMA_OPTIMIZATION_SOURCE").expect("Set UMA_OPTIMIZATION_SOURCE"),
    );
    let adapter = PathBuf::from(
        std::env::var_os("UMA_OPTIMIZATION_ADAPTER").expect("Set UMA_OPTIMIZATION_ADAPTER"),
    );
    let python = PathBuf::from(
        std::env::var_os("UMA_OPTIMIZATION_PYTHON").expect("Set UMA_OPTIMIZATION_PYTHON"),
    );
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let original = hash_file(&adapter.join("adapter_model.safetensors")).unwrap();
    let plan = optimization::scan_plan(
        &library,
        vec![
            ScanFolder {
                path: source.clone(),
                app: "Fixture".into(),
            },
            ScanFolder {
                path: adapter.clone(),
                app: "Adapter".into(),
            },
        ],
    )
    .unwrap();
    let id = plan
        .actions
        .iter()
        .find(|a| a.kind == "merge")
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| {
            let mut settings = a.settings.clone();
            if a.id == id {
                settings.base_key = plan.models[0].key.clone();
                settings.base_provenance = "synthetic-original-v1: generated local fixture".into();
            }
            Edit {
                id: a.id.clone(),
                selected: a.id == id,
                settings,
            }
        })
        .collect();
    let mut tools = plan.tools.clone();
    tools.python = Some(python.clone());
    let plan = optimization::edit(&library, &plan.id, plan.revision, edits, tools).unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let action = plan.actions.iter().find(|a| a.id == id).unwrap();
    assert_eq!(action.state, "awaiting_verification", "{:?}", action.error);
    let output = action.output.as_ref().unwrap();
    let compared=Command::new(&python).args(["-I","-c","import sys,torch; from transformers import AutoModelForCausalLM; from peft import PeftModel; base=AutoModelForCausalLM.from_pretrained(sys.argv[1],local_files_only=True); adapted=PeftModel.from_pretrained(base,sys.argv[2],local_files_only=True).eval(); merged=AutoModelForCausalLM.from_pretrained(sys.argv[3],local_files_only=True).eval(); x=torch.tensor([[1,3,4]]); a=adapted(x).logits; b=merged(x).logits; assert torch.allclose(a,b,atol=1e-5,rtol=1e-4), (a-b).abs().max(); print('Merged inference matches base plus adapter')"]).arg(&source).arg(&adapter).arg(&output.root).output().unwrap();
    assert!(
        compared.status.success(),
        "{}",
        String::from_utf8_lossy(&compared.stderr)
    );
    assert_eq!(
        hash_file(&adapter.join("adapter_model.safetensors")).unwrap(),
        original
    );
}

#[test]
#[ignore = "Requires explicitly supplied local converter checkout, quantizer and full-precision fixture"]
fn installed_llama_tools_convert_and_quantize_gguf() {
    let source = PathBuf::from(std::env::var_os("UMA_OPTIMIZATION_SOURCE").expect("Set source"));
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let plan = optimization::scan_plan(
        &library,
        vec![ScanFolder {
            path: source.clone(),
            app: "Fixture".into(),
        }],
    )
    .unwrap();
    let id = plan
        .actions
        .iter()
        .find(|a| a.kind == "convert" && a.source_action.is_none())
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| {
            let mut settings = a.settings.clone();
            if a.id == id {
                settings.recipe = "gguf_q4_k_m".into();
            }
            Edit {
                id: a.id.clone(),
                selected: a.id == id,
                settings,
            }
        })
        .collect();
    let mut tools = plan.tools.clone();
    tools.python = Some(std::env::var_os("UMA_OPTIMIZATION_PYTHON").unwrap().into());
    tools.converter = Some(std::env::var_os("UMA_GGUF_CONVERTER").unwrap().into());
    tools.quantizer = Some(std::env::var_os("UMA_GGUF_QUANTIZER").unwrap().into());
    let plan = optimization::edit(&library, &plan.id, plan.revision, edits, tools).unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let action = plan.actions.iter().find(|a| a.id == id).unwrap();
    assert_eq!(action.state, "awaiting_verification", "{:?}", action.error);
    assert_eq!(
        action.output.as_ref().unwrap().format,
        uma_core::Format::Gguf
    );
    assert!(source.join("model.safetensors").is_file());
    if plan.models[0].multimodal {
        assert!(action
            .output
            .as_ref()
            .unwrap()
            .files
            .iter()
            .any(|f| f.path.to_string_lossy().contains("mmproj")));
        assert!(optimization::verify_action(
            &library,
            &plan.id,
            &id,
            vec!["local runtime".into()],
            false
        )
        .is_err());
    }
}

#[test]
fn lmstudio_registration_gives_digest_blobs_a_gguf_extension_and_rolls_back() {
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let source = fixture.dir("ollama/blobs");
    gguf(&source.join("sha256-fixture"), 44);
    // A cache blob has a repository URL but gets its readable filename from
    // an identical standalone download, without changing either weight file.
    let blob = source.join("sha256-fixture");
    let bytes = fs::read(&blob).unwrap();
    let key = b"general.url";
    let url = b"https://huggingface.co/quantizer/Readable-Model-GGUF";
    let mut metadata = Vec::new();
    metadata.extend_from_slice(&(key.len() as u64).to_le_bytes());
    metadata.extend_from_slice(key);
    metadata.extend_from_slice(&8u32.to_le_bytes());
    metadata.extend_from_slice(&(url.len() as u64).to_le_bytes());
    metadata.extend_from_slice(url);
    let mut labeled = bytes[..16].to_vec();
    labeled.extend_from_slice(&1u64.to_le_bytes());
    labeled.extend(metadata);
    labeled.extend_from_slice(&bytes[24..]);
    fs::write(&blob, labeled).unwrap();
    let readable = fixture.dir("readable");
    fs::copy(&blob, readable.join("Readable-Model-Q6_K.gguf")).unwrap();
    let app_folder = fixture.dir("lmstudio-models");
    let plan = optimization::scan_plan(
        &library,
        vec![
            ScanFolder {
                path: source.clone(),
                app: "Ollama".into(),
            },
            ScanFolder {
                path: readable.clone(),
                app: "Custom models".into(),
            },
        ],
    )
    .unwrap();
    let centralization = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap();
    assert!(centralization
        .settings
        .destination
        .starts_with("models/quantizer--Readable-Model-Q6_K"));
    let registration = plan
        .actions
        .iter()
        .find(|a| {
            a.kind == "register"
                && a.target_app.as_deref() == Some("lmstudio")
                && a.source_action.is_none()
        })
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| {
            let mut settings = a.settings.clone();
            if a.id == registration {
                settings.destination = app_folder.to_string_lossy().into();
            }
            Edit {
                id: a.id.clone(),
                selected: a.kind == "centralize" || a.id == registration,
                settings,
            }
        })
        .collect();
    let plan =
        optimization::edit(&library, &plan.id, plan.revision, edits, plan.tools.clone()).unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let registered = plan.actions.iter().find(|a| a.id == registration).unwrap();
    assert_eq!(
        registered.state, "awaiting_verification",
        "{:?}",
        registered.error
    );
    let published = catalog(&library).unwrap().models.remove(0);
    assert!(published
        .root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("quantizer--Readable-Model-Q6_K"));
    assert_eq!(
        published.files[0].path,
        PathBuf::from("Readable-Model-Q6_K.gguf")
    );
    let attachment = catalog(&library).unwrap().attachments.remove(0);
    assert!(attachment.root.ends_with("quantizer/Readable-Model-GGUF"));
    assert!(attachment
        .entries
        .iter()
        .all(|f| f.target.file_name().unwrap() == "Readable-Model-Q6_K.gguf"));
    assert!(attachment
        .entries
        .iter()
        .all(|f| f.target.extension().is_some_and(|e| e == "gguf")));
    assert!(attachment
        .entries
        .iter()
        .all(|f| same_file::is_same_file(&f.shared, &f.target).unwrap()));
    optimization::finish_action(&library, &plan.id, &registration, true).unwrap();
    assert!(attachment.entries.iter().all(|f| !f.target.exists()));
    assert!(source.join("sha256-fixture").exists());
}

#[test]
fn abandoned_execution_can_be_reopened_and_edited_without_resuming_file_changes() {
    let (_fixture, library, source, mut plan) = basic();
    plan.state = "running".into();
    let central = plan
        .actions
        .iter_mut()
        .find(|a| a.kind == "centralize")
        .unwrap();
    central.state = "running".into();
    rusqlite::Connection::open(library.join("catalog.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE optimization_plans SET data=?1 WHERE id=?2",
            rusqlite::params![serde_json::to_string(&plan).unwrap(), plan.id],
        )
        .unwrap();
    let plan = optimization::get(&library, &plan.id).unwrap();
    assert_eq!(plan.state, "paused");
    assert!(source.join("model.gguf").is_file());
    assert!(catalog(&library).unwrap().jobs.is_empty());
}

#[test]
fn cache_retirement_is_blocked_even_with_a_custom_folder_label() {
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let source = fixture.dir("cache/blobs");
    fixture.dir("cache/manifests");
    gguf(&source.join("sha256-fixture"), 48);
    let plan = optimization::scan_plan(
        &library,
        vec![ScanFolder {
            path: source,
            app: "Custom folder".into(),
        }],
    )
    .unwrap();
    let edits = plan
        .actions
        .iter()
        .map(|a| Edit {
            id: a.id.clone(),
            selected: a.kind == "retire" || a.kind == "convert",
            settings: a.settings.clone(),
        })
        .collect();
    let plan =
        optimization::edit(&library, &plan.id, plan.revision, edits, plan.tools.clone()).unwrap();
    assert!(plan
        .actions
        .iter()
        .find(|a| a.kind == "retire")
        .unwrap()
        .blocked_reason
        .as_ref()
        .unwrap()
        .contains("cache"));
}

#[cfg(unix)]
#[test]
fn native_registration_retries_do_not_replace_changed_tags() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, library, _source, plan) = basic();
    let hash = plan.models[0].copies[0].model.files[0].hash.clone();
    let executable = fixture.0.join("ollama-fixture");
    fs::write(&executable,format!("#!/bin/sh\nif [ \"$1\" = show ]; then\n if [ -f imported ]; then cat imported; else echo 'model not found' >&2; exit 1; fi\nelse\n echo 'FROM sha256-{hash}' > imported\n echo create >> create-count\nfi\n")).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    let id = plan
        .actions
        .iter()
        .find(|a| {
            a.kind == "register"
                && a.target_app.as_deref() == Some("ollama")
                && a.source_action.is_none()
        })
        .unwrap()
        .id
        .clone();
    let edits = plan
        .actions
        .iter()
        .map(|a| Edit {
            id: a.id.clone(),
            selected: a.kind == "centralize" || a.id == id,
            settings: a.settings.clone(),
        })
        .collect();
    let mut tools = plan.tools.clone();
    tools.ollama = Some(executable);
    let plan = optimization::edit(&library, &plan.id, plan.revision, edits, tools).unwrap();
    let mut plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        plan.actions.iter().find(|a| a.id == id).unwrap().state,
        "awaiting_verification"
    );
    let work = library.join("optimization-work").join(&plan.id).join(&id);
    // Native import completed, then the application ended before recording it.
    plan.state = "running".into();
    plan.actions.iter_mut().find(|a| a.id == id).unwrap().state = "running".into();
    let persist = |plan: &Plan| {
        rusqlite::Connection::open(library.join("catalog.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE optimization_plans SET data=?1 WHERE id=?2",
                rusqlite::params![serde_json::to_string(plan).unwrap(), plan.id],
            )
            .unwrap();
    };
    persist(&plan);
    let plan = optimization::get(&library, &plan.id).unwrap();
    let mut plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        plan.actions.iter().find(|a| a.id == id).unwrap().state,
        "awaiting_verification"
    );
    assert_eq!(
        fs::read_to_string(work.join("create-count"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    // A later external edit of this reserved tag must be preserved as well.
    fs::write(work.join("imported"), "FROM sha256-unrelated\n").unwrap();
    plan.state = "running".into();
    plan.actions.iter_mut().find(|a| a.id == id).unwrap().state = "running".into();
    persist(&plan);
    let plan = optimization::get(&library, &plan.id).unwrap();
    let plan = optimization::execute(
        &library,
        &plan.id,
        plan.revision,
        true,
        &AtomicBool::new(false),
    )
    .unwrap();
    let action = plan.actions.iter().find(|a| a.id == id).unwrap();
    assert_eq!(action.state, "failed");
    assert!(action.error.as_ref().unwrap().contains("different content"));
    assert_eq!(
        fs::read_to_string(work.join("create-count"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn reference_batches_prioritize_duplicates_and_never_select_native_copies() {
    let (_fixture, _lib, _src, mut plan) = basic();
    let model = plan.models[0].clone();
    let central = plan
        .actions
        .iter()
        .find(|a| a.kind == "centralize")
        .unwrap()
        .clone();
    plan.apps = vec![optimization::discovery::App {
        id: "lmstudio".into(),
        name: "LM Studio".into(),
        installed: true,
        executable: None,
        evidence: vec![],
        folders: vec![],
    }];
    plan.models.clear();
    plan.actions.clear();
    for (key, bytes, duplicate) in [
        ("duplicate", 8, true),
        ("unique-a", 20, false),
        ("unique-b", 20, false),
    ] {
        let mut m = model.clone();
        m.key = key.into();
        m.copies[0].model.bytes = bytes * 1024u64.pow(3);
        if duplicate {
            m.copies.push(m.copies[0].clone());
        }
        plan.models.push(m);
        let mut c = central.clone();
        c.id = format!("{key}-central");
        c.model_key = key.into();
        c.selected = true;
        plan.actions.push(c.clone());
        for target in ["lmstudio", "ollama"] {
            let mut share = c.clone();
            share.id = format!("{key}-{target}");
            share.kind = "register".into();
            share.target_app = Some(target.into());
            share.depends_on = vec![c.id.clone()];
            plan.actions.push(share);
        }
    }
    for (index, key) in ["duplicate", "unique-a", "unique-b"].iter().enumerate() {
        optimization::select_reference_batch(&mut plan, index);
        let selected: Vec<_> = plan.actions.iter().filter(|a| a.selected).collect();
        assert_eq!(selected.len(), 2);
        assert!(selected
            .iter()
            .all(|a| a.model_key == *key && a.target_app.as_deref() != Some("ollama")));
        assert!(selected.iter().any(|a| a.kind == "centralize"));
        assert!(selected
            .iter()
            .any(|a| a.target_app.as_deref() == Some("lmstudio")));
    }
    // A suggestion must not reset an action that already has staged results.
    plan.actions[0].state = "running".into();
    plan.actions[0].selected = true;
    optimization::select_reference_batch(&mut plan, 2);
    assert!(plan.actions[0].selected);
}
