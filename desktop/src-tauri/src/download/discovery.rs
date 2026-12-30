//! Browse public Hugging Face model metadata and rank selectable downloads locally.
use super::*;
use crate::hardware::{self, Fit, Hardware};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchFormat {
    All,
    Gguf,
    Safetensors,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchCursor {
    gguf: Option<String>,
    safetensors: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DiscoveryPage {
    pub hardware: Hardware,
    pub models: Vec<DiscoveredModel>,
    pub next: Option<SearchCursor>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DiscoveredModel {
    repo: String,
    revision: Option<String>,
    downloads: u64,
    pipeline: Option<String>,
    gated: bool,
    license: Option<String>,
    variant: Option<Variant>,
    variant_count: usize,
    rank: u8,
    issue: Option<String>,
}

#[derive(Debug, Serialize)]
struct Variant {
    filename: String,
    weight_bytes: Option<u64>,
    comfortable_bytes: Option<u64>,
    minimum_bytes: Option<u64>,
    download_bytes: Option<u64>,
    known_download_bytes: u64,
    cpu: hardware::MemoryFit,
    gpus: Vec<hardware::MemoryFit>,
    rank: u8,
}

struct Candidate {
    repo: String,
    downloads: u64,
    pipeline: Option<String>,
    gated: bool,
    revision: Option<String>,
}

fn next_cursor(header: Option<&str>) -> Option<String> {
    header?.split(',').find_map(|link| {
        let (url, attributes) = link.trim().strip_prefix('<')?.split_once('>')?;
        if !attributes
            .split(';')
            .any(|attribute| attribute.trim() == "rel=\"next\"")
        {
            return None;
        }
        let url = Url::parse(url).ok()?;
        if url.scheme() != "https"
            || url.host_str() != Some("huggingface.co")
            || url.path() != "/api/models"
        {
            return None;
        }
        url.query_pairs()
            .find_map(|(name, value)| (name == "cursor").then(|| value.into_owned()))
    })
}

fn search_format(
    client: &Agent,
    query: &str,
    format: &str,
    cursor: Option<&str>,
) -> Result<(Vec<Candidate>, Option<String>)> {
    let mut url = endpoint(&["api", "models"])?;
    {
        let mut params = url.query_pairs_mut();
        params
            .append_pair("filter", format)
            .append_pair("sort", "downloads")
            .append_pair("direction", "-1")
            .append_pair("limit", "8");
        if !query.is_empty() {
            params.append_pair("search", query);
        }
        for field in ["downloads", "pipeline_tag", "gated", "sha"] {
            params.append_pair("expand[]", field);
        }
        if let Some(cursor) = cursor {
            params.append_pair("cursor", cursor);
        }
    }
    let response = get(client, url, "", None)?;
    let next = next_cursor(response.header("Link"));
    let items: Vec<Value> = response.into_json()?;
    let candidates = items
        .into_iter()
        .filter_map(|item| {
            let repo = item["id"].as_str().or_else(|| item["modelId"].as_str())?;
            repo_parts(repo).ok()?;
            let gated = item["gated"]
                .as_bool()
                .unwrap_or_else(|| item["gated"].as_str().is_some_and(|value| value != "false"));
            let revision = item["sha"]
                .as_str()
                .filter(|sha| sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .map(str::to_owned);
            Some(Candidate {
                repo: repo.to_owned(),
                downloads: item["downloads"].as_u64().unwrap_or(0),
                pipeline: item["pipeline_tag"].as_str().map(str::to_owned),
                gated,
                revision,
            })
        })
        .collect();
    Ok((candidates, next))
}

fn rank(preview: &hardware::MemoryPreview) -> u8 {
    if preview
        .gpus
        .iter()
        .any(|gpu| gpu.status == Fit::Comfortable)
    {
        0
    } else if preview.cpu.status == Fit::Comfortable {
        1
    } else if preview.cpu.status == Fit::Tight
        || preview.gpus.iter().any(|gpu| gpu.status == Fit::Tight)
    {
        2
    } else if preview.cpu.status == Fit::Unknown
        || preview.gpus.iter().any(|gpu| gpu.status == Fit::Unknown)
    {
        3
    } else {
        4
    }
}

fn variants(repository: &Repository, format: SearchFormat, device: &Hardware) -> Vec<Variant> {
    let mut variants = Vec::new();
    let mut filenames = BTreeSet::new();
    if format != SearchFormat::Safetensors {
        for file in &repository.files {
            if !file.name.ends_with(".gguf") || file.name.to_ascii_lowercase().contains("mmproj") {
                continue;
            }
            if crate::split_parts(&file.name).is_some_and(|(_, index, _)| index != 1) {
                continue;
            }
            filenames.insert(file.name.as_str());
        }
    }
    if format != SearchFormat::Gguf {
        filenames.insert("");
    }
    for filename in filenames {
        let Ok(files) = select(repository, filename) else {
            continue;
        };
        if let Some((prefix, _, total)) = crate::split_parts(filename) {
            let indices = files
                .iter()
                .filter_map(|file| crate::split_parts(&file.name))
                .filter_map(|(part, index, count)| {
                    (part == prefix && count == total).then_some(index)
                })
                .collect::<BTreeSet<_>>();
            if total == 0
                || indices.len() != total as usize
                || indices.first() != Some(&1)
                || indices.last() != Some(&total)
            {
                continue;
            }
        }
        let preview = hardware::estimate(device.clone(), &files);
        let rank = rank(&preview);
        variants.push(Variant {
            filename: filename.into(),
            weight_bytes: preview
                .complete_weight_sizes
                .then_some(preview.known_weight_bytes),
            comfortable_bytes: preview.comfortable_bytes,
            minimum_bytes: preview.minimum_bytes,
            download_bytes: files
                .iter()
                .try_fold(0u64, |total, file| total.checked_add(file.bytes?)),
            known_download_bytes: files
                .iter()
                .filter_map(|file| file.bytes)
                .fold(0u64, u64::saturating_add),
            cpu: preview.cpu,
            gpus: preview.gpus,
            rank,
        });
    }
    variants.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then(
                a.weight_bytes
                    .unwrap_or(u64::MAX)
                    .cmp(&b.weight_bytes.unwrap_or(u64::MAX)),
            )
            .then(a.filename.cmp(&b.filename))
    });
    variants
}

fn inspect_candidate(
    client: &Agent,
    candidate: &Candidate,
    format: SearchFormat,
    device: &Hardware,
) -> DiscoveredModel {
    let mut model = DiscoveredModel {
        repo: candidate.repo.clone(),
        revision: candidate.revision.clone(),
        downloads: candidate.downloads,
        pipeline: candidate.pipeline.clone(),
        gated: candidate.gated,
        license: None,
        variant: None,
        variant_count: 0,
        rank: 3,
        issue: None,
    };
    match list_with_client(
        client,
        &candidate.repo,
        candidate.revision.as_deref().unwrap_or("main"),
        "",
    ) {
        Ok(repository) => {
            let variants = variants(&repository, format, device);
            model.revision = Some(repository.revision);
            model.license = Some(repository.license);
            model.variant_count = variants.len();
            model.variant = variants.into_iter().next();
            if let Some(variant) = &model.variant {
                model.rank = variant.rank;
            } else {
                model.issue = Some("No complete selectable model variant found.".into());
            }
        }
        Err(error) => {
            model.issue = Some(error.to_string());
        }
    }
    model
}

pub fn search(
    query: &str,
    format: SearchFormat,
    cursor: Option<SearchCursor>,
) -> Result<DiscoveryPage> {
    let query = query.trim();
    if query.len() > 256 {
        return Err("Search text is too long".into());
    }
    if cursor.as_ref().is_some_and(|cursor| {
        [cursor.gguf.as_deref(), cursor.safetensors.as_deref()]
            .into_iter()
            .flatten()
            .any(|value| value.len() > 4096)
    }) {
        return Err("Invalid search cursor".into());
    }
    let device = hardware::detect();
    let client = AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let mut candidates = BTreeMap::new();
    let mut next = SearchCursor::default();
    let mut warnings = Vec::new();
    let mut successful = 0;
    for (tag, enabled, previous, following) in [
        (
            "gguf",
            format != SearchFormat::Safetensors,
            cursor.as_ref().and_then(|cursor| cursor.gguf.as_deref()),
            &mut next.gguf,
        ),
        (
            "safetensors",
            format != SearchFormat::Gguf,
            cursor
                .as_ref()
                .and_then(|cursor| cursor.safetensors.as_deref()),
            &mut next.safetensors,
        ),
    ] {
        if !enabled || cursor.is_some() && previous.is_none() {
            continue;
        }
        match search_format(&client, query, tag, previous) {
            Ok((results, cursor)) => {
                successful += 1;
                *following = cursor;
                for candidate in results {
                    candidates
                        .entry(candidate.repo.clone())
                        .or_insert(candidate);
                }
            }
            Err(error) => {
                warnings.push(format!("Could not browse {tag}: {error}"));
            }
        }
    }
    if successful == 0 && !warnings.is_empty() {
        return Err(warnings.join("; ").into());
    }
    let candidates: Vec<_> = candidates.into_values().collect();
    let mut models = Vec::new();
    for batch in candidates.chunks(4) {
        std::thread::scope(|scope| -> Result<()> {
            let workers: Vec<_> = batch
                .iter()
                .map(|candidate| {
                    scope.spawn(|| inspect_candidate(&client, candidate, format, &device))
                })
                .collect();
            for worker in workers {
                models.push(
                    worker
                        .join()
                        .map_err(|_| "Model metadata inspection failed")?,
                );
            }
            Ok(())
        })?;
    }
    models.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then(b.downloads.cmp(&a.downloads))
            .then(a.repo.cmp(&b.repo))
    });
    let next = (next.gguf.is_some() || next.safetensors.is_some()).then_some(next);
    Ok(DiscoveryPage {
        hardware: device,
        models,
        next,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_smallest_best_fit_and_counts_complete_shards_once() {
        let gib = 1024 * 1024 * 1024;
        let device = Hardware {
            ram_bytes: Some(16 * gib),
            gpus: vec![hardware::Gpu {
                name: "GPU".into(),
                dedicated_vram_bytes: Some(8 * gib),
                shared_memory_bytes: None,
                unified: false,
            }],
        };
        let repository = Repository {
            repo: "test/model".into(),
            revision: "a".repeat(40),
            license: "MIT".into(),
            files: [
                ("large.gguf", 40 * gib),
                ("q4-00001-of-00002.gguf", gib),
                ("q4-00002-of-00002.gguf", gib),
                ("q8.gguf", 7 * gib),
                ("mmproj.gguf", gib),
                ("incomplete-00001-of-00002.gguf", gib),
            ]
            .into_iter()
            .map(|(name, bytes)| RemoteFile {
                name: name.into(),
                bytes: Some(bytes),
                sha256: None,
            })
            .collect(),
        };
        let variants = variants(&repository, SearchFormat::All, &device);
        assert_eq!(variants.len(), 3);
        assert_eq!(variants[0].filename, "q4-00001-of-00002.gguf");
        assert_eq!(variants[0].weight_bytes, Some(2 * gib));
        assert_eq!(variants[0].rank, 0);
        assert_eq!(variants[1].rank, 1);
        assert_eq!(variants[2].rank, 4);
    }

    #[test]
    fn comparison_uses_selected_shards_and_labels_quantization_and_engine_support() {
        let gib = 1024 * 1024 * 1024;
        let device = Hardware {
            ram_bytes: Some(16 * gib),
            gpus: vec![hardware::Gpu {
                name: "GPU".into(),
                dedicated_vram_bytes: Some(8 * gib),
                shared_memory_bytes: None,
                unified: false,
            }],
        };
        let repository = Repository {
            repo: "test/compare".into(),
            revision: "a".repeat(40),
            license: "MIT".into(),
            files: [
                ("model-Q4_K_M-00001-of-00002.gguf", 2 * gib),
                ("model-Q4_K_M-00002-of-00002.gguf", 2 * gib),
                ("model.safetensors", 3 * gib),
                ("config.json", 4096),
            ]
            .into_iter()
            .map(|(name, bytes)| RemoteFile {
                name: name.into(),
                bytes: Some(bytes),
                sha256: None,
            })
            .collect(),
        };
        let config = serde_json::json!({"quantization_config": {"quant_method":"awq", "bits":4}});
        let compared: Vec<_> = variants(&repository, SearchFormat::All, &device)
            .into_iter()
            .map(|variant| compared_variant(variant, Some(&config)))
            .collect();
        let gguf = compared
            .iter()
            .find(|entry| entry.format == Some(crate::Format::Gguf))
            .unwrap();
        assert_eq!(gguf.quantization.as_deref(), Some("Q4_K_M"));
        assert_eq!(gguf.variant.download_bytes, Some(4 * gib));
        assert_eq!(gguf.variant.gpus[0].status, Fit::Tight);
        assert_eq!(
            gguf.compatibility.get("llamacpp").map(String::as_str),
            Some("candidate")
        );
        let checkpoint = compared
            .iter()
            .find(|entry| entry.format == Some(crate::Format::SafeTensors))
            .unwrap();
        assert_eq!(checkpoint.quantization.as_deref(), Some("4-bit (awq)"));
        assert_eq!(checkpoint.variant.download_bytes, Some(3 * gib + 4096));
        assert_eq!(checkpoint.variant.cpu.status, Fit::Comfortable);
        assert_eq!(
            checkpoint
                .compatibility
                .get("transformers")
                .map(String::as_str),
            Some("candidate")
        );
        let mlx = serde_json::json!({"quantization":{"bits":4, "group_size":64}});
        let variant = variants(&repository, SearchFormat::Safetensors, &device)
            .pop()
            .unwrap();
        let mlx = compared_variant(variant, Some(&mlx));
        assert_eq!(mlx.format, Some(crate::Format::Mlx));
        assert_eq!(mlx.quantization.as_deref(), Some("4-bit"));
        assert_eq!(filename_quantization("Qwen3-model.gguf"), None);
        assert_eq!(
            checkpoint_quantization(
                &serde_json::json!({"quantization_config":null,"torch_dtype":"bfloat16"})
            )
            .unwrap()
            .0,
            "bfloat16"
        );
    }

    #[test]
    fn validates_pagination_cursor() {
        assert_eq!(
            next_cursor(Some(
                "<https://huggingface.co/api/models?cursor=abc%3D>; rel=\"next\""
            )),
            Some("abc=".into())
        );
        assert_eq!(
            next_cursor(Some(
                "<https://example.com/api/models?cursor=abc>; rel=\"next\""
            )),
            None
        );
    }
}

#[derive(Debug, Deserialize)]
pub struct ComparisonSelection {
    pub repo: String,
    pub revision: Option<String>,
    pub filename: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    hardware: Hardware,
    engines: Vec<crate::Engine>,
    models: Vec<ComparedModel>,
}

#[derive(Debug, Serialize)]
struct ComparedModel {
    repo: String,
    revision: Option<String>,
    preferred: Option<String>,
    variants: Vec<ComparedVariant>,
    license: Option<String>,
    issue: Option<String>,
}

#[derive(Debug, Serialize)]
struct ComparedVariant {
    #[serde(flatten)]
    variant: Variant,
    format: Option<crate::Format>,
    quantization: Option<String>,
    quantization_source: Option<String>,
    compatibility: BTreeMap<String, String>,
}

fn filename_quantization(filename: &str) -> Option<String> {
    let name = Path::new(filename)
        .file_stem()?
        .to_str()?
        .to_ascii_uppercase();
    for part in name.split(['-', '.']) {
        if matches!(
            part,
            "F16" | "FP16" | "BF16" | "F32" | "FP32" | "F64" | "FP8" | "MXFP4" | "NVFP4"
        ) {
            return Some(part.to_owned());
        }
        let Some(code) = part
            .strip_prefix("IQ")
            .or_else(|| part.strip_prefix("TQ"))
            .or_else(|| part.strip_prefix('Q'))
        else {
            continue;
        };
        let mut chars = code.chars();
        if chars
            .next()
            .is_some_and(|digit| ('1'..='8').contains(&digit))
        {
            let suffix = chars.as_str();
            if suffix.is_empty()
                || suffix.starts_with('_')
                    && suffix
                        .chars()
                        .all(|character| character == '_' || character.is_ascii_alphanumeric())
            {
                return Some(part.to_owned());
            }
        }
    }
    None
}

fn checkpoint_quantization(config: &Value) -> Option<(String, String)> {
    if let Some(quantization) = config
        .get("quantization_config")
        .filter(|value| value.is_object())
        .or_else(|| config.get("quantization").filter(|value| value.is_object()))
    {
        let method = quantization
            .get("quant_method")
            .or_else(|| quantization.get("mode"))
            .and_then(Value::as_str);
        let bits = quantization
            .get("bits")
            .or_else(|| quantization.get("weight_bits"))
            .and_then(Value::as_u64)
            .or_else(|| {
                if quantization.get("load_in_4bit").and_then(Value::as_bool) == Some(true) {
                    Some(4)
                } else if quantization.get("load_in_8bit").and_then(Value::as_bool) == Some(true) {
                    Some(8)
                } else {
                    None
                }
            });
        let description = match (bits, method) {
            (Some(bits), Some(method)) => format!("{bits}-bit ({method})"),
            (Some(bits), None) => format!("{bits}-bit"),
            (None, Some(method)) => method.to_owned(),
            (None, None) => return None,
        };
        return Some((description, "Checkpoint configuration".into()));
    }
    let dtype = config
        .get("dtype")
        .or_else(|| config.get("torch_dtype"))
        .and_then(Value::as_str)?;
    Some((dtype.to_owned(), "Declared configuration dtype".into()))
}

fn fetch_config(client: &Agent, repository: &Repository) -> Result<Value> {
    const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
    let (owner, name) = repo_parts(&repository.repo)?;
    let file = repository
        .files
        .iter()
        .find(|file| file.name == "config.json")
        .ok_or("No checkpoint configuration")?;
    if file.bytes.is_some_and(|bytes| bytes > MAX_CONFIG_BYTES) {
        return Err("Checkpoint configuration is too large to preview".into());
    }
    let url = endpoint(&[owner, name, "resolve", &repository.revision, &file.name])?;
    let response = get(client, url, "", None)?;
    if response.status() != 200 {
        return Err("Could not retrieve checkpoint configuration".into());
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Checkpoint configuration is too large to preview".into());
    }
    let config: Value = serde_json::from_slice(&bytes)?;
    if !config.is_object() {
        return Err("Invalid checkpoint configuration".into());
    }
    Ok(config)
}

fn compared_variant(variant: Variant, config: Option<&Value>) -> ComparedVariant {
    let format = if variant.filename.is_empty() {
        config.map(crate::checkpoint_format)
    } else {
        Some(crate::Format::Gguf)
    };
    let quantization = if variant.filename.is_empty() {
        config.and_then(checkpoint_quantization)
    } else {
        filename_quantization(&variant.filename).map(|label| (label, "Filename estimate".into()))
    };
    let compatibility = format
        .as_ref()
        .map(crate::compatibility)
        .unwrap_or_default();
    ComparedVariant {
        variant,
        format,
        quantization: quantization.as_ref().map(|(label, _)| label.clone()),
        quantization_source: quantization.map(|(_, source)| source),
        compatibility,
    }
}

fn compare_repository(
    client: &Agent,
    selection: &ComparisonSelection,
    device: &Hardware,
) -> ComparedModel {
    let mut model = ComparedModel {
        repo: selection.repo.clone(),
        revision: selection.revision.clone(),
        preferred: selection.filename.clone(),
        variants: Vec::new(),
        license: None,
        issue: None,
    };
    match list_with_client(
        client,
        &selection.repo,
        selection.revision.as_deref().unwrap_or("main"),
        "",
    ) {
        Ok(repository) => {
            if selection
                .revision
                .as_ref()
                .is_some_and(|revision| revision != &repository.revision)
            {
                model.issue = Some("The selected revision could not be resolved".into());
                return model;
            }
            let variants = variants(&repository, SearchFormat::All, device);
            let config = if variants.iter().any(|variant| variant.filename.is_empty()) {
                match fetch_config(client, &repository) {
                    Ok(config) => Some(config),
                    Err(error) => {
                        model.issue =
                            Some(format!("Checkpoint configuration unavailable: {error}"));
                        None
                    }
                }
            } else {
                None
            };
            model.revision = Some(repository.revision);
            model.license = Some(repository.license);
            model.variants = variants
                .into_iter()
                .map(|variant| compared_variant(variant, config.as_ref()))
                .collect();
            if model.variants.is_empty() {
                model.issue = Some("No complete selectable model variant found.".into());
            }
        }
        Err(error) => model.issue = Some(error.to_string()),
    }
    model
}

pub fn compare(selections: &[ComparisonSelection]) -> Result<Comparison> {
    if !(2..=4).contains(&selections.len()) {
        return Err("Select two to four model repositories to compare".into());
    }
    let mut repos = BTreeSet::new();
    for selection in selections {
        repo_parts(&selection.repo)?;
        if !repos.insert(&selection.repo) {
            return Err("Select distinct model repositories".into());
        }
        if selection.revision.as_ref().is_some_and(|revision| {
            revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err("Invalid model revision".into());
        }
    }
    let device = hardware::detect();
    let client = AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let models = std::thread::scope(|scope| -> Result<Vec<_>> {
        let workers: Vec<_> = selections
            .iter()
            .map(|selection| scope.spawn(|| compare_repository(&client, selection, &device)))
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .map_err(|_| "Model comparison inspection failed".into())
            })
            .collect()
    })?;
    Ok(Comparison {
        hardware: device,
        engines: crate::engines(),
        models,
    })
}
