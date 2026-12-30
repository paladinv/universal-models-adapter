//! Download an explicit immutable Hugging Face model revision to verified local objects.
use crate::{
    db, ensure_payload, hash_file, root_existing, safe_relative, safe_store_dir, scan, Bundle,
    Mapping, Result,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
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
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(416, response)) if range.is_some() => return Ok(response),
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("Hugging Face returned HTTP {code}").into());
            }
            Err(ureq::Error::Transport(_)) => {
                return Err("HTTPS request failed; check connectivity and credentials".into());
            }
        };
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
    list_with_client(&http(), repo, revision, token)
}

fn list_with_client(client: &Agent, repo: &str, revision: &str, token: &str) -> Result<Repository> {
    let (owner, name) = repo_parts(repo)?;
    if revision.is_empty() {
        return Err("Specify a revision or main".into());
    }
    let mut url = endpoint(&["api", "models", owner, name, "revision", revision])?;
    url.query_pairs_mut().append_pair("blobs", "true");
    let value: Value = get(client, url, token, None)?.into_json()?;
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
    if let Some(selection) = filename.strip_prefix("media:") {
        let names: Vec<String> = serde_json::from_str(selection)?;
        if names.is_empty() || names.len() > 10000 {
            return Err("Select media weights and their required component files".into());
        }
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        if unique.len() != names.len() {
            return Err("Duplicate download selection".into());
        }
        return names
            .iter()
            .map(|name| {
                if !safe_relative(Path::new(name)) || !crate::media::eligible(Path::new(name)) {
                    return Err("Unsupported or unsafe media file".into());
                }
                repository
                    .files
                    .iter()
                    .find(|f| &f.name == name)
                    .cloned()
                    .ok_or_else(|| "Selected media file is not in the pinned repository".into())
            })
            .collect();
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Preparing,
    Downloading,
    Verifying,
    Importing,
    Interrupted,
    Failed,
    Complete,
}

impl Phase {
    fn running(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Downloading | Self::Verifying | Self::Importing
        )
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DownloadJob {
    id: String,
    repo: String,
    revision: String,
    filename: String,
    phase: Phase,
    current_file: Option<String>,
    file_bytes: u64,
    verified_bytes: u64,
    total_bytes: Option<u64>,
    verified_files: usize,
    total_files: usize,
    needs_token: bool,
    error: Option<String>,
    model_ids: Vec<String>,
    verified_hashes: BTreeMap<String, String>,
}

impl DownloadJob {
    fn new(id: String, repo: &str, revision: &str, filename: &str) -> Self {
        Self {
            id,
            repo: repo.into(),
            revision: revision.into(),
            filename: filename.into(),
            phase: Phase::Preparing,
            current_file: None,
            file_bytes: 0,
            verified_bytes: 0,
            total_bytes: None,
            verified_files: 0,
            total_files: 0,
            needs_token: false,
            error: None,
            model_ids: Vec::new(),
            verified_hashes: BTreeMap::new(),
        }
    }
}

fn save(connection: &Connection, job: &DownloadJob) -> Result<()> {
    connection.execute(
        "INSERT INTO downloads(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![job.id, serde_json::to_string(job)?],
    )?;
    Ok(())
}

fn load(connection: &Connection, id: &str) -> Result<Option<DownloadJob>> {
    let data: Option<String> = connection
        .query_row("SELECT data FROM downloads WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(data.as_deref().map(serde_json::from_str).transpose()?)
}

fn job_lock(root: &Path, id: &str, create: bool) -> Result<File> {
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid download job ID".into());
    }
    let dir = root.join(".downloads");
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err("Download directory is not a regular directory".into());
    }
    let path = dir.join(format!("{id}.lock"));
    if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file()) {
        return Err("Download lock path is not a regular file".into());
    }
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)?)
}

pub fn jobs(library: &Path) -> Result<Vec<DownloadJob>> {
    let root = root_existing(library)?;
    let connection = db(&root)?;
    let mut statement = connection.prepare("SELECT data FROM downloads ORDER BY rowid DESC")?;
    let mut results = Vec::new();
    for row in statement.query_map([], |row| row.get::<_, String>(0))? {
        let mut job: DownloadJob = serde_json::from_str(&row?)?;
        if job.phase.running() {
            let active = job_lock(&root, &job.id, false).is_ok_and(|lock| {
                matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock))
            });
            if !active {
                job.phase = Phase::Interrupted;
            }
        }
        results.push(job);
    }
    Ok(results)
}

struct Transfer<'a> {
    connection: &'a Connection,
    job: &'a mut DownloadJob,
    last_update: Instant,
}

impl Transfer<'_> {
    fn save(&mut self) -> Result<()> {
        save(self.connection, self.job)?;
        self.last_update = Instant::now();
        Ok(())
    }

    fn phase(&mut self, phase: Phase, file_bytes: u64) -> Result<()> {
        self.job.phase = phase;
        self.job.file_bytes = file_bytes;
        self.save()
    }

    fn progress(&mut self, bytes: u64) -> Result<()> {
        self.job.file_bytes = bytes;
        if self.last_update.elapsed() >= Duration::from_millis(350) {
            self.save()?;
        }
        Ok(())
    }
}

fn reusable_file(
    path: &Path,
    file: &RemoteFile,
    known_hash: Option<&str>,
) -> Option<(String, u64)> {
    let expected_hash = file.sha256.as_deref().or(known_hash)?;
    hash_file(path).ok().filter(|(hash, size)| {
        hash == expected_hash && file.bytes.is_none_or(|expected| expected == *size)
    })
}

fn valid_resume_range(response: &Response, offset: u64, expected: Option<u64>) -> bool {
    response.header("Content-Range").is_some_and(|header| {
        let Some((range, total)) = header
            .strip_prefix("bytes ")
            .and_then(|value| value.split_once('/'))
        else {
            return false;
        };
        let Some((start, end)) = range.split_once('-') else {
            return false;
        };
        start.parse::<u64>() == Ok(offset)
            && end
                .parse::<u64>()
                .ok()
                .zip(total.parse::<u64>().ok())
                .is_some_and(|(end, total)| {
                    end >= offset
                        && end.checked_add(1) == Some(total)
                        && expected.is_none_or(|bytes| bytes == total)
                })
    })
}

fn transfer_file(
    file: &RemoteFile,
    stage: &Path,
    transfer: &mut Transfer<'_>,
    mut request: impl FnMut(Option<u64>) -> Result<Response>,
) -> Result<u64> {
    let relative = Path::new(&file.name);
    if !safe_relative(relative) {
        return Err("Unsafe download path".into());
    }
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
    for path in [&dest, &partial] {
        if fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_file()) {
            return Err("Download path is not a regular file".into());
        }
    }

    let known_hash = transfer.job.verified_hashes.get(&file.name).cloned();
    transfer.job.current_file = Some(file.name.clone());
    transfer.phase(Phase::Verifying, 0)?;
    if let Some((_, bytes)) = reusable_file(&dest, file, known_hash.as_deref()) {
        return Ok(bytes);
    }
    let partial_size = fs::metadata(&partial).map_or(0, |meta| meta.len());
    if partial_size > 0 && file.bytes.is_none_or(|size| partial_size == size) {
        if let Some((hash, bytes)) = reusable_file(&partial, file, known_hash.as_deref()) {
            transfer.job.verified_hashes.insert(file.name.clone(), hash);
            transfer.save()?;
            fs::rename(&partial, &dest)?;
            return Ok(bytes);
        }
    }

    // A partial file can only be resumed when there is a checksum for the complete result.
    let mut offset = if (file.sha256.is_some() || known_hash.is_some())
        && file.bytes.is_none_or(|size| partial_size < size)
    {
        partial_size
    } else {
        0
    };
    if offset == 0 && partial_size > 0 {
        fs::remove_file(&partial)?;
    }
    let available = crate::available_space(stage);
    if available
        .zip(file.bytes)
        .is_some_and(|(free, bytes)| free < bytes.saturating_sub(offset))
    {
        return Err("Insufficient free space for the remaining file data".into());
    }

    transfer.phase(Phase::Downloading, offset)?;
    let response = request((offset > 0).then_some(offset))?;
    let response = if offset > 0
        && (response.status() == 416
            || response.status() == 206 && !valid_resume_range(&response, offset, file.bytes))
    {
        let response = request(None)?;
        if response.status() != 200 {
            return Err("Unexpected response while restarting this file".into());
        }
        response
    } else {
        response
    };
    let append =
        offset > 0 && response.status() == 206 && valid_resume_range(&response, offset, file.bytes);
    if !append && response.status() != 200 {
        return Err("Unexpected download response".into());
    }
    if !append && offset > 0 {
        if available
            .zip(file.bytes)
            .is_some_and(|(free, bytes)| free.saturating_add(offset) < bytes)
        {
            return Err("Insufficient free space to restart this file".into());
        }
        offset = 0;
        transfer.phase(Phase::Downloading, offset)?;
    }

    let mut reader = response.into_reader();
    let mut output = OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(&partial)?;
    let mut buffer = vec![0; 256 * 1024];
    let mut received = offset;
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        received += count as u64;
        if file.bytes.is_some_and(|size| received > size) {
            drop(output);
            fs::remove_file(&partial)?;
            return Err(
                "Downloaded file exceeded its published size; retry to fetch it again".into(),
            );
        }
        output.write_all(&buffer[..count])?;
        transfer.progress(received)?;
    }
    output.sync_all()?;
    drop(output);

    transfer.phase(Phase::Verifying, received)?;
    let (hash, bytes) = hash_file(&partial)?;
    if file.bytes.is_some_and(|size| bytes < size) {
        return Err("Download ended before the complete file arrived".into());
    }
    if file
        .sha256
        .as_deref()
        .or(known_hash.as_deref())
        .is_some_and(|expected| expected != hash)
    {
        fs::remove_file(&partial)?;
        transfer.job.file_bytes = 0;
        return Err("Downloaded file failed SHA-256 verification; retry to fetch it again".into());
    }
    // Persist the verified digest before publishing the staged file. If the process
    // exits here, the next attempt can verify the partial file and promote it.
    transfer.job.verified_hashes.insert(file.name.clone(), hash);
    transfer.save()?;
    fs::rename(&partial, &dest)?;
    Ok(bytes)
}

pub fn download(
    library: &Path,
    repo: &str,
    revision: &str,
    filename: &str,
    token: &str,
) -> Result<Vec<Bundle>> {
    repo_parts(repo)?;
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Select the resolved immutable commit from the preview".into());
    }
    let id = hex::encode(Sha256::digest(format!("{repo}:{revision}:{filename}")));
    let root = root_existing(library)?;
    let _guard = crate::lock_library(&root)?;
    let connection = db(&root)?;
    let job =
        load(&connection, &id)?.unwrap_or_else(|| DownloadJob::new(id, repo, revision, filename));
    run_job(&root, &connection, job, token)
}

pub fn retry(library: &Path, id: &str, token: &str) -> Result<Vec<Bundle>> {
    let root = root_existing(library)?;
    let _guard = crate::lock_library(&root)?;
    let connection = db(&root)?;
    let job = load(&connection, id)?.ok_or("Download job not found")?;
    run_job(&root, &connection, job, token)
}

fn run_job(
    root: &Path,
    connection: &Connection,
    mut job: DownloadJob,
    token: &str,
) -> Result<Vec<Bundle>> {
    if job.phase == Phase::Complete {
        return job
            .model_ids
            .iter()
            .map(|id| {
                let data: String =
                    connection.query_row("SELECT data FROM models WHERE id=?1", [id], |row| {
                        row.get(0)
                    })?;
                Ok(serde_json::from_str(&data)?)
            })
            .collect();
    }

    safe_store_dir(root, Path::new(".downloads"))?;
    let lock = job_lock(root, &job.id, true)?;
    lock.try_lock()?;
    job.error = None;
    job.needs_token |= !token.trim().is_empty();
    let file_bytes = job.file_bytes;
    let mut transfer = Transfer {
        connection,
        job: &mut job,
        last_update: Instant::now(),
    };
    transfer.phase(Phase::Preparing, file_bytes)?;
    match download_payload(root, &mut transfer, token) {
        Ok(models) => Ok(models),
        Err(error) => {
            let message = error.to_string();
            transfer.job.needs_token |= matches!(
                message.as_str(),
                "Hugging Face returned HTTP 401" | "Hugging Face returned HTTP 403"
            );
            transfer.job.error = Some(message);
            transfer.job.phase = Phase::Failed;
            transfer.save()?;
            Err(error)
        }
    }
}

fn download_payload(root: &Path, transfer: &mut Transfer<'_>, token: &str) -> Result<Vec<Bundle>> {
    // Revalidate the file selection against the same immutable revision on every attempt.
    let repository = list(&transfer.job.repo, &transfer.job.revision, token)?;
    if repository.revision != transfer.job.revision {
        return Err("The repository no longer resolves to the selected commit".into());
    }
    let selected = select(&repository, &transfer.job.filename)?;
    transfer.job.total_bytes = selected.iter().map(|file| file.bytes).sum();
    transfer.job.total_files = selected.len();
    transfer.job.verified_bytes = 0;
    transfer.job.verified_files = 0;
    transfer.job.file_bytes = 0;
    let staged = safe_store_dir(root, &Path::new(".downloads").join(&transfer.job.id))?;
    let client = http();
    let (owner, name) = repo_parts(&repository.repo)?;
    for file in &selected {
        let mut parts = vec![owner, name, "resolve", &repository.revision];
        parts.extend(
            Path::new(&file.name)
                .iter()
                .map(|part| part.to_str().ok_or("Non-UTF-8 path"))
                .collect::<std::result::Result<Vec<_>, _>>()?,
        );
        let url = endpoint(&parts)?;
        let bytes = transfer_file(file, &staged, transfer, |range| {
            get(&client, url.clone(), token, range)
        })?;
        transfer.job.verified_bytes += bytes;
        transfer.job.verified_files += 1;
        transfer.job.file_bytes = 0;
        transfer.save()?;
    }

    transfer.job.current_file = None;
    transfer.phase(Phase::Importing, 0)?;
    let result = scan(&staged)?;
    if result.models.is_empty() {
        return Err(format!(
            "Downloaded files are not a validated model bundle: {}",
            result.warnings.join("; ")
        )
        .into());
    }

    let mut imported = Vec::new();
    for mut model in result.models {
        let model_root = root.join("models").join(&model.id);
        for file in &model.files {
            let mapping = Mapping {
                source: model.root.join(&file.path),
                destination: model_root.join(&file.path),
                hash: file.hash.clone(),
                bytes: file.bytes,
                backup: PathBuf::new(),
                state: "download".into(),
                replaced: false,
            };
            ensure_payload(root, &mapping)?;
        }
        model.root = model_root;
        model.provenance = Some(format!(
            "https://huggingface.co/{}/tree/{}",
            repository.repo, repository.revision
        ));
        model.license = Some(repository.license.clone());
        model.source_boundary = Some(root.to_owned());
        imported.push(model);
    }

    // Keep verified staging files until both the catalog and the completed job are durable.
    let transaction = transfer.connection.unchecked_transaction()?;
    for model in &imported {
        transaction.execute(
            "INSERT INTO models(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![model.id, serde_json::to_string(model)?],
        )?;
    }
    transfer.job.model_ids = imported.iter().map(|model| model.id.clone()).collect();
    transfer.job.phase = Phase::Complete;
    transfer.job.verified_hashes.clear();
    save(&transaction, transfer.job)?;
    transaction.commit()?;
    for file in &selected {
        let path = staged.join(&file.name);
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_reuses_verified_file_and_resumes_remaining_bytes_after_restart() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.build/qa")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let fixture = Fixture(root);
        let root = &fixture.0;
        let id = "a".repeat(64);
        let stage = safe_store_dir(root, &Path::new(".downloads").join(&id)).unwrap();
        let first = RemoteFile {
            name: "config.json".into(),
            bytes: Some(2),
            sha256: None,
        };
        let second = RemoteFile {
            name: "weights.safetensors".into(),
            bytes: Some(6),
            sha256: Some(hex::encode(Sha256::digest(b"abcdef"))),
        };
        {
            let connection = db(root).unwrap();
            let mut job = DownloadJob::new(id.clone(), "qa/test", &"b".repeat(40), "");
            let lock = job_lock(root, &id, true).unwrap();
            lock.try_lock().unwrap();
            let mut transfer = Transfer {
                connection: &connection,
                job: &mut job,
                last_update: Instant::now(),
            };
            let bytes = transfer_file(&first, &stage, &mut transfer, |range| {
                assert_eq!(range, None);
                Ok(Response::new(200, "OK", "{}")?)
            })
            .unwrap();
            transfer.job.verified_bytes = bytes;
            transfer.job.verified_files = 1;
            let result = transfer_file(&second, &stage, &mut transfer, |range| {
                assert_eq!(range, None);
                Ok(Response::new(200, "OK", "abc")?)
            });
            assert!(result.is_err());
            assert_eq!(jobs(root).unwrap()[0].phase, Phase::Verifying);
        }

        let history = jobs(root).unwrap();
        assert_eq!(history[0].phase, Phase::Interrupted);
        assert_eq!(history[0].verified_files, 1);
        assert_eq!(history[0].file_bytes, 3);
        assert_eq!(
            history[0].current_file.as_deref(),
            Some("weights.safetensors")
        );

        let connection = db(root).unwrap();
        let mut job = load(&connection, &id).unwrap().unwrap();
        let mut transfer = Transfer {
            connection: &connection,
            job: &mut job,
            last_update: Instant::now(),
        };
        assert_eq!(
            transfer_file(&first, &stage, &mut transfer, |_| panic!(
                "verified file was requested again"
            ))
            .unwrap(),
            2
        );
        assert_eq!(
            transfer_file(&second, &stage, &mut transfer, |range| {
                assert_eq!(range, Some(3));
                Ok(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\n\r\ndef"
                        .parse()?,
                )
            })
            .unwrap(),
            6
        );
        assert_eq!(fs::read(stage.join(&second.name)).unwrap(), b"abcdef");

        fs::write(stage.join(&first.name), b"[]").unwrap();
        assert_eq!(
            transfer_file(&first, &stage, &mut transfer, |range| {
                assert_eq!(range, None);
                Ok(Response::new(200, "OK", "{}")?)
            })
            .unwrap(),
            2
        );
        assert_eq!(fs::read(stage.join(&first.name)).unwrap(), b"{}");
    }
}

pub mod discovery;
