//! Download an explicit immutable Hugging Face model revision to verified local objects.
use crate::{
    db, ensure_payload, hash_file, root_existing, safe_relative, safe_store_dir, scan, Bundle,
    Mapping, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    time::Duration,
};
use ureq::{Agent, AgentBuilder, Response};
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteFile {
    pub name: String,
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Repository {
    pub repo: String,
    pub revision: String,
    pub license: String,
    pub files: Vec<RemoteFile>,
}
fn http() -> Agent {
    AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .build()
}
fn get(client: &Agent, mut url: Url, token: &str, range: Option<u64>) -> Result<Response> {
    for _ in 0..6 {
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Unsafe download redirect".into());
        }
        let mut request = client.get(url.as_str());
        if url.host_str() == Some("huggingface.co") && !token.trim().is_empty() {
            request = request.set("Authorization", &format!("Bearer {}", token.trim()));
        }
        if let Some(offset) = range {
            request = request.set("Range", &format!("bytes={offset}-"));
        }
        let response = request.call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Hugging Face returned HTTP {code}"),
            ureq::Error::Transport(_) => {
                "HTTPS request failed; check connectivity and credentials".into()
            }
        })?;
        if matches!(response.status(), 301 | 302 | 303 | 307 | 308) {
            url = url.join(
                response
                    .header("Location")
                    .ok_or("Redirect has no location")?,
            )?;
            continue;
        }
        return Ok(response);
    }
    Err("Too many download redirects".into())
}
fn repo_parts(repo: &str) -> Result<(&str, &str)> {
    let (owner, name) = repo.split_once('/').ok_or("Use owner/repository")?;
    if owner.is_empty()
        || name.is_empty()
        || name.contains('/')
        || [owner, name].iter().any(|x| {
            !x.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
        || owner == ".."
        || name == ".."
        || owner == "."
        || name == "."
    {
        return Err("Invalid repository name".into());
    }
    Ok((owner, name))
}
fn endpoint(parts: &[&str]) -> Result<Url> {
    let mut url = Url::parse("https://huggingface.co")?;
    {
        let mut path = url.path_segments_mut().map_err(|_| "Invalid endpoint")?;
        for part in parts {
            path.push(part);
        }
    }
    Ok(url)
}

pub fn list(repo: &str, revision: &str, token: &str) -> Result<Repository> {
    let (owner, name) = repo_parts(repo)?;
    if revision.is_empty() {
        return Err("Specify a revision or main".into());
    }
    let mut url = endpoint(&["api", "models", owner, name, "revision", revision])?;
    url.query_pairs_mut().append_pair("blobs", "true");
    let value: Value = get(&http(), url, token, None)?.into_json()?;
    let commit = value
        .get("sha")
        .and_then(Value::as_str)
        .ok_or("Repository has no resolved revision")?;
    if commit.len() != 40 || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Unexpected revision identity".into());
    }
    let license = value
        .get("cardData")
        .and_then(|v| v.get("license"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            value
                .get("tags")
                .and_then(Value::as_array)
                .and_then(|tags| {
                    tags.iter()
                        .filter_map(Value::as_str)
                        .find_map(|tag| tag.strip_prefix("license:").map(str::to_owned))
                })
        })
        .unwrap_or_else(|| "Unknown — review repository license".into());
    let files = value
        .get("siblings")
        .and_then(Value::as_array)
        .ok_or("No repository files")?
        .iter()
        .filter_map(|file| {
            let name = file.get("rfilename")?.as_str()?.to_owned();
            if !safe_relative(Path::new(&name)) {
                return None;
            }
            Some(RemoteFile {
                name,
                bytes: file.get("size").and_then(Value::as_u64).or_else(|| {
                    file.get("lfs")
                        .and_then(|v| v.get("size"))
                        .and_then(Value::as_u64)
                }),
                sha256: file
                    .get("lfs")
                    .and_then(|v| v.get("sha256"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
        .collect();
    Ok(Repository {
        repo: repo.into(),
        revision: commit.into(),
        license,
        files,
    })
}
pub fn select(repository: &Repository, filename: &str) -> Result<Vec<RemoteFile>> {
    if !filename.is_empty() {
        let selected = repository
            .files
            .iter()
            .find(|f| f.name == filename && f.name.ends_with(".gguf"))
            .ok_or("Select an exact GGUF filename")?;
        if let Some((prefix, _, total)) = crate::split_parts(&selected.name) {
            let result: Vec<_> = repository
                .files
                .iter()
                .filter(|f| {
                    crate::split_parts(&f.name).is_some_and(|(p, _, t)| p == prefix && t == total)
                })
                .cloned()
                .collect();
            if result.len() != total as usize {
                return Err("Repository is missing GGUF shards".into());
            }
            return Ok(result);
        }
        return Ok(vec![selected.clone()]);
    }
    let files = repository
        .files
        .iter()
        .filter(|f| {
            let p = Path::new(&f.name);
            let extension = p.extension().and_then(|v| v.to_str()).unwrap_or("");
            matches!(
                extension,
                "safetensors" | "json" | "model" | "txt" | "jinja" | "tiktoken" | "vocab" | "md"
            ) || p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("LICENSE"))
        })
        .cloned()
        .collect::<Vec<_>>();
    if !files.iter().any(|f| f.name.ends_with(".safetensors"))
        || !files.iter().any(|f| f.name == "config.json")
    {
        return Err("No complete SafeTensors/MLX checkpoint found".into());
    }
    Ok(files)
}
fn fetch(
    client: &Agent,
    repo: &Repository,
    file: &RemoteFile,
    stage: &Path,
    token: &str,
) -> Result<PathBuf> {
    let relative = Path::new(&file.name);
    let parent = relative.parent().ok_or("Invalid file path")?;
    if !parent.as_os_str().is_empty() {
        safe_store_dir(stage, parent)?;
    }
    let dest = stage.join(relative);
    let partial = dest.with_file_name(format!(
        ".{}.partial",
        dest.file_name()
            .ok_or("Missing file name")?
            .to_string_lossy()
    ));
    if fs::symlink_metadata(&dest).is_ok_and(|m| m.file_type().is_symlink())
        || fs::symlink_metadata(&partial).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("Download path is a symbolic link".into());
    }
    let matches = |path: &Path| -> bool {
        hash_file(path).is_ok_and(|(hash, size)| {
            file.bytes.is_none_or(|b| b == size)
                && file
                    .sha256
                    .as_ref()
                    .map_or(file.bytes.is_some(), |h| h == &hash)
        })
    };
    if dest.is_file() && matches(&dest) {
        return Ok(dest);
    }
    if dest.exists() {
        return Err("Final download path is occupied; review the staged file".into());
    }
    let (owner, name) = repo_parts(&repo.repo)?;
    let mut parts = vec![owner, name, "resolve", &repo.revision];
    parts.extend(
        relative
            .iter()
            .map(|v| v.to_str().ok_or("Non-UTF-8 path"))
            .collect::<std::result::Result<Vec<_>, _>>()?,
    );
    let url = endpoint(&parts)?;
    let offset = if file.sha256.is_some() {
        fs::metadata(&partial).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };
    if offset > 0 && file.bytes == Some(offset) && matches(&partial) {
        fs::rename(&partial, &dest)?;
        return Ok(dest);
    }
    let response = get(
        client,
        url,
        token,
        if offset > 0 { Some(offset) } else { None },
    )?;
    let append = offset > 0 && response.status() == 206;
    if append
        && !response
            .header("Content-Range")
            .is_some_and(|v| v.starts_with(&format!("bytes {offset}-")))
    {
        return Err("Unexpected resume range".into());
    }
    let mut reader = response.into_reader();
    let mut output = OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(&partial)?;
    std::io::copy(&mut reader, &mut output)?;
    output.sync_all()?;
    drop(output);
    let (hash, bytes) = hash_file(&partial)?;
    if file.bytes.is_some_and(|size| size != bytes)
        || file
            .sha256
            .as_ref()
            .is_some_and(|expected| expected != &hash)
    {
        return Err("Downloaded file failed length or SHA-256 verification; remove the incomplete staged file before retrying".into());
    }
    fs::rename(&partial, &dest)?;
    Ok(dest)
}

pub fn download(
    library: &Path,
    repo: &str,
    revision: &str,
    filename: &str,
    token: &str,
) -> Result<Vec<Bundle>> {
    let root = root_existing(library)?;
    let _guard = crate::lock_library(&root)?;
    // Resolve metadata again so the confirmed immutable revision and file list cannot be stale.
    let repository = list(repo, revision, token)?;
    if repository.revision != revision {
        return Err("Select the resolved immutable commit from the preview".into());
    }
    let selected = select(&repository, filename)?;
    let expected: u64 = selected.iter().filter_map(|f| f.bytes).sum();
    if crate::available_space(&root).is_some_and(|space| space < expected) {
        return Err("Insufficient known free space for this download".into());
    }
    let key = hex::encode(Sha256::digest(format!(
        "{}:{}:{filename}",
        repository.repo, repository.revision
    )));
    let staged = safe_store_dir(&root, &PathBuf::from(".downloads").join(key))?;
    let client = http();
    for file in &selected {
        fetch(&client, &repository, file, &staged, token)?;
    }
    let result = scan(&staged)?;
    if result.models.is_empty() {
        return Err(format!(
            "Downloaded files are not a validated model bundle: {}",
            result.warnings.join("; ")
        )
        .into());
    }
    let connection = db(&root)?;
    let mut imported = Vec::new();
    for mut model in result.models {
        let model_root = root.join("models").join(&model.id);
        for file in &model.files {
            let source = model.root.join(&file.path);
            let mapping = Mapping {
                source: source.clone(),
                destination: model_root.join(&file.path),
                hash: file.hash.clone(),
                bytes: file.bytes,
                backup: PathBuf::new(),
                state: "download".into(),
                replaced: false,
            };
            ensure_payload(&root, &mapping)?;
        }
        model.root = model_root;
        model.provenance = Some(format!(
            "https://huggingface.co/{}/tree/{}",
            repository.repo, repository.revision
        ));
        model.license = Some(repository.license.clone());
        model.source_boundary = Some(root.clone());
        connection.execute("INSERT INTO models(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",rusqlite::params![&model.id,serde_json::to_string(&model)?])?;
        imported.push(model);
    }
    // Only the known staged download tree is removed after verified registration.
    if staged.starts_with(root.join(".downloads")) {
        for file in &selected {
            let path = staged.join(&file.name);
            if path.is_file() && !fs::symlink_metadata(&path)?.file_type().is_symlink() {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(imported)
}
