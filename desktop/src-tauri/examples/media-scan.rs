//! Read-only host acceptance scan. Writes its JSON report only to stdout.
use serde_json::json;
use std::{collections::BTreeSet, path::PathBuf};

fn main() {
    let _progress = uma_core::progress::observe(|event| {
        if event
            .completed
            .zip(event.total)
            .is_some_and(|(n, total)| n == total)
        {
            eprintln!("{}", event.label);
        }
    });
    let apps = uma_core::optimization::discovery::discover();
    let explicit: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let roots: BTreeSet<PathBuf> = if explicit.is_empty() {
        apps.iter()
            .filter(|app| {
                uma_core::media::apps::profiles()
                    .iter()
                    .any(|p| p.id == app.id)
            })
            .flat_map(|app| &app.folders)
            .filter(|f| f.exists)
            .map(|f| f.path.clone())
            .collect()
    } else {
        explicit.into_iter().collect()
    };
    let mut scans = Vec::new();
    for root in roots {
        eprintln!("Scanning {}", root.display());
        let result = match uma_core::scan(&root) {
            Ok(scan) => json!({"root": root, "scan": scan}),
            Err(error) => json!({"root": root, "error": error.to_string()}),
        };
        scans.push(result);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"apps":apps,"scans":scans})).unwrap()
    );
}
