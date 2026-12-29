use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReferenceKind {
    Attachment,
    Migration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceRepair {
    kind: ReferenceKind,
    id: String,
    index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReferenceProblem {
    Missing,
    Occupied,
    FolderUnavailable,
    Inaccessible,
    SharedPayloadUnavailable,
    Ambiguous,
    MigrationPending,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferenceIssue {
    kind: ReferenceKind,
    path: PathBuf,
    problem: ReferenceProblem,
    repair: Option<ReferenceRepair>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub model_id: String,
    pub name: String,
    pub healthy: bool,
    pub payload_issues: Vec<PathBuf>,
    pub references: Vec<ReferenceIssue>,
}

struct Reference<'a> {
    model_id: &'a str,
    kind: ReferenceKind,
    id: &'a str,
    index: usize,
    shared: &'a Path,
    target: &'a Path,
    hash: &'a str,
    attachment_root: Option<&'a Path>,
}

fn references(catalog: &Catalog) -> impl Iterator<Item = Reference<'_>> {
    let attachments = catalog
        .attachments
        .iter()
        .filter(|attachment| matches!(attachment.state.as_str(), "attached" | "applying"))
        .flat_map(|attachment| {
            attachment
                .entries
                .iter()
                .enumerate()
                .filter_map(move |(index, entry)| {
                    (entry.state != "planned").then_some(Reference {
                        model_id: &attachment.model_id,
                        kind: ReferenceKind::Attachment,
                        id: &attachment.id,
                        index,
                        shared: &entry.shared,
                        target: &entry.target,
                        hash: &entry.hash,
                        attachment_root: Some(&attachment.root),
                    })
                })
        });
    let migrations = catalog
        .jobs
        .iter()
        .filter(|job| {
            matches!(
                job.state.as_str(),
                "complete" | "awaiting_verification" | "finalizing"
            )
        })
        .flat_map(|job| {
            job.entries
                .iter()
                .enumerate()
                .filter_map(move |(index, entry)| {
                    (entry.state == "linked").then_some(Reference {
                        model_id: &job.model.id,
                        kind: ReferenceKind::Migration,
                        id: &job.id,
                        index,
                        shared: &entry.destination,
                        target: &entry.source,
                        hash: &entry.hash,
                        attachment_root: None,
                    })
                })
        });
    attachments.chain(migrations)
}

/// Confirm that the destination is still inside its recorded folder. A missing
/// nested attachment directory may be recreated, but never the recorded root.
fn reference_parent<'a>(reference: &Reference<'a>, library: &Path) -> Result<(&'a Path, &'a Path)> {
    let parent = reference
        .target
        .parent()
        .ok_or("Missing app reference parent")?;
    let root = reference.attachment_root.unwrap_or(parent);
    let relative = parent.strip_prefix(root)?;
    if root.starts_with(library)
        || root_existing(root)? != root
        || !safe_relative(reference.target.strip_prefix(root)?)
    {
        return fail("The app reference folder moved or changed");
    }
    for directory in parent.ancestors().take_while(|path| *path != root) {
        match fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.is_dir() && directory.canonicalize()? == directory => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            _ => return fail("The app reference folder moved or changed"),
        }
    }
    Ok((root, relative))
}

fn reference_problem(reference: &Reference<'_>, library: &Path) -> Option<ReferenceProblem> {
    if reference_parent(reference, library).is_err() {
        return Some(ReferenceProblem::FolderUnavailable);
    }
    match fs::symlink_metadata(reference.target) {
        Ok(_) if same_file::is_same_file(reference.shared, reference.target).unwrap_or(false) => {
            None
        }
        Ok(metadata)
            if metadata.file_type().is_symlink()
                && fs::read_link(reference.target)
                    .is_ok_and(|target| target == reference.shared) =>
        {
            Some(ReferenceProblem::SharedPayloadUnavailable)
        }
        Ok(_) => Some(ReferenceProblem::Occupied),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some(ReferenceProblem::Missing)
        }
        Err(_) => Some(ReferenceProblem::Inaccessible),
    }
}

fn conflicting_claims<'a>(reference: &Reference<'a>, claims: &[Reference<'a>]) -> bool {
    claims
        .iter()
        .any(|other| other.target == reference.target && other.hash != reference.hash)
}

fn pending_paths(catalog: &Catalog) -> BTreeSet<&Path> {
    catalog
        .jobs
        .iter()
        .filter(|job| {
            matches!(
                job.state.as_str(),
                "applying" | "rolling_back" | "undoing_complete"
            )
        })
        .flat_map(|job| job.entries.iter().map(|entry| entry.source.as_path()))
        .collect()
}

fn verified_payload(path: &Path, hash: &str, library: &Path) -> bool {
    path_inside(path, library).is_ok() && verified(path, hash)
}

fn model_health(
    library: &Path,
    model: &Bundle,
    claims: &[Reference<'_>],
    pending: &BTreeSet<&Path>,
) -> Health {
    let mut checked = BTreeMap::new();
    let mut payload_ok = |path: &Path, hash: &str| {
        *checked
            .entry((path.to_owned(), hash.to_owned()))
            .or_insert_with(|| verified_payload(path, hash, library))
    };
    let payload_issues: Vec<_> = model
        .files
        .iter()
        .filter_map(|file| {
            let path = model.root.join(&file.path);
            (!payload_ok(&path, &file.hash)).then_some(path)
        })
        .collect();
    let mut reported = BTreeSet::new();
    let mut broken = Vec::new();
    for reference in claims
        .iter()
        .filter(|reference| reference.model_id == model.id)
    {
        let Some(mut problem) = reference_problem(reference, library) else {
            continue;
        };
        if !reported.insert(reference.target) {
            continue;
        }
        if problem == ReferenceProblem::Missing {
            if pending.contains(reference.target) {
                problem = ReferenceProblem::MigrationPending;
            } else if conflicting_claims(reference, claims) {
                problem = ReferenceProblem::Ambiguous;
            } else if !payload_ok(reference.shared, reference.hash) {
                problem = ReferenceProblem::SharedPayloadUnavailable;
            }
        }
        broken.push(ReferenceIssue {
            kind: reference.kind,
            path: reference.target.to_owned(),
            problem,
            repair: (problem == ReferenceProblem::Missing).then(|| ReferenceRepair {
                kind: reference.kind,
                id: reference.id.to_owned(),
                index: reference.index,
            }),
        });
    }
    broken.sort_by(|a, b| a.path.cmp(&b.path));
    Health {
        model_id: model.id.clone(),
        name: model.name.clone(),
        healthy: payload_issues.is_empty() && broken.is_empty(),
        payload_issues,
        references: broken,
    }
}

pub fn inspect_health(library: &Path) -> Result<Vec<Health>> {
    let root = root_existing(library)?;
    let catalog = catalog(&root)?;
    let claims: Vec<_> = references(&catalog).collect();
    let pending = pending_paths(&catalog);
    Ok(catalog
        .models
        .iter()
        .map(|model| model_health(&root, model, &claims, &pending))
        .collect())
}

pub fn inspect_model_health(library: &Path, model_id: &str) -> Result<Health> {
    let root = root_existing(library)?;
    let catalog = catalog(&root)?;
    let model = catalog
        .models
        .iter()
        .find(|model| model.id == model_id)
        .ok_or("Model not found")?;
    let claims: Vec<_> = references(&catalog).collect();
    Ok(model_health(
        &root,
        model,
        &claims,
        &pending_paths(&catalog),
    ))
}

pub fn repair_reference(library: &Path, repair: &ReferenceRepair) -> Result<Health> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let catalog = catalog(&root)?;
    let claims: Vec<_> = references(&catalog).collect();
    let pending = pending_paths(&catalog);
    let reference = claims
        .iter()
        .find(|reference| {
            reference.kind == repair.kind
                && reference.id == repair.id
                && reference.index == repair.index
        })
        .ok_or("This app reference is no longer managed")?;
    let model = catalog
        .models
        .iter()
        .find(|model| model.id == reference.model_id)
        .ok_or("Model not found")?;
    match reference_problem(reference, &root) {
        None => return Ok(model_health(&root, model, &claims, &pending)),
        Some(ReferenceProblem::Missing) => {}
        Some(ReferenceProblem::Occupied) => {
            return fail("An existing file or link occupies this path")
        }
        Some(ReferenceProblem::SharedPayloadUnavailable) => {
            return fail("Restore the verified library file before repairing this reference");
        }
        Some(_) => return fail("The recorded app folder is unavailable or has changed"),
    }
    if pending.contains(reference.target) {
        return fail("Finish the migration or undo for this app path before repairing it");
    }
    if conflicting_claims(reference, &claims) {
        return fail("More than one model claims this app path");
    }
    if !verified_payload(reference.shared, reference.hash, &root) {
        return fail("Restore the verified library file before repairing this reference");
    }
    let (target_root, relative_parent) = reference_parent(reference, &root)?;
    if !relative_parent.as_os_str().is_empty() {
        safe_store_dir(target_root, relative_parent)?;
    }
    let state = match reference.kind {
        ReferenceKind::Attachment => make_reference(reference.shared, reference.target)?,
        ReferenceKind::Migration => {
            fs::hard_link(reference.shared, reference.target)?;
            "hard_link"
        }
    };
    if !same_file::is_same_file(reference.shared, reference.target)? {
        return fail("Repaired reference failed verification");
    }
    if matches!(reference.kind, ReferenceKind::Attachment) {
        let connection = db(&root)?;
        let mut attachment = attachment_by_id(&connection, reference.id)?;
        let entry = &mut attachment.entries[reference.index];
        entry.state = state.into();
        entry.owned = true;
        store_attachment(&connection, &attachment)?;
    }
    Ok(model_health(&root, model, &claims, &pending))
}
