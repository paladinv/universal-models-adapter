use super::*;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanFolder {
    pub path: PathBuf,
    pub app: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCopy {
    pub model: Bundle,
    pub apps: Vec<String>,
    pub on_library_volume: bool,
}

#[derive(Debug, Serialize)]
pub struct DuplicateGroup {
    pub copies: Vec<ModelCopy>,
    pub already_in_library: bool,
    pub estimated_recovery: u64,
}

#[derive(Debug, Serialize)]
pub struct DuplicateScan {
    pub groups: Vec<DuplicateGroup>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verification {
    pub app: String,
    pub paths: BTreeSet<PathBuf>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Allocation {
    pub staged_bytes: u64,
    pub released_bytes: u64,
    pub unavailable: bool,
    pub staging_entry: Option<usize>,
    pub pending_removal: Option<(usize, u64)>,
}

#[cfg(unix)]
pub(super) fn file_allocation(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).ok()?;
    meta.is_file().then(|| (meta.blocks() * 512, meta.nlink()))
}

#[cfg(unix)]
pub(super) fn same_volume(path: &Path, library: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::metadata(path)?.dev() == fs::metadata(library)?.dev())
}

pub(super) fn estimate_release(paths: &BTreeSet<PathBuf>) -> u64 {
    let mut allocations = HashMap::new();
    for path in paths {
        if let (Some((bytes, links)), Ok(handle)) =
            (file_allocation(path), same_file::Handle::from_path(path))
        {
            allocations.entry(handle).or_insert((bytes, links, 0)).2 += 1;
        }
    }
    allocations
        .into_values()
        .filter(|(_, links, selected)| links == selected)
        .map(|(bytes, _, _)| bytes)
        .sum()
}

#[cfg(windows)]
mod windows_storage {
    use super::*;
    use std::{
        ffi::c_void,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };

    #[repr(C)]
    #[derive(Default)]
    struct FileStandardInfo {
        allocation_size: i64,
        end_of_file: i64,
        number_of_links: u32,
        delete_pending: u8,
        directory: u8,
    }

    #[repr(C)]
    #[derive(Default)]
    struct FileInformation {
        attributes: u32,
        timestamps: [u32; 6],
        volume_serial: u32,
        file_size: [u32; 2],
        links: u32,
        file_index: [u32; 2],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: *mut c_void,
            class: i32,
            info: *mut c_void,
            size: u32,
        ) -> i32;
        fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInformation) -> i32;
    }

    pub(super) fn file_allocation(path: &Path) -> Option<(u64, u64)> {
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let file = File::open(path).ok()?;
        let mut info = FileStandardInfo::default();
        let success = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                1,
                (&mut info as *mut FileStandardInfo).cast(),
                std::mem::size_of::<FileStandardInfo>() as u32,
            )
        };
        (success != 0).then(|| {
            (
                info.allocation_size.max(0) as u64,
                info.number_of_links.into(),
            )
        })
    }

    pub(super) fn volume_serial(path: &Path) -> Result<u32> {
        // FILE_FLAG_BACKUP_SEMANTICS permits a handle to the library directory.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(0x02000000)
            .open(path)?;
        let mut info = FileInformation::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(info.volume_serial)
    }
}

#[cfg(windows)]
pub(super) fn file_allocation(path: &Path) -> Option<(u64, u64)> {
    windows_storage::file_allocation(path)
}

#[cfg(windows)]
pub(super) fn same_volume(path: &Path, library: &Path) -> Result<bool> {
    Ok(windows_storage::volume_serial(path)? == windows_storage::volume_serial(library)?)
}

fn content_key(model: &Bundle) -> Vec<&str> {
    if model.format == Format::Gguf || model.media.is_some() {
        let mut hashes: Vec<_> = model.files.iter().map(|file| file.hash.as_str()).collect();
        hashes.sort_unstable();
        hashes
    } else {
        vec![&model.id]
    }
}

fn sources(model: &Bundle) -> impl Iterator<Item = PathBuf> + '_ {
    model.files.iter().map(|file| model.root.join(&file.path))
}

fn copy_is_local(model: &Bundle, library: &Path) -> Result<bool> {
    let boundary = model.source_boundary.as_deref().unwrap_or(&model.root);
    for path in sources(model) {
        let resolved = path_inside(&path, boundary)?;
        if resolved.starts_with(library) || !same_volume(&resolved, library)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn find_duplicates(library: &Path, folders: &[ScanFolder]) -> Result<DuplicateScan> {
    let root = root_existing(library)?;
    let mut scan_folders = BTreeMap::<PathBuf, BTreeSet<String>>::new();
    let mut warnings = Vec::new();
    for folder in folders {
        match root_existing(&folder.path) {
            Ok(path) if !path.starts_with(&root) => {
                scan_folders
                    .entry(path)
                    .or_default()
                    .insert(folder.app.clone());
            }
            Ok(path) => warnings.push(format!("Skipped library folder {}", path.display())),
            Err(error) => warnings.push(format!("{}: {error}", folder.path.display())),
        }
    }
    let mut by_content = BTreeMap::<Vec<String>, Vec<ModelCopy>>::new();
    for (folder, apps) in scan_folders {
        let results = scan_excluding(&folder, Some(&root))?;
        warnings.extend(results.warnings);
        for model in results.models {
            let key = content_key(&model).into_iter().map(str::to_owned).collect();
            let copies = by_content.entry(key).or_default();
            if let Some(copy) = copies
                .iter_mut()
                .find(|copy| copy.model.id == model.id && copy.model.root == model.root)
            {
                copy.apps.extend(apps.iter().cloned());
                copy.apps.sort();
                copy.apps.dedup();
                continue;
            }
            let on_library_volume = copy_is_local(&model, &root).unwrap_or(false);
            copies.push(ModelCopy {
                model,
                apps: apps.iter().cloned().collect(),
                on_library_volume,
            });
        }
    }
    let mut groups = Vec::new();
    for copies in by_content.into_values() {
        let objects = root.join("objects");
        let mut new_objects = BTreeMap::new();
        for file in &copies[0].model.files {
            if !objects.join(&file.hash).is_file() {
                new_objects.insert(&file.hash, file.bytes);
            }
        }
        let already_in_library = new_objects.is_empty();
        let mut distinct_sources = HashSet::new();
        let mut reclaimable_paths = BTreeSet::new();
        for copy in &copies {
            for (path, file) in sources(&copy.model).zip(&copy.model.files) {
                let object = objects.join(&file.hash);
                if same_file::is_same_file(&path, &object).unwrap_or(false) {
                    continue;
                }
                if let Ok(handle) = same_file::Handle::from_path(&path) {
                    distinct_sources.insert((file.hash.as_str(), handle));
                }
                if copy.on_library_volume {
                    reclaimable_paths.insert(path.canonicalize().unwrap_or(path));
                }
            }
        }
        // The same path may appear through overlapping scans or cache snapshots.
        // An independent duplicate requires distinct backing files for the same payload.
        let mut seen_hashes = BTreeSet::new();
        let independent_duplicates = distinct_sources
            .iter()
            .any(|(hash, _)| !seen_hashes.insert(*hash));
        if !(copies.len() > 1 && independent_duplicates
            || already_in_library && !distinct_sources.is_empty())
        {
            continue;
        }
        let estimated_recovery =
            estimate_release(&reclaimable_paths).saturating_sub(new_objects.values().sum());
        groups.push(DuplicateGroup {
            copies,
            already_in_library,
            estimated_recovery,
        });
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.estimated_recovery));
    warnings.sort();
    warnings.dedup();
    Ok(DuplicateScan { groups, warnings })
}

pub fn preview_copies(library: &Path, mut copies: Vec<ModelCopy>) -> Result<Migration> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    for copy in &mut copies {
        copy.model = recheck_model(&root, &copy.model)?;
        if copy.apps.is_empty() || copy.apps.iter().any(|app| app.trim().is_empty()) {
            return fail("Identify the application or runtime for each model location");
        }
    }
    let actual = copies
        .first()
        .ok_or("Select at least one model location")?
        .model
        .clone();
    if copies.iter().any(|copy| {
        copy.model.format != actual.format || content_key(&copy.model) != content_key(&actual)
    }) {
        return fail("Selected model copies no longer have identical contents");
    }
    plan_migration(&root, actual, copies)
}

pub fn record_verification(library: &Path, id: &str, confirmed: &[usize]) -> Result<Migration> {
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let connection = db(&root)?;
    let mut job = job_by_id(&connection, id)?;
    if job.state != "awaiting_verification"
        || job.verification.is_empty()
        || confirmed
            .iter()
            .any(|index| *index >= job.verification.len())
    {
        return fail("This migration is not ready for application verification");
    }
    for (index, check) in job.verification.iter_mut().enumerate() {
        check.confirmed = confirmed.contains(&index);
    }
    save_job(&connection, &job)?;
    Ok(job)
}

pub(super) fn backup_bytes(jobs: &[Migration]) -> u64 {
    let mut seen = HashSet::new();
    jobs.iter()
        .filter(|job| {
            matches!(
                job.state.as_str(),
                "applying" | "awaiting_verification" | "finalizing" | "rolling_back"
            )
        })
        .flat_map(|job| &job.entries)
        .filter_map(|entry| {
            let (bytes, _) = file_allocation(&entry.backup)?;
            let handle = same_file::Handle::from_path(&entry.backup).ok()?;
            seen.insert(handle).then_some(bytes)
        })
        .sum()
}
