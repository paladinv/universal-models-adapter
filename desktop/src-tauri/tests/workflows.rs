//! Functional filesystem workflows. Fixtures are synthetic structural headers; these do not test model inference.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uma_core::guided::{find_duplicates, preview_copies, record_verification, ScanFolder};
use uma_core::{apply, catalog, finalize, hash_file, preview, rollback, scan, Format};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.build/qa")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        Self(root)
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
    let mut file = fs::File::create(path).unwrap();
    file.write_all(b"GGUF").unwrap();
    file.write_all(&3u32.to_le_bytes()).unwrap();
    file.write_all(&1u64.to_le_bytes()).unwrap();
    file.write_all(&0u64.to_le_bytes()).unwrap();
    file.write_all(&vec![seed; 1024 * 1024]).unwrap();
    file.sync_all().unwrap();
}
fn safetensors(path: &Path) {
    let header = br#"{"tensor":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
    let mut file = fs::File::create(path).unwrap();
    file.write_all(&(header.len() as u64).to_le_bytes())
        .unwrap();
    file.write_all(header).unwrap();
    file.write_all(&[0; 4]).unwrap();
}

#[test]
fn tokenizer_only_gguf_is_not_offered_as_an_inference_model() {
    let f = Fixture::new();
    let root = f.dir("converter-tools");
    let path = root.join("ggml-vocab-llama.gguf");
    let mut bytes = b"GGUF".to_vec();
    bytes.extend(3u32.to_le_bytes());
    bytes.extend(0u64.to_le_bytes());
    bytes.extend(0u64.to_le_bytes());
    bytes.extend([0; 64]);
    fs::write(&path, &bytes).unwrap();
    let result = scan(&root).unwrap();
    assert!(result.models.is_empty());
    assert!(result.warnings.iter().any(|w| w.contains("tokenizer-only")));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn hugging_face_snapshot_names_preserve_repository_and_explicit_variants() {
    let f = Fixture::new();
    let revision = "92741c5b07d085ff840e26fea8ce43110b87852f";
    let snapshot = f.dir(&format!(
        "hub/models--gradium--phonon-31m-en/snapshots/{revision}"
    ));
    fs::write(
        snapshot.join("config.json"),
        r#"{"architectures":["GradiumPhononTTSForConditionalGeneration"]}"#,
    )
    .unwrap();
    safetensors(&snapshot.join("model.safetensors"));
    gguf(&snapshot.join("Phonon-Q8_0.gguf"), 9);
    let before = hash_file(&snapshot.join("model.safetensors")).unwrap();
    let result = scan(&f.0.join("hub")).unwrap();
    assert!(result.warnings.is_empty());
    let model = result
        .models
        .iter()
        .find(|m| m.format == Format::SafeTensors)
        .unwrap();
    assert_eq!(model.name, "gradium/phonon-31m-en");
    assert_eq!(model.root, snapshot.canonicalize().unwrap());
    assert!(result.models.iter().any(|m| m.name == "Phonon-Q8_0.gguf"));
    assert_eq!(
        hash_file(&snapshot.join("model.safetensors")).unwrap(),
        before
    );
    let library = f.dir("library");
    let migration = preview(&library, model).unwrap();
    assert_eq!(migration.model.name, "gradium/phonon-31m-en");
    assert!(snapshot.join("model.safetensors").is_file());

    let ordinary = f.dir(&format!("ordinary/{revision}"));
    fs::write(ordinary.join("config.json"), "{}").unwrap();
    safetensors(&ordinary.join("model.safetensors"));
    let ordinary = scan(&ordinary).unwrap();
    assert_eq!(ordinary.models[0].name, revision);
}

#[test]
fn guided_migration_preserves_source_and_releases_only_verified_duplicates() {
    let f = Fixture::new();
    let a = f.dir("lmstudio").join("model.gguf");
    let b = f.dir("ollama").join("model.gguf");
    let library = f.dir("library");
    gguf(&a, 19);
    gguf(&b, 19);
    assert!(!same_file::is_same_file(&a, &b).unwrap());
    #[cfg(unix)]
    let allocated_before = {
        use std::os::unix::fs::MetadataExt;
        (fs::metadata(&a).unwrap().blocks() + fs::metadata(&b).unwrap().blocks()) * 512
    };
    let hash = hash_file(&a).unwrap();
    let first = preview(&library, &scan(a.parent().unwrap()).unwrap().models[0]).unwrap();
    assert_eq!(hash_file(&a).unwrap(), hash);
    assert!(!first.entries[0].destination.exists());
    let first = apply(&library, &first.id).unwrap();
    assert_eq!(first.state, "awaiting_verification");
    assert!(same_file::is_same_file(&a, &first.entries[0].destination).unwrap());
    assert!(first.entries[0].backup.is_file());
    finalize(&library, &first.id).unwrap();
    assert!(!first.entries[0].backup.exists());
    let second = preview(&library, &scan(b.parent().unwrap()).unwrap().models[0]).unwrap();
    assert_eq!(second.already_stored_bytes, hash.1);
    let second = apply(&library, &second.id).unwrap();
    assert!(same_file::is_same_file(&a, &b).unwrap());
    assert!(second.entries[0].backup.exists());
    finalize(&library, &second.id).unwrap();
    assert!(!second.entries[0].backup.exists());
    assert_eq!(hash_file(&b).unwrap(), hash);
    assert_eq!(catalog(&library).unwrap().models.len(), 1);
    let objects: Vec<_> = fs::read_dir(library.join("objects")).unwrap().collect();
    assert_eq!(objects.len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(&a).unwrap();
        assert!(meta.nlink() >= 4);
        assert!(meta.blocks() * 512 > 0);
        println!(
            "Unique allocated inode bytes: before {}, after {}; {} links",
            allocated_before,
            meta.blocks() * 512,
            meta.nlink()
        );
    }
}
#[test]
fn desktop_duplicate_scan_groups_renamed_files_and_gates_cleanup_per_app() {
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let first = fixture.dir("lmstudio").join("original.gguf");
    let second = fixture.dir("ollama").join("sha256-renamed");
    let unrelated = fixture.dir("other").join("original.gguf");
    gguf(&first, 42);
    gguf(&second, 42);
    gguf(&unrelated, 43);
    let folders = [
        ScanFolder {
            path: first.parent().unwrap().to_owned(),
            app: "LM Studio".into(),
        },
        ScanFolder {
            path: second.parent().unwrap().to_owned(),
            app: "Ollama".into(),
        },
        ScanFolder {
            path: unrelated.parent().unwrap().to_owned(),
            app: "Other".into(),
        },
    ];
    let mut results = find_duplicates(&library, &folders).unwrap();
    assert_eq!(results.groups.len(), 1);
    let group = results.groups.pop().unwrap();
    assert_eq!(group.copies.len(), 2);
    assert!(group.estimated_recovery > 0);
    let job = preview_copies(&library, group.copies).unwrap();
    assert_eq!(job.temporary_bytes, fs::metadata(&first).unwrap().len());
    assert_eq!(job.verification.len(), 2);
    assert!(!same_file::is_same_file(&first, &second).unwrap());
    assert!(job.entries.iter().all(|entry| !entry.backup.exists()));

    let job = apply(&library, &job.id).unwrap();
    assert!(same_file::is_same_file(&first, &second).unwrap());
    assert!(job.entries.iter().all(|entry| entry.backup.is_file()));
    assert!(catalog(&library).unwrap().backup_bytes > 0);
    assert!(find_duplicates(&library, &folders)
        .unwrap()
        .groups
        .is_empty());

    assert!(finalize(&library, &job.id).is_err());
    record_verification(&library, &job.id, &[0]).unwrap();
    assert!(finalize(&library, &job.id).is_err());
    assert!(catalog(&library).unwrap().jobs[0].verification[0].confirmed);
    assert!(job.entries.iter().all(|entry| entry.backup.is_file()));
    record_verification(&library, &job.id, &[0, 1]).unwrap();
    let job = finalize(&library, &job.id).unwrap();
    assert!(job.entries.iter().all(|entry| !entry.backup.exists()));
    assert_eq!(catalog(&library).unwrap().backup_bytes, 0);
    let allocation = job.allocation.unwrap();
    assert!(!allocation.unavailable);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            allocation.released_bytes - allocation.staged_bytes,
            fs::metadata(&first).unwrap().blocks() * 512
        );
    }
    assert!(allocation.released_bytes > allocation.staged_bytes);
    assert_eq!(rollback(&library, &job.id).unwrap().state, "rolled_back");
    assert!(!same_file::is_same_file(&first, &second).unwrap());
    assert_eq!(hash_file(&first).unwrap(), hash_file(&second).unwrap());
}

#[test]
fn exact_bytes_not_names_determine_dedup() {
    let f = Fixture::new();
    let a = f.dir("a").join("same.gguf");
    let b = f.dir("b").join("same.gguf");
    gguf(&a, 1);
    gguf(&b, 2);
    let library = f.dir("lib");
    let first = preview(&library, &scan(a.parent().unwrap()).unwrap().models[0]).unwrap();
    let second = preview(&library, &scan(b.parent().unwrap()).unwrap().models[0]).unwrap();
    assert_ne!(first.model.id, second.model.id);
    assert_ne!(first.entries[0].hash, second.entries[0].hash);
}
#[test]
fn rollback_restores_original_separate_file() {
    let f = Fixture::new();
    let a = f.dir("a").join("one.gguf");
    gguf(&a, 4);
    let library = f.dir("lib");
    let original = hash_file(&a).unwrap();
    let job = preview(&library, &scan(a.parent().unwrap()).unwrap().models[0]).unwrap();
    let job = apply(&library, &job.id).unwrap();
    let backup = job.entries[0].backup.clone();
    assert!(backup.is_file());
    let result = rollback(&library, &job.id).unwrap();
    assert_eq!(result.state, "rolled_back");
    assert_eq!(hash_file(&a).unwrap(), original);
    assert!(!same_file::is_same_file(&a, &job.entries[0].destination).unwrap());
    assert!(!backup.exists());
    assert_eq!(rollback(&library, &job.id).unwrap().state, "rolled_back");
}
#[test]
fn changed_source_rejected_before_cleanup() {
    let f = Fixture::new();
    let a = f.dir("a").join("one.gguf");
    gguf(&a, 4);
    let library = f.dir("lib");
    let job = preview(&library, &scan(a.parent().unwrap()).unwrap().models[0]).unwrap();
    gguf(&a, 7);
    assert!(apply(&library, &job.id).is_err());
    assert_eq!(hash_file(&a).unwrap().1, 1024 * 1024 + 24);
    assert!(!job.entries[0].backup.exists());
    assert!(a.is_file());
}
#[test]
fn complete_shards_and_mlx_bundles_validated() {
    let f = Fixture::new();
    let root = f.dir("checkpoint");
    fs::write(
        root.join("config.json"),
        r#"{"model_type":"example","quantization":{"bits":4,"group_size":64}}"#,
    )
    .unwrap();
    fs::write(root.join("tokenizer.json"), "{}").unwrap();
    safetensors(&root.join("model-00001-of-00002.safetensors"));
    safetensors(&root.join("model-00002-of-00002.safetensors"));
    fs::write(root.join("model.safetensors.index.json"),r#"{"weight_map":{"a":"model-00001-of-00002.safetensors","b":"model-00002-of-00002.safetensors"}}"#).unwrap();
    let result = scan(&root).unwrap();
    assert_eq!(result.models.len(), 1);
    assert_eq!(result.models[0].format, Format::Mlx);
    assert_eq!(result.models[0].files.len(), 5);
    let lib = f.dir("lib");
    let job = preview(&lib, &result.models[0]).unwrap();
    let job = apply(&lib, &job.id).unwrap();
    for entry in &job.entries {
        assert!(same_file::is_same_file(&entry.source, &entry.destination).unwrap());
    }
    rollback(&lib, &job.id).unwrap();
    fs::remove_file(root.join("model-00002-of-00002.safetensors")).unwrap();
    let result = scan(&root).unwrap();
    assert!(result.models.is_empty());
    assert!(!result.warnings.is_empty());
}
#[test]
fn split_gguf_and_corrupt_header() {
    let f = Fixture::new();
    let root = f.dir("split");
    gguf(&root.join("model-00001-of-00002.gguf"), 8);
    assert!(scan(&root).unwrap().models.is_empty());
    gguf(&root.join("model-00002-of-00002.gguf"), 9);
    fs::write(root.join("broken.gguf"), b"GGUF").unwrap();
    let r = scan(&root).unwrap();
    assert_eq!(r.models.len(), 1);
    assert_eq!(r.models[0].files.len(), 2);
    assert!(!r.warnings.is_empty());
}
#[cfg(unix)]
#[test]
fn hf_snapshot_links_preserved_and_outside_targets_rejected() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let root = f.dir("hub");
    let snapshots = root.join("snapshots/rev");
    let blobs = root.join("blobs");
    fs::create_dir_all(&snapshots).unwrap();
    fs::create_dir_all(&blobs).unwrap();
    let blob = blobs.join("abc123");
    gguf(&blob, 4);
    symlink(&blob, snapshots.join("weights.gguf")).unwrap();
    let outside = f.dir("outside").join("outside.gguf");
    gguf(&outside, 6);
    symlink(&outside, snapshots.join("outside.gguf")).unwrap();
    let result = scan(&root).unwrap();
    assert_eq!(result.models.len(), 1);
    assert_eq!(result.warnings.len(), 1);
    let library = f.dir("lib");
    let job = preview(&library, &result.models[0]).unwrap();
    let job = apply(&library, &job.id).unwrap();
    assert!(fs::symlink_metadata(snapshots.join("weights.gguf"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(
        same_file::is_same_file(snapshots.join("weights.gguf"), &job.entries[0].destination)
            .unwrap()
    );
    rollback(&library, &job.id).unwrap();
}
#[test]
fn crash_recovery_when_source_renamed_before_link() {
    let f = Fixture::new();
    let source = f.dir("a").join("model.gguf");
    let lib = f.dir("lib");
    gguf(&source, 10);
    let job = preview(&lib, &scan(source.parent().unwrap()).unwrap().models[0]).unwrap();
    let applied = apply(&lib, &job.id).unwrap();
    let entry = &applied.entries[0];
    fs::remove_file(&entry.source).unwrap();
    let connection = rusqlite::Connection::open(lib.join("catalog.sqlite3")).unwrap();
    let mut resume = applied.clone();
    resume.state = "applying".into();
    resume.entries[0].state = "planned".into();
    connection
        .execute(
            "UPDATE jobs SET data=?1 WHERE id=?2",
            rusqlite::params![serde_json::to_string(&resume).unwrap(), resume.id],
        )
        .unwrap();
    let resumed = apply(&lib, &job.id).unwrap();
    assert!(source.exists());
    assert!(same_file::is_same_file(&source, &entry.destination).unwrap());
    rollback(&lib, &resumed.id).unwrap();
}

#[test]
fn attach_new_engine_folder_repair_and_detach() {
    use uma_core::{
        apply_attachment, detach, inspect_health, plan_attachment, repair_reference,
        ReferenceRepair,
    };
    let f = Fixture::new();
    let source = f.dir("old-app").join("model.gguf");
    let target = f.dir("new-app");
    let lib = f.dir("library");
    gguf(&source, 23);
    let job = preview(&lib, &scan(source.parent().unwrap()).unwrap().models[0]).unwrap();
    let job = apply(&lib, &job.id).unwrap();
    finalize(&lib, &job.id).unwrap();
    let attach = plan_attachment(&lib, &job.model.id, &target).unwrap();
    assert!(!target.join("model.gguf").exists());
    let attach = apply_attachment(&lib, &attach.id).unwrap();
    let path = target.join("model.gguf");
    assert!(same_file::is_same_file(&source, &path).unwrap());
    assert!(inspect_health(&lib).unwrap()[0].healthy);
    let shared_path = path.canonicalize().unwrap();
    let migrated_path = source.canonicalize().unwrap();
    fs::remove_file(&path).unwrap();
    fs::remove_file(&source).unwrap();
    let health = inspect_health(&lib).unwrap();
    assert!(!health[0].healthy);
    let report = serde_json::to_value(&health[0]).unwrap();
    let broken = report["references"].as_array().unwrap();
    assert_eq!(broken.len(), 2);
    let repair_for = |kind, path: &Path| -> ReferenceRepair {
        let issue = broken.iter().find(|issue| issue["kind"] == kind).unwrap();
        assert_eq!(issue["path"], path.to_str().unwrap());
        assert_eq!(issue["problem"], "missing");
        serde_json::from_value(issue["repair"].clone()).unwrap()
    };
    let attachment_repair = repair_for("attachment", &shared_path);
    let migration_repair = repair_for("migration", &migrated_path);
    let updated = repair_reference(&lib, &attachment_repair).unwrap();
    assert!(!updated.healthy);
    assert!(path.exists());
    assert!(!source.exists());

    // A target may be replaced between the integrity check and clicking Repair.
    gguf(&source, 99);
    let existing = hash_file(&source).unwrap();
    assert!(repair_reference(&lib, &migration_repair).is_err());
    assert_eq!(hash_file(&source).unwrap(), existing);
    let report = serde_json::to_value(&inspect_health(&lib).unwrap()[0]).unwrap();
    assert_eq!(report["references"][0]["problem"], "occupied");
    assert!(report["references"][0]["repair"].is_null());

    fs::remove_file(&source).unwrap();
    let destination = &job.entries[0].destination;
    let held = destination.with_extension("held");
    fs::rename(destination, &held).unwrap();
    assert!(repair_reference(&lib, &migration_repair).is_err());
    assert!(!source.exists());
    let report = serde_json::to_value(&inspect_health(&lib).unwrap()[0]).unwrap();
    let migrated_issue = report["references"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["kind"] == "migration")
        .unwrap();
    assert_eq!(migrated_issue["problem"], "shared_payload_unavailable");
    assert!(migrated_issue["repair"].is_null());
    fs::rename(held, destination).unwrap();
    assert!(repair_reference(&lib, &migration_repair).unwrap().healthy);
    assert!(same_file::is_same_file(&source, &path).unwrap());
    detach(&lib, &attach.id).unwrap();
    assert!(!path.exists());
    assert!(source.exists());
    assert!(job.entries[0].destination.exists());
}
#[test]
fn attachment_does_not_replace_unmanaged_collision() {
    use uma_core::plan_attachment;
    let f = Fixture::new();
    let source = f.dir("old-app").join("model.gguf");
    let target = f.dir("new-app");
    let lib = f.dir("library");
    gguf(&source, 22);
    let job = preview(&lib, &scan(source.parent().unwrap()).unwrap().models[0]).unwrap();
    let job = apply(&lib, &job.id).unwrap();
    let conflict = target.join("model.gguf");
    gguf(&conflict, 77);
    let before = hash_file(&conflict).unwrap();
    assert!(plan_attachment(&lib, &job.model.id, &target).is_err());
    assert_eq!(hash_file(&conflict).unwrap(), before);
}
#[test]
fn download_selection_requires_complete_model_and_exact_variant() {
    use uma_core::download::{select, RemoteFile, Repository};
    let files = [
        "model-00001-of-00002.gguf",
        "model-00002-of-00002.gguf",
        "other.gguf",
        "model.safetensors",
        "config.json",
        "tokenizer.json",
        "unsafe.py",
    ]
    .into_iter()
    .map(|name| RemoteFile {
        name: name.into(),
        bytes: Some(10),
        sha256: None,
    })
    .collect();
    let repository = Repository {
        repo: "owner/repo".into(),
        revision: "0".repeat(40),
        license: "test".into(),
        files,
    };
    assert_eq!(
        select(&repository, "model-00001-of-00002.gguf")
            .unwrap()
            .len(),
        2
    );
    assert_eq!(select(&repository, "other.gguf").unwrap().len(), 1);
    assert_eq!(select(&repository, "").unwrap().len(), 3);
    assert!(select(&repository, "not-found.gguf").is_err());
}

#[test]
#[ignore = "Requires permission to bind a loopback TLS socket and OpenSSL"]
fn companion_tls_pairing_request_and_revocation() {
    use rustls::{
        pki_types::{pem::PemObject, CertificateDer},
        ClientConfig, RootCertStore,
    };
    use std::{process::Command, sync::Arc};
    use uma_core::companion::Companion;
    let f = Fixture::new();
    let tls = f.dir("tls");
    let library = f.dir("library");
    let source = f.dir("source").join("test.gguf");
    gguf(&source, 11);
    let job = preview(&library, &scan(source.parent().unwrap()).unwrap().models[0]).unwrap();
    let openssl = |args: &[&str]| {
        let result = Command::new("openssl")
            .current_dir(&tls)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "OpenSSL fixture generation failed");
    };
    openssl(&[
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=UMA Test CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
        "-keyout",
        "ca.key",
        "-out",
        "ca.pem",
    ]);
    openssl(&[
        "req",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-subj",
        "/CN=127.0.0.1",
        "-keyout",
        "server.key",
        "-out",
        "server.csr",
    ]);
    fs::write(
        tls.join("extensions.cnf"),
        "subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n",
    )
    .unwrap();
    openssl(&[
        "x509",
        "-req",
        "-in",
        "server.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-days",
        "1",
        "-extfile",
        "extensions.cnf",
        "-out",
        "server.pem",
    ]);
    let server = Companion::start(
        "127.0.0.1:0".parse().unwrap(),
        &tls.join("server.pem"),
        &tls.join("server.key"),
        library.clone(),
    )
    .unwrap();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_file(tls.join("ca.pem")).unwrap())
        .unwrap();
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
    let agent = ureq::AgentBuilder::new()
        .tls_config(Arc::new(config))
        .build();
    let status = server.status();
    let base = format!("https://{}", status.address);
    assert!(agent.get(&format!("{base}/v1/catalog")).call().is_err());
    let pair: serde_json::Value = agent
        .post(&format!("{base}/v1/pair"))
        .send_json(serde_json::json!({"code":status.pairing_code}))
        .unwrap()
        .into_json()
        .unwrap();
    let token = pair["token"].as_str().unwrap();
    let authorization = format!("Bearer {token}");
    assert!(agent
        .post(&format!("{base}/v1/pair"))
        .send_json(serde_json::json!({"code":"wrong"}))
        .is_err());
    let catalog: serde_json::Value = agent
        .get(&format!("{base}/v1/catalog"))
        .set("Authorization", &authorization)
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    assert_eq!(catalog["jobs"].as_array().unwrap().len(), 1);
    for _ in 0..2 {
        agent
            .post(&format!("{base}/v1/request"))
            .set("Authorization", &authorization)
            .send_json(serde_json::json!({"job":job.id,"action":"apply"}))
            .unwrap();
    }
    let requests = server.status().requests;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].job, job.id);
    assert_eq!(
        uma_core::catalog(&library).unwrap().jobs[0].state,
        "preview"
    );
    server.revoke_all();
    assert!(agent
        .get(&format!("{base}/v1/catalog"))
        .set("Authorization", &authorization)
        .call()
        .is_err());
}

#[test]
fn completed_migration_can_restore_independent_copy() {
    let f = Fixture::new();
    let source = f.dir("old").join("model.gguf");
    let lib = f.dir("lib");
    gguf(&source, 33);
    let job = preview(&lib, &scan(source.parent().unwrap()).unwrap().models[0]).unwrap();
    let job = apply(&lib, &job.id).unwrap();
    let job = finalize(&lib, &job.id).unwrap();
    assert!(!job.entries[0].backup.exists());
    assert!(same_file::is_same_file(&source, &job.entries[0].destination).unwrap());
    let undone = rollback(&lib, &job.id).unwrap();
    assert_eq!(undone.state, "rolled_back");
    assert!(!same_file::is_same_file(&source, &job.entries[0].destination).unwrap());
    assert_eq!(
        hash_file(&source).unwrap(),
        hash_file(&job.entries[0].destination).unwrap()
    );
}

#[test]
#[ignore = "Requires an optional local GGUF fixture or network access, plus llama.cpp and KoboldCpp binaries"]
fn real_engines_generate_from_shared_download() {
    use std::process::Command;
    use uma_core::download::{download, list};

    let llama = fs::canonicalize(
        std::env::var_os("UMA_LLAMA_COMPLETION").expect("Set UMA_LLAMA_COMPLETION"),
    )
    .unwrap();
    let kobold =
        fs::canonicalize(std::env::var_os("UMA_KOBOLDCPP").expect("Set UMA_KOBOLDCPP")).unwrap();
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let llama_root = fixture.dir("llama");
    let kobold_root = fixture.dir("kobold");
    let repo = "ggml-org/tiny-llamas";
    let name = "stories15M-q4_0.gguf";
    let llama_path = llama_root.join(name);
    let kobold_path = kobold_root.join(name);
    let (source, revision) = if let Some(path) = std::env::var_os("UMA_GGUF_FIXTURE") {
        (PathBuf::from(path), "local test fixture".to_owned())
    } else {
        let revision = list(repo, "main", "").unwrap().revision;
        let model = download(&library, repo, &revision, name, "")
            .unwrap()
            .pop()
            .unwrap();
        (model.root.join(&model.files[0].path), revision)
    };
    // Stream independent copies so filesystem clones cannot skew allocation assertions.
    for path in [&llama_path, &kobold_path] {
        std::io::copy(
            &mut fs::File::open(&source).unwrap(),
            &mut fs::File::create(path).unwrap(),
        )
        .unwrap();
    }
    let results = find_duplicates(
        &library,
        &[
            ScanFolder {
                path: llama_root,
                app: "llama.cpp".into(),
            },
            ScanFolder {
                path: kobold_root,
                app: "KoboldCpp".into(),
            },
        ],
    )
    .unwrap();
    assert_eq!(results.groups.len(), 1);
    let job = preview_copies(&library, results.groups.into_iter().next().unwrap().copies).unwrap();
    let job = apply(&library, &job.id).unwrap();
    let shared = &job.entries[0].destination;
    assert!(same_file::is_same_file(shared, &llama_path).unwrap());
    assert!(same_file::is_same_file(shared, &kobold_path).unwrap());

    let prompt = "Once upon a time, a rabbit";
    let llama_result = Command::new(&llama)
        .current_dir(&fixture.0)
        .arg("-m")
        .arg(&llama_path)
        .args([
            "-ngl",
            "0",
            "--device",
            "none",
            "--fit",
            "off",
            "-c",
            "256",
            "-n",
            "12",
            "--no-display-prompt",
            "-p",
            prompt,
        ])
        .output()
        .unwrap();
    assert!(
        llama_result.status.success(),
        "llama.cpp failed: {}",
        String::from_utf8_lossy(&llama_result.stderr)
    );
    let llama_text = String::from_utf8_lossy(&llama_result.stdout);
    assert!(
        !llama_text.trim().is_empty(),
        "llama.cpp returned no generated text"
    );

    let kobold_result = Command::new(&kobold)
        .current_dir(&fixture.0)
        .arg("--model")
        .arg(&kobold_path)
        .args([
            "--usecpu",
            "--contextsize",
            "256",
            "--genlimit",
            "12",
            "--prompt",
            prompt,
        ])
        .output()
        .unwrap();
    assert!(
        kobold_result.status.success(),
        "KoboldCpp failed: {}",
        String::from_utf8_lossy(&kobold_result.stderr)
    );
    let kobold_text = String::from_utf8_lossy(&kobold_result.stdout);
    assert!(
        !kobold_text.trim().is_empty(),
        "KoboldCpp returned no generated text"
    );

    record_verification(&library, &job.id, &[0, 1]).unwrap();
    let job = finalize(&library, &job.id).unwrap();
    let allocation = job.allocation.unwrap();
    assert!(allocation.released_bytes > allocation.staged_bytes);
    println!(
        "Net model-file allocation recovered: {} bytes",
        allocation.released_bytes - allocation.staged_bytes
    );
    assert_eq!(
        hash_file(&llama_path).unwrap(),
        hash_file(&kobold_path).unwrap()
    );
    let short_sample = |text: &str| text.trim().chars().take(100).collect::<String>();
    println!(
        "GGUF revision {revision}, weights {} bytes, one shared file",
        job.model.bytes
    );
    println!(
        "llama.cpp: {:?}; KoboldCpp: {:?}",
        short_sample(&llama_text),
        short_sample(&kobold_text)
    );
}

#[test]
#[ignore = "Requires a workspace-local isolated Ollama server and a pre-imported GGUF fixture"]
fn real_ollama_manifest_survives_shared_blob_migration() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.build/engine-qa/ollama");
    let model_root = root.join("models");
    let manifest_path = model_root.join("manifests/registry.ollama.ai/library/uma-qa/latest");
    let original = fs::read(&manifest_path).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let layer = manifest["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|layer| layer["mediaType"] == "application/vnd.ollama.image.model")
        .unwrap();
    let blob_name = layer["digest"].as_str().unwrap().replace(':', "-");
    let blobs = model_root.join("blobs");
    let blob = blobs.join(&blob_name);
    let actual = scan(&blobs)
        .unwrap()
        .models
        .into_iter()
        .find(|model| model.name == blob_name)
        .unwrap();
    let fixture = Fixture::new();
    let library = fixture.dir("library");
    let job = preview(&library, &actual).unwrap();
    let job = apply(&library, &job.id).unwrap();
    assert!(same_file::is_same_file(&blob, &job.entries[0].destination).unwrap());
    assert_eq!(fs::read(&manifest_path).unwrap(), original);
    let agent = ureq::AgentBuilder::new()
        .timeout_read(std::time::Duration::from_secs(90))
        .build();
    let result: serde_json::Value = agent
        .post("http://127.0.0.1:17434/api/generate")
        .send_json(serde_json::json!({
            "model":"uma-qa", "prompt":"Once upon a time", "raw":true,
            "stream":false, "keep_alive":0, "options":{"num_ctx":256,"num_predict":8}
        }))
        .unwrap()
        .into_json()
        .unwrap();
    assert!(result["eval_count"].as_u64().unwrap_or(0) > 0, "{result}");
    finalize(&library, &job.id).unwrap();
    assert_eq!(fs::read(&manifest_path).unwrap(), original);
    assert!(same_file::is_same_file(&blob, &job.entries[0].destination).unwrap());
    println!(
        "Ollama generated {} tokens through its original manifest using the shared blob",
        result["eval_count"]
    );
}

#[test]
#[ignore = "Requires Transformers, PyTorch and MLX-LM in a workspace-local Python environment"]
fn real_checkpoint_runtimes_generate_from_shared_weights() {
    use std::process::Command;
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let python = workspace.join(".build/engine-qa/venv/bin/python");
    let script = workspace.join("qa/engine-checkpoints.py");
    let evidence = Fixture::new();
    let source = evidence.dir("source");
    let library = evidence.dir("library");
    let run = |mode: &str, path: &Path| {
        let result = Command::new(&python)
            .current_dir(&evidence.0)
            .env("HF_HOME", workspace.join(".build/engine-qa/hf"))
            .env("XDG_CACHE_HOME", workspace.join(".build/engine-qa/cache"))
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg(&script)
            .arg(mode)
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{mode} failed:\n{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout).into_owned()
    };
    run("prepare", &source);
    for (engine, format) in [("transformers", Format::SafeTensors), ("mlx", Format::Mlx)] {
        if engine == "mlx" {
            run("prepare-mlx", &source);
        }
        let engine_root = source.join(engine);
        let scanned = scan(&engine_root).unwrap();
        assert_eq!(scanned.models.len(), 1, "{}", scanned.warnings.join(";"));
        assert_eq!(scanned.models[0].format, format);
        let job = preview(&library, &scanned.models[0]).unwrap();
        let job = apply(&library, &job.id).unwrap();
        for entry in &job.entries {
            assert!(same_file::is_same_file(&entry.source, &entry.destination).unwrap());
        }
        let generated = run(engine, &job.model.root);
        println!("{generated}");
        finalize(&library, &job.id).unwrap();
    }
}
