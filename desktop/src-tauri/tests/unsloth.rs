//! Structural fixtures exercise storage/capture contracts, not model inference.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uma_core::{
    hash_file,
    unsloth::{self, Capture, SavedFile},
};

struct Fixture {
    root: PathBuf,
    library: PathBuf,
    workspace: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.build/qa")
            .join(uuid::Uuid::new_v4().to_string());
        let library = root.join("library");
        let workspace = root.join("workspace");
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        Self {
            root,
            library,
            workspace,
        }
    }
    fn checkpoint(&self, step: u64) -> PathBuf {
        let path = self
            .workspace
            .join(format!("outputs/run/checkpoint-{step}"));
        fs::create_dir_all(path.join(".state/nested")).unwrap();
        fs::write(
            path.join("trainer_state.json"),
            serde_json::to_vec(&json!({"global_step":step,"max_steps":100})).unwrap(),
        )
        .unwrap();
        // Contents intentionally synthetic: no pickle is loaded and no runtime claim is made.
        for name in [
            "model.safetensors",
            "optimizer.pt",
            "scheduler.pt",
            "rng_state.pth",
            "training_args.bin",
            ".state/nested/data.bin",
        ] {
            fs::write(path.join(name), format!("fixture-{step}-{name}")).unwrap();
        }
        path
    }
    fn source(&self, automatic: bool) -> unsloth::Source {
        unsloth::configure(&self.library, &self.workspace, automatic).unwrap()
    }
    fn capture(&self, source: &str, path: &Path) -> unsloth::Snapshot {
        unsloth::capture_saved(
            &self.library,
            source,
            path.strip_prefix(&self.workspace).unwrap(),
            context(),
            true,
        )
        .unwrap()
    }
    fn inbox(&self) -> PathBuf {
        let p = self.workspace.join(".uma-capture");
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn context() -> Value {
    json!({"run_id":"run-a","runtime":{"backend":"fixture","version":"not-a-runtime"},"base_model":{"reference":"test/base","revision":"original-commit"},"run_context":{"training_config":{"max_steps":100},"original_run":{"id":"run-a","state":"stopped"}}})
}
fn files(path: &Path) -> Vec<SavedFile> {
    let mut result = walkdir::WalkDir::new(path)
        .into_iter()
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let (hash, bytes) = hash_file(e.path()).unwrap();
            SavedFile {
                path: e.path().strip_prefix(path).unwrap().to_owned(),
                hash,
                bytes,
            }
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| a.path.cmp(&b.path));
    result
}
fn request(f: &Fixture, path: &Path, step: u64) -> Capture {
    let context = context();
    Capture {
        schema_version: 1,
        request_id: uuid::Uuid::new_v4().to_string(),
        checkpoint: path.strip_prefix(&f.workspace).unwrap().into(),
        run_id: "run-a".into(),
        kind: "training_checkpoint".into(),
        step,
        runtime: context["runtime"].clone(),
        base_model: context["base_model"].clone(),
        run_context: context["run_context"].clone(),
        files: files(path),
        deadline_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            + 120_000,
    }
}
fn write_request(f: &Fixture, c: &Capture) -> PathBuf {
    let path = f.inbox().join(format!("{}.ready.json", c.request_id));
    fs::write(&path, serde_json::to_vec(c).unwrap()).unwrap();
    path
}

#[test]
fn manual_capture_preserves_entire_tree_and_restores_independent_writable_files() {
    let f = Fixture::new();
    let path = f.checkpoint(10);
    let source = f.source(false);
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        path.strip_prefix(&f.workspace).unwrap(),
        context(),
        false
    )
    .is_err());
    let s = f.capture(&source.id, &path);
    assert!(s.resume_test.is_none());
    assert_eq!(s.capture.files.len(), 7);
    let destination = f.root.join("restore");
    fs::create_dir(&destination).unwrap();
    let restored = unsloth::restore(&f.library, &s.id, &destination).unwrap();
    for entry in &s.capture.files {
        let restored_file = restored.join("checkpoint").join(&entry.path);
        assert_eq!(
            hash_file(&restored_file).unwrap(),
            (entry.hash.clone(), entry.bytes)
        );
        assert!(!same_file::is_same_file(path.join(&entry.path), &restored_file).unwrap());
    }
    fs::write(
        restored.join("checkpoint/optimizer.pt"),
        "working copy changed",
    )
    .unwrap();
    unsloth::verify(&f.library, &s.id).unwrap();
    assert_ne!(
        fs::read(path.join("optimizer.pt")).unwrap(),
        b"working copy changed"
    );
    assert!(restored.join("uma-restore.json").is_file());
    assert!(unsloth::restore(&f.library, &s.id, &f.workspace).is_err());
    assert!(unsloth::restore(&f.library, &s.id, &destination).is_err());
    assert!(unsloth::record_resume(&f.library, &s.id, 10, "fixture", "same step").is_err());
    unsloth::record_resume(
        &f.library,
        &s.id,
        11,
        "user-tested-runtime",
        "User-reported result; fixture only",
    )
    .unwrap();
    assert_eq!(
        unsloth::view(&f.library).unwrap().snapshots[0]
            .resume_test
            .as_ref()
            .unwrap()
            .advanced_step,
        11
    );
}
#[test]
fn retention_keeps_latest_three_plus_pins_and_never_removes_originals() {
    let f = Fixture::new();
    let source = f.source(false);
    let first = f.capture(&source.id, &f.checkpoint(1));
    unsloth::pin(&f.library, &first.id, true).unwrap();
    for step in 2..=6 {
        f.capture(&source.id, &f.checkpoint(step));
    }
    let snapshots = unsloth::view(&f.library).unwrap().snapshots;
    assert_eq!(snapshots.len(), 4);
    assert_eq!(
        snapshots.iter().map(|s| s.capture.step).collect::<Vec<_>>(),
        vec![6, 5, 4, 1]
    );
    assert!(f
        .workspace
        .join("outputs/run/checkpoint-2/optimizer.pt")
        .exists());
    unsloth::pin(&f.library, &first.id, false).unwrap();
    f.capture(&source.id, &f.checkpoint(7));
    assert_eq!(unsloth::view(&f.library).unwrap().snapshots.len(), 3);
}
#[test]
fn changed_archive_is_preserved_instead_of_pruned() {
    let f = Fixture::new();
    let source = f.source(false);
    let first = f.capture(&source.id, &f.checkpoint(1));
    let changed = f
        .library
        .join(".unsloth-snapshots")
        .join(&first.id)
        .join("checkpoint/optimizer.pt");
    fs::write(&changed, "changed").unwrap();
    assert!(unsloth::verify(&f.library, &first.id).is_err());
    for step in 2..=4 {
        f.capture(&source.id, &f.checkpoint(step));
    }
    let view = unsloth::view(&f.library).unwrap();
    assert_eq!(view.snapshots.len(), 4);
    assert!(changed.exists());
    assert!(view.sources[0].last_error.is_some());
}
#[test]
fn cooperative_capture_is_idempotent_and_pending_request_is_consumed_once() {
    let f = Fixture::new();
    let source = f.source(false);
    let path = f.checkpoint(5);
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let c = request(&f, &path, 5);
    write_request(&f, &c);
    let v = unsloth::poll(&f.library).unwrap();
    assert_eq!(v.snapshots.len(), 1);
    assert!(!v.sources[0].pending);
    let ack = f.inbox().join(format!("{}.ack.json", c.request_id));
    assert!(ack.exists());
    assert_eq!(unsloth::poll(&f.library).unwrap().snapshots.len(), 1);
    fs::remove_file(ack).unwrap(); // simulate a lost receipt following a successful catalog save
    assert_eq!(unsloth::poll(&f.library).unwrap().snapshots.len(), 1);
}
#[test]
fn expired_or_changed_helper_requests_never_publish() {
    let f = Fixture::new();
    let source = f.source(false);
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let path = f.checkpoint(5);
    let mut c = request(&f, &path, 5);
    c.deadline_ms = 1;
    write_request(&f, &c);
    assert!(unsloth::poll(&f.library).unwrap().snapshots.is_empty());
    let c = request(&f, &path, 5);
    write_request(&f, &c);
    fs::write(path.join("optimizer.pt"), "changed").unwrap();
    let v = unsloth::poll(&f.library).unwrap();
    assert!(v.snapshots.is_empty());
    assert!(!v.warnings.is_empty());
    assert!(fs::read_dir(f.library.join(".unsloth-snapshots"))
        .unwrap()
        .next()
        .is_none());
}
#[test]
fn traversal_and_unrecognized_or_incomplete_resume_state_fail_closed() {
    let f = Fixture::new();
    let source = f.source(false);
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let path = f.checkpoint(5);
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        Path::new("../outside"),
        context(),
        true
    )
    .is_err());
    let mut c = request(&f, &path, 5);
    c.files[0].path = PathBuf::from("../../outside");
    write_request(&f, &c);
    assert!(unsloth::poll(&f.library).unwrap().snapshots.is_empty());
    fs::remove_file(path.join("scheduler.pt")).unwrap();
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        path.strip_prefix(&f.workspace).unwrap(),
        context(),
        true
    )
    .is_err());
    assert!(unsloth::configure(&f.library, &f.root, false).is_err());
    assert!(unsloth::pin(&f.library, "../../workspace", true).is_err());
}
#[test]
fn training_and_adapter_files_are_never_offered_for_inference_migration() {
    let f = Fixture::new();
    let path = f.checkpoint(5);
    let adapter = f.workspace.join("exports/adapter");
    fs::create_dir_all(&adapter).unwrap();
    fs::write(
        adapter.join("adapter_config.json"),
        r#"{"base_model_name_or_path":"test/base"}"#,
    )
    .unwrap();
    let header = br#"{"tensor":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
    let mut weight = (header.len() as u64).to_le_bytes().to_vec();
    weight.extend(header);
    weight.extend([0u8; 4]);
    fs::write(adapter.join("adapter_model.safetensors"), weight).unwrap();
    let artifacts = unsloth::inspect(&f.workspace).unwrap();
    assert_eq!(artifacts.len(), 2);
    assert!(uma_core::scan(&path).unwrap().models.is_empty());
    assert!(uma_core::scan(&adapter).unwrap().models.is_empty());
    let source = f.source(false);
    let captured = f.capture(&source.id, &adapter);
    assert_eq!(captured.capture.kind, "adapter");
    assert!(captured.resume_test.is_none());
    let mut wrong = context();
    wrong["base_model"]["reference"] = json!("different/model");
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        adapter.strip_prefix(&f.workspace).unwrap(),
        wrong,
        true
    )
    .is_err());
}
#[cfg(unix)]
#[test]
fn symlinked_payload_and_archive_directories_are_rejected() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let source = f.source(false);
    let path = f.checkpoint(5);
    symlink(f.root.join("outside"), path.join("bad-link")).unwrap();
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        path.strip_prefix(&f.workspace).unwrap(),
        context(),
        true
    )
    .is_err());
    fs::remove_file(path.join("bad-link")).unwrap();
    let s = f.capture(&source.id, &path);
    let archive = f.library.join(".unsloth-snapshots").join(&s.id);
    let replacement = f.root.join("moved");
    fs::rename(&archive, &replacement).unwrap();
    symlink(&replacement, &archive).unwrap();
    assert!(unsloth::verify(&f.library, &s.id).is_err());
}
#[test]
fn optional_python_helper_and_rust_consumer_complete_a_real_file_handshake() {
    let f = Fixture::new();
    let source = f.source(false);
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let path = f.checkpoint(5);
    let helper = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../helpers");
    let python = if cfg!(windows) { "python" } else { "python3" };
    if Command::new(python).arg("--version").output().is_err() {
        eprintln!("Python unavailable; helper integration not exercised");
        return;
    }
    let code="import json,sys;sys.path.insert(0,sys.argv[1]);from uma_unsloth import publish_completed;r=publish_completed(sys.argv[2],workspace=sys.argv[3],run_id='run-a',base_model={'reference':'test/base','revision':'original-commit'},run_context={'training_config':{'max_steps':100}},timeout=60,poll_seconds=.05);print(json.dumps(r));sys.exit(0 if r['status']=='captured' else 1)";
    let mut child = Command::new(python)
        .args(["-B", "-c", code])
        .arg(&helper)
        .arg(&path)
        .arg(&f.workspace)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if f.workspace.join(".uma-capture").is_dir()
            && fs::read_dir(f.workspace.join(".uma-capture"))
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().ends_with(".ready.json"))
        {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let v = unsloth::poll(&f.library).unwrap();
    if v.snapshots.is_empty() {
        let _ = child.kill();
        let out = child.wait_with_output().unwrap();
        panic!(
            "No helper capture: {:?}; stderr {}",
            v.warnings,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(v.snapshots.len(), 1);
    assert_eq!(v.snapshots[0].capture.files, files(&path));
    assert!(fs::read_dir(f.inbox()).unwrap().next().is_none());
}
#[test]
fn registry_exposes_unsloth_without_claiming_mlx_on_every_host() {
    assert!(uma_core::engines().iter().any(|e| e.id == "unsloth"));
    assert_eq!(
        uma_core::compatibility(&uma_core::Format::Gguf)["unsloth"],
        "candidate"
    );
    assert_eq!(
        uma_core::compatibility(&uma_core::Format::Mlx)["unsloth"],
        "conditional"
    );
}

#[test]
fn automatic_capture_requires_matching_resume_test_and_survives_retention() {
    let f = Fixture::new();
    let source = f.source(false);
    assert!(unsloth::source_action(&f.library, &source.id, "automatic_on").is_err());
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let c = request(&f, &f.checkpoint(1), 1);
    write_request(&f, &c);
    let first = unsloth::poll(&f.library).unwrap().snapshots[0].clone();
    let destination = f.root.join("restore-test");
    fs::create_dir(&destination).unwrap();
    unsloth::restore(&f.library, &first.id, &destination).unwrap();
    unsloth::record_resume(
        &f.library,
        &first.id,
        2,
        "fixture version",
        "Synthetic qualification path; no runtime assertion",
    )
    .unwrap();
    unsloth::source_action(&f.library, &source.id, "automatic_on").unwrap();
    for step in 2..=6 {
        let c = request(&f, &f.checkpoint(step), step);
        write_request(&f, &c);
        let view = unsloth::poll(&f.library).unwrap();
        assert!(view.warnings.is_empty(), "{:?}", view.warnings);
    }
    let view = unsloth::view(&f.library).unwrap();
    assert_eq!(view.snapshots.len(), 3);
    assert_eq!(view.snapshots[0].capture.step, 6);
    assert!(!view.snapshots.iter().any(|s| s.id == first.id));
    assert_eq!(view.sources[0].qualifications.len(), 1);
    let mut c = request(&f, &f.checkpoint(7), 7);
    c.runtime["version"] = json!("unverified-version");
    write_request(&f, &c);
    let view = unsloth::poll(&f.library).unwrap();
    assert!(!view.warnings.is_empty());
    assert_eq!(view.snapshots[0].capture.step, 6);
}

#[test]
#[ignore = "Requires an existing Python environment with PyTorch and Transformers; set UMA_TRAINING_PYTHON"]
fn real_training_advances_identically_after_archive_restore() {
    let f = Fixture::new();
    let source = f.source(false);
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qa/unsloth-resume-fixture.py");
    let python = std::env::var_os("UMA_TRAINING_PYTHON")
        .map(PathBuf::from)
        .expect("Set UMA_TRAINING_PYTHON to an existing PyTorch/Transformers environment");
    let mut child = Command::new(&python)
        .args(["-B"])
        .arg(&script)
        .arg("capture")
        .arg(&f.workspace)
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut captured = None;
    for _ in 0..1200 {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            panic!(
                "Training exited before capture: {status}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let view = unsloth::poll(&f.library).unwrap();
        if let Some(s) = view.snapshots.first() {
            captured = Some(s.clone());
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let Some(snapshot) = captured else {
        let _ = child.kill();
        let out = child.wait_with_output().unwrap();
        panic!(
            "Capture timed out: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let destination = f.root.join("real-restore");
    fs::create_dir(&destination).unwrap();
    let restored = unsloth::restore(&f.library, &snapshot.id, &destination).unwrap();
    let output = Command::new(&python)
        .arg("-B")
        .arg(script)
        .arg("resume")
        .arg(restored.join("checkpoint"))
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected: Value =
        serde_json::from_slice(&fs::read(f.workspace.join("expected.json")).unwrap()).unwrap();
    let resumed: Value =
        serde_json::from_slice(&fs::read(restored.join("resumed.json")).unwrap()).unwrap();
    assert_eq!(
        expected, resumed,
        "Loss and next-step weights must match after restoring optimizer, scheduler, and RNG state"
    );
    unsloth::record_resume(
        &f.library,
        &snapshot.id,
        2,
        "Offline tiny GPT-2 with local PyTorch/Transformers",
        "Resumed loss and all next-step weights exactly matched uninterrupted training",
    )
    .unwrap();
    unsloth::source_action(&f.library, &source.id, "automatic_on").unwrap();
}

#[test]
fn automatic_off_and_malformed_requests_acknowledge_without_capturing() {
    let f = Fixture::new();
    let source = f.source(false);
    let path = f.checkpoint(5);
    let c = request(&f, &path, 5);
    write_request(&f, &c);
    assert!(unsloth::poll(&f.library).unwrap().snapshots.is_empty());
    let receipt: Value = serde_json::from_slice(
        &fs::read(f.inbox().join(format!("{}.ack.json", c.request_id))).unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["status"], "skipped");
    unsloth::source_action(&f.library, &source.id, "capture_next").unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    fs::write(f.inbox().join(format!("{id}.ready.json")), "{invalid").unwrap();
    assert!(unsloth::poll(&f.library).unwrap().snapshots.is_empty());
    let receipt: Value =
        serde_json::from_slice(&fs::read(f.inbox().join(format!("{id}.ack.json"))).unwrap())
            .unwrap();
    assert_eq!(receipt["status"], "failed");
    let c = request(&f, &path, 5);
    write_request(&f, &c);
    assert_eq!(unsloth::poll(&f.library).unwrap().snapshots.len(), 1);
}

#[test]
fn incomplete_capture_is_visible_but_not_a_catalog_snapshot() {
    let f = Fixture::new();
    let store = f.library.join(".unsloth-snapshots");
    fs::create_dir_all(store.join(".staging-interrupted/checkpoint")).unwrap();
    fs::write(
        store.join(".staging-interrupted/checkpoint/optimizer.pt"),
        "partial",
    )
    .unwrap();
    let view = unsloth::view(&f.library).unwrap();
    assert!(view.snapshots.is_empty());
    assert!(view
        .warnings
        .iter()
        .any(|w| w.contains("Interrupted capture")));
    assert!(store
        .join(".staging-interrupted/checkpoint/optimizer.pt")
        .exists());
}

#[test]
fn removing_workspace_releases_waiting_helper_without_touching_training_files() {
    let f = Fixture::new();
    let source = f.source(false);
    let path = f.checkpoint(5);
    let c = request(&f, &path, 5);
    write_request(&f, &c);
    unsloth::source_action(&f.library, &source.id, "remove").unwrap();
    let ack: Value = serde_json::from_slice(
        &fs::read(f.inbox().join(format!("{}.ack.json", c.request_id))).unwrap(),
    )
    .unwrap();
    assert_eq!(ack["status"], "skipped");
    assert_eq!(files(&path), c.files);
    assert!(unsloth::view(&f.library).unwrap().sources.is_empty());
}

#[test]
fn standalone_exports_are_distinct_and_arbitrary_bin_files_are_not_weights() {
    let f = Fixture::new();
    let source = f.source(false);
    let export = f.workspace.join("exports/gguf");
    fs::create_dir_all(&export).unwrap();
    fs::write(export.join("training_args.bin"), "not model weights").unwrap();
    assert!(unsloth::capture_saved(
        &f.library,
        &source.id,
        export.strip_prefix(&f.workspace).unwrap(),
        context(),
        true
    )
    .is_err());
    let mut weight = b"GGUF".to_vec();
    weight.extend(3u32.to_le_bytes());
    weight.extend(1u64.to_le_bytes());
    weight.extend(0u64.to_le_bytes());
    weight.extend([1u8; 128]);
    fs::write(export.join("model.gguf"), weight).unwrap();
    let s = f.capture(&source.id, &export);
    assert_eq!(s.capture.kind, "standalone_export");
    assert!(s.resume_test.is_none());
}
