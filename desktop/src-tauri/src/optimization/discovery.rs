use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub evidence: Vec<String>,
    pub executable: Option<PathBuf>,
    pub folders: Vec<Folder>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub path: PathBuf,
    pub app: String,
    pub exists: bool,
    pub source: String,
}

pub fn discover() -> Vec<App> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    discover_at(&home)
}

/// Folder evidence deliberately does not imply an installed application.
pub fn discover_at(home: &Path) -> Vec<App> {
    let hf = unsloth::huggingface_root(home);
    let mut specs = vec![
        (
            "lmstudio",
            "LM Studio",
            vec![
                home.join(".lmstudio/models"),
                home.join(".cache/lm-studio/models"),
            ],
            vec!["lms"],
        ),
        (
            "ollama",
            "Ollama",
            vec![std::env::var_os("OLLAMA_MODELS")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".ollama/models"))],
            vec!["ollama"],
        ),
        (
            "unsloth",
            "Unsloth",
            vec![hf.clone(), home.join("unsloth"), home.join(".unsloth")],
            vec!["unsloth"],
        ),
        (
            "huggingface",
            "Hugging Face cache",
            vec![hf],
            vec!["hf", "huggingface-cli"],
        ),
    ];
    if let Some(path) = std::env::var_os("LMSTUDIO_MODELS") {
        specs[0].2.insert(0, PathBuf::from(path));
    }
    // Read only documented-purpose fields; a parse error leaves known paths available.
    for path in [
        home.join(".lmstudio/settings.json"),
        home.join(".cache/lm-studio/settings.json"),
    ] {
        if let Ok(value) = fs::read(path)
            .and_then(|data| serde_json::from_slice::<Value>(&data).map_err(std::io::Error::other))
        {
            for key in [
                "modelsDirectory",
                "modelsDirectoryPath",
                "modelDirectory",
                "modelsPath",
            ] {
                if let Some(folder) = value
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|p| Path::new(p).is_absolute())
                {
                    specs[0].2.insert(0, PathBuf::from(folder));
                }
            }
        }
    }
    let mut result: Vec<App> = specs
        .into_iter()
        .map(|(id, name, roots, executables)| {
            let executable = crate::benchmark::find_executable(&executables);
            let mut evidence = executable
                .iter()
                .map(|p| format!("Executable: {}", p.display()))
                .collect::<Vec<_>>();
            let app_names = match id {
                "lmstudio" => vec!["LM Studio"],
                "ollama" => vec!["Ollama"],
                "unsloth" => vec!["Unsloth"],
                _ => vec![],
            };
            for app_name in app_names {
                for app_root in [PathBuf::from("/Applications"), home.join("Applications")] {
                    let path = app_root.join(format!("{app_name}.app"));
                    if path.is_dir() {
                        evidence.push(format!("Application: {}", path.display()));
                    }
                }
                #[cfg(windows)]
                for env in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"] {
                    if let Some(root) = std::env::var_os(env) {
                        for path in [
                            PathBuf::from(&root)
                                .join("Programs")
                                .join(app_name)
                                .join(format!("{app_name}.exe")),
                            PathBuf::from(root)
                                .join(app_name)
                                .join(format!("{app_name}.exe")),
                        ] {
                            if path.is_file() {
                                evidence.push(format!("Application: {}", path.display()));
                            }
                        }
                    }
                }
            }
            let mut seen = BTreeSet::new();
            let folders = roots
                .into_iter()
                .filter(|p| seen.insert(p.clone()))
                .map(|path| Folder {
                    exists: path.is_dir(),
                    path,
                    app: name.into(),
                    source:
                        "App setting, environment, or known default; custom folders can be added"
                            .into(),
                })
                .collect();
            App {
                id: id.into(),
                name: name.into(),
                installed: !evidence.is_empty(),
                evidence,
                executable,
                folders,
            }
        })
        .collect();
    for app in crate::media::apps::discovered(home) {
        if let Some(existing) = result.iter_mut().find(|existing| existing.id == app.id) {
            existing.installed |= app.installed;
            for evidence in app.evidence {
                if !existing.evidence.contains(&evidence) {
                    existing.evidence.push(evidence);
                }
            }
            for folder in app.folders {
                if !existing.folders.iter().any(|f| f.path == folder.path) {
                    existing.folders.push(folder);
                }
            }
        } else {
            result.push(app);
        }
    }
    result
}
