//! Local hardware detection and conservative, file-size-based inference memory estimates.
use crate::download::RemoteFile;
use serde::Serialize;
use std::path::Path;

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Gpu {
    pub name: String,
    pub dedicated_vram_bytes: Option<u64>,
    pub shared_memory_bytes: Option<u64>,
    pub unified: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Hardware {
    pub ram_bytes: Option<u64>,
    pub gpus: Vec<Gpu>,
}

#[cfg(target_os = "macos")]
pub fn detect() -> Hardware {
    use serde_json::Value;
    use std::process::Command;

    let mut bytes = 0u64;
    let mut size = std::mem::size_of::<u64>();
    let result = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut bytes as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    let ram_bytes =
        (result == 0 && size == std::mem::size_of::<u64>() && bytes > 0).then_some(bytes);

    // The display profile includes dedicated VRAM for discrete GPUs and identifies
    // Apple Silicon's shared memory architecture. Select only the memory fields.
    let profile = Command::new("/usr/sbin/system_profiler")
        .args(["SPHardwareDataType", "SPDisplaysDataType", "-json"])
        .env("LC_ALL", "C")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok())
        .unwrap_or_default();
    let hardware = &profile["SPHardwareDataType"][0];
    let ram_bytes = ram_bytes.or_else(|| {
        hardware["physical_memory"]
            .as_str()
            .and_then(profile_memory)
    });
    let apple_silicon = hardware["chip_type"]
        .as_str()
        .is_some_and(|chip| chip.starts_with("Apple "));
    let gpus = profile["SPDisplaysDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|gpu| {
            let name = gpu["sppci_model"]
                .as_str()
                .or_else(|| gpu["_name"].as_str())
                .unwrap_or("Graphics adapter")
                .to_owned();
            let unified = apple_silicon
                && (gpu["spdisplays_vendor"].as_str() == Some("sppci_vendor_Apple")
                    || name.starts_with("Apple "));
            Gpu {
                name,
                dedicated_vram_bytes: if unified {
                    None
                } else {
                    gpu["spdisplays_vram"].as_str().and_then(profile_memory)
                },
                shared_memory_bytes: if unified {
                    ram_bytes
                } else {
                    gpu["spdisplays_vram_shared"]
                        .as_str()
                        .and_then(profile_memory)
                },
                unified,
            }
        })
        .collect();
    Hardware { ram_bytes, gpus }
}

#[cfg(any(target_os = "macos", test))]
fn profile_memory(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next()?.to_ascii_uppercase();
    let multiplier = match unit.as_str() {
        "MB" | "MIB" => 1024.0 * 1024.0,
        "GB" | "GIB" => GIB as f64,
        "TB" | "TIB" => GIB as f64 * 1024.0,
        _ => return None,
    };
    let bytes = number * multiplier;
    (bytes.is_finite() && bytes > 0.0 && bytes < u64::MAX as f64).then_some(bytes as u64)
}

#[cfg(windows)]
pub fn detect() -> Hardware {
    use windows::Win32::{
        Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE},
        System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    };
    let mut memory = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ram_bytes = unsafe { GlobalMemoryStatusEx(&mut memory) }
        .ok()
        .and_then(|_| (memory.ullTotalPhys > 0).then_some(memory.ullTotalPhys));
    let mut gpus = Vec::new();
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        let mut index = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
            index += 1;
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let length = desc
                .Description
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(desc.Description.len());
            gpus.push(Gpu {
                name: String::from_utf16_lossy(&desc.Description[..length]),
                dedicated_vram_bytes: Some(desc.DedicatedVideoMemory as u64),
                shared_memory_bytes: Some(desc.SharedSystemMemory as u64),
                unified: false,
            });
        }
    }
    Hardware { ram_bytes, gpus }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn detect() -> Hardware {
    Hardware::default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Comfortable,
    Tight,
    Unlikely,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryFit {
    pub budget_bytes: Option<u64>,
    pub status: Fit,
}

#[derive(Debug, Serialize)]
pub struct MemoryPreview {
    pub hardware: Hardware,
    pub known_weight_bytes: u64,
    pub complete_weight_sizes: bool,
    pub minimum_bytes: Option<u64>,
    pub comfortable_bytes: Option<u64>,
    pub cpu: MemoryFit,
    pub gpus: Vec<MemoryFit>,
}

fn system_budget(total: u64) -> u64 {
    total.saturating_sub((total / 4).max(4 * GIB))
}

fn fit(budget: Option<u64>, minimum: Option<u64>, comfortable: Option<u64>) -> MemoryFit {
    let status = match (budget, minimum, comfortable) {
        (Some(budget), Some(_), Some(comfortable)) if budget >= comfortable => Fit::Comfortable,
        (Some(budget), Some(minimum), Some(_)) if budget >= minimum => Fit::Tight,
        (Some(_), Some(_), Some(_)) => Fit::Unlikely,
        _ => Fit::Unknown,
    };
    MemoryFit {
        budget_bytes: budget,
        status,
    }
}

pub fn estimate(hardware: Hardware, files: &[RemoteFile]) -> MemoryPreview {
    let weights: Vec<_> = files
        .iter()
        .filter(|file| {
            Path::new(&file.name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("gguf")
                        || extension.eq_ignore_ascii_case("safetensors")
                })
        })
        .collect();
    let known_weight_bytes = weights
        .iter()
        .filter_map(|file| file.bytes)
        .fold(0u64, u64::saturating_add);
    let complete_weight_sizes = !weights.is_empty()
        && weights
            .iter()
            .all(|file| file.bytes.is_some_and(|bytes| bytes > 0));
    // The estimate assumes weights stay in their downloaded precision and reserves
    // extra memory for runtime buffers and a short, single-user context.
    let minimum_bytes = complete_weight_sizes.then(|| {
        known_weight_bytes
            .saturating_add(known_weight_bytes / 10)
            .saturating_add(GIB)
    });
    let comfortable_bytes = complete_weight_sizes.then(|| {
        known_weight_bytes
            .saturating_add(known_weight_bytes / 4)
            .saturating_add(2 * GIB)
    });
    let ram_budget = hardware.ram_bytes.map(system_budget);
    let cpu = fit(ram_budget, minimum_bytes, comfortable_bytes);
    let gpus = hardware
        .gpus
        .iter()
        .map(|gpu| {
            let budget = if gpu.unified {
                ram_budget
            } else {
                // Do not add shared system memory or combine independent graphics cards.
                gpu.dedicated_vram_bytes
                    .filter(|bytes| *bytes > 0)
                    .map(|bytes| bytes - bytes / 5)
            };
            fit(budget, minimum_bytes, comfortable_bytes)
        })
        .collect();
    MemoryPreview {
        hardware,
        known_weight_bytes,
        complete_weight_sizes,
        minimum_bytes,
        comfortable_bytes,
        cpu,
        gpus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: Option<u64>) -> RemoteFile {
        RemoteFile {
            name: name.into(),
            bytes,
            sha256: None,
        }
    }

    #[test]
    fn estimate_weights_across_shards_and_separate_memory_pools() {
        let hardware = Hardware {
            ram_bytes: Some(16 * GIB),
            gpus: vec![
                Gpu {
                    name: "Discrete".into(),
                    dedicated_vram_bytes: Some(12 * GIB),
                    shared_memory_bytes: Some(8 * GIB),
                    unified: false,
                },
                Gpu {
                    name: "Unified".into(),
                    dedicated_vram_bytes: None,
                    shared_memory_bytes: Some(16 * GIB),
                    unified: true,
                },
            ],
        };
        let files = [
            file("part-1.gguf", Some(4 * GIB)),
            file("part-2.gguf", Some(4 * GIB)),
            file("config.json", None),
        ];
        let result = estimate(hardware, &files);
        assert_eq!(result.known_weight_bytes, 8 * GIB);
        assert_eq!(result.comfortable_bytes, Some(12 * GIB));
        assert_eq!(result.cpu.status, Fit::Comfortable);
        assert_eq!(result.gpus[0].status, Fit::Unlikely);
        assert_eq!(result.gpus[1].status, Fit::Comfortable);
        assert_eq!(result.cpu.budget_bytes, result.gpus[1].budget_bytes);
    }

    #[test]
    fn estimate_handles_tight_fit_large_models_and_unknown_sizes() {
        let hardware = Hardware {
            ram_bytes: Some(16 * GIB),
            gpus: vec![],
        };
        let tight = estimate(
            hardware.clone(),
            &[file("model.safetensors", Some(9 * GIB))],
        );
        assert_eq!(tight.cpu.status, Fit::Tight);
        let large = estimate(hardware.clone(), &[file("model.gguf", Some(32 * GIB))]);
        assert_eq!(large.cpu.status, Fit::Unlikely);
        let unknown = estimate(hardware, &[file("model.gguf", None)]);
        assert_eq!(unknown.cpu.status, Fit::Unknown);
        assert_eq!(unknown.minimum_bytes, None);
        assert_eq!(
            estimate(Hardware::default(), &[file("model.gguf", Some(GIB))])
                .cpu
                .status,
            Fit::Unknown
        );
        assert_eq!(profile_memory("128 GB"), Some(128 * GIB));
        assert_eq!(profile_memory("1536 MB"), Some(1536 * 1024 * 1024));
    }
}
