//! Isolated local inference benchmarks with engine timings and OS memory measurements.
use crate::{db, hardware, lock_library, path_inside, root_existing, Bundle, Format, Result};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod memory;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Runtime {
    LlamaCpp,
    Mlx,
    Transformers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Cpu,
    Gpu,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BenchmarkRequest {
    pub model: Bundle,
    pub executable: PathBuf,
    pub runtime: Runtime,
    pub mode: Mode,
    pub tokens: u32,
}

#[derive(Debug, Serialize)]
pub struct RuntimePaths {
    pub llama_cpp: Option<PathBuf>,
    pub python: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct Timings {
    load_ms: f64,
    tokens_per_second: f64,
    generated_tokens: u32,
    throughput_kind: String,
    gpu_peak_bytes: Option<u64>,
    gpu_peak_source: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Benchmark {
    pub id: String,
    pub model_id: String,
    pub model_name: String,
    pub runtime: Runtime,
    pub executable: PathBuf,
    pub mode: Mode,
    pub requested_tokens: u32,
    pub generated_tokens: u32,
    pub load_ms: f64,
    pub tokens_per_second: f64,
    pub throughput_kind: String,
    pub peak_ram_bytes: Option<u64>,
    #[serde(default)]
    pub unified_memory: bool,
    pub peak_unified_bytes: Option<u64>,
    pub peak_vram_bytes: Option<u64>,
    pub gpu_peak_bytes: Option<u64>,
    pub gpu_peak_source: Option<String>,
    pub elapsed_ms: f64,
    pub timestamp: u64,
}

const PROMPT: &str = "Once upon a time, a rabbit";
const DEADLINE: Duration = Duration::from_secs(15 * 60);

pub(crate) fn find_executable(names: &[&str]) -> Option<PathBuf> {
    let mut directories: Vec<_> = std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    directories.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        directories.push(PathBuf::from(home).join(".local").join("bin"));
    }
    directories
        .iter()
        .flat_map(|directory| {
            names.iter().map(move |name| {
                directory.join(if cfg!(windows) {
                    format!("{name}.exe")
                } else {
                    name.to_string()
                })
            })
        })
        .find(|path| path.is_file())
}

pub fn runtime_paths() -> RuntimePaths {
    RuntimePaths {
        llama_cpp: find_executable(&["llama-completion"]),
        python: find_executable(&["python3", "python"]),
    }
}

pub(crate) fn model_path(model: &Bundle, runtime: Runtime) -> Result<PathBuf> {
    if crate::media::is_media(model) {
        return Err("Use Media models for media generation and benchmarks".into());
    }
    let expected = match runtime {
        Runtime::LlamaCpp => Format::Gguf,
        Runtime::Mlx => Format::Mlx,
        Runtime::Transformers => Format::SafeTensors,
    };
    if model.format != expected || model.files.is_empty() {
        return Err("The selected runtime does not match this model format".into());
    }
    let root = root_existing(&model.root)?;
    let boundary = model
        .source_boundary
        .as_deref()
        .unwrap_or(&root)
        .canonicalize()?;
    if !root.starts_with(&boundary) {
        return Err("Model folder is outside its recorded boundary".into());
    }
    for file in &model.files {
        if !crate::safe_relative(&file.path) {
            return Err("Unsafe model file path".into());
        }
        let path = root.join(&file.path);
        let resolved = path_inside(&path, &boundary)?;
        if !resolved.is_file() || fs::metadata(&resolved)?.len() != file.bytes {
            return Err(format!("Missing or changed model file: {}", path.display()).into());
        }
    }
    if runtime == Runtime::LlamaCpp {
        let weights = model
            .files
            .iter()
            .find(|file| {
                let name = file.path.to_string_lossy();
                !name.to_ascii_lowercase().contains("mmproj")
                    && crate::split_parts(&name).is_none_or(|(_, index, _)| index == 1)
            })
            .ok_or("No primary GGUF weight or first shard found")?;
        Ok(root.join(&weights.path))
    } else {
        Ok(root)
    }
}

pub(crate) fn local_runtime_command(executable: &Path, path: &Path) -> Result<Command> {
    let canonical = executable.canonicalize()?;
    if !canonical.is_file() {
        return Err("Select an installed runtime executable".into());
    }
    let executable_path = if executable.is_absolute() {
        executable.to_owned()
    } else {
        std::env::current_dir()?.join(executable)
    };
    let mut command = Command::new(executable_path);
    // Keep the selected virtual-environment Python path; canonicalizing a venv
    // symlink as the executable could launch the base interpreter instead.
    command
        .current_dir(path.parent().unwrap_or(path))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLAMA_ARG_") || name == "HF_TOKEN" {
            command.env_remove(name);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(command)
}

fn command(request: &BenchmarkRequest, path: &Path) -> Result<Command> {
    let mut command = local_runtime_command(&request.executable, path)?;
    let tokens = request.tokens.to_string();
    if request.runtime == Runtime::LlamaCpp {
        command.arg("-m").arg(path).args([
            "-c",
            "512",
            "-n",
            &tokens,
            "--no-display-prompt",
            "--no-conversation",
            "--perf",
            "--no-warmup",
            "--ignore-eos",
            "--verbosity",
            "4",
            "--log-colors",
            "off",
            "--seed",
            "42",
            "--offline",
            "--fit",
            "off",
            "-p",
            PROMPT,
        ]);
        if request.mode == Mode::Cpu {
            command.args(["-ngl", "0", "--device", "none"]);
        } else {
            command.args(["-ngl", "99"]);
        }
    } else {
        let runtime = if request.runtime == Runtime::Mlx {
            "mlx"
        } else {
            "transformers"
        };
        command
            .args(["-I", "-c", include_str!("benchmark/worker.py"), runtime])
            .arg(path)
            .args([
                if request.mode == Mode::Gpu {
                    "gpu"
                } else {
                    "cpu"
                },
                &tokens,
                PROMPT,
            ]);
    }
    Ok(command)
}

pub(crate) fn read_tail(mut reader: impl Read) -> (Vec<u8>, bool) {
    const LIMIT: usize = 256 * 1024;
    let mut output = Vec::new();
    let mut offloaded = false;
    let mut buffer = [0; 8192];
    while let Ok(count) = reader.read(&mut buffer) {
        if count == 0 {
            break;
        }
        let recent = output.len().saturating_sub(256);
        output.extend_from_slice(&buffer[..count]);
        if !offloaded {
            offloaded = llama_gpu_offload(&String::from_utf8_lossy(&output[recent..]));
        }
        if output.len() > LIMIT {
            output.drain(..output.len() - LIMIT);
        }
    }
    (output, offloaded)
}

fn llama_gpu_offload(log: &str) -> bool {
    log.lines().any(|line| {
        let Some((_, value)) = line.split_once("offloaded ") else {
            return false;
        };
        let Some((count, _)) = value.split_once('/') else {
            return false;
        };
        value.contains("layers to GPU") && count.trim().parse::<u32>().is_ok_and(|count| count > 0)
    })
}

fn llama_timings(log: &str) -> Result<Timings> {
    let metric = |name: &str| {
        log.lines().rev().find_map(|line| {
            let (_, value) = line.rsplit_once(':')?;
            let (label, value) = value.trim().split_once('=')?;
            (label.trim() == name).then_some(value.trim())
        })
    };
    let load_ms = metric("load time")
        .and_then(|value| value.split_whitespace().next()?.parse().ok())
        .ok_or("No llama.cpp model-load timing was reported")?;
    let evaluation = metric("eval time").ok_or("No llama.cpp decode timing was reported")?;
    let generated_tokens = evaluation
        .split_once('/')
        .and_then(|(_, value)| value.split_whitespace().next()?.parse().ok())
        .ok_or("No llama.cpp decode token count was reported")?;
    let tokens_per_second = evaluation
        .split_once("tokens per second")
        .and_then(|(value, _)| value.split_whitespace().last()?.parse().ok())
        .ok_or("No llama.cpp tokens-per-second result was reported")?;
    Ok(Timings {
        load_ms,
        generated_tokens,
        tokens_per_second,
        throughput_kind: "decode".into(),
        gpu_peak_bytes: None,
        gpu_peak_source: None,
    })
}

#[cfg(unix)]
fn poll_child(child: &mut Child, peak_ram: &mut Option<u64>) -> Result<Option<ExitStatus>> {
    use std::os::unix::process::ExitStatusExt;
    let mut status = 0;
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::wait4(
            child.id() as libc::pid_t,
            &mut status,
            libc::WNOHANG,
            &mut usage,
        )
    };
    if result < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            return Ok(None);
        }
        return Err(error.into());
    }
    if result == 0 {
        return Ok(None);
    }
    if usage.ru_maxrss > 0 {
        let bytes = usage.ru_maxrss as u64;
        *peak_ram = Some(if cfg!(target_os = "macos") {
            bytes
        } else {
            bytes.saturating_mul(1024)
        });
    }
    Ok(Some(ExitStatus::from_raw(status)))
}

#[cfg(windows)]
fn poll_child(child: &mut Child, peak_ram: &mut Option<u64>) -> Result<Option<ExitStatus>> {
    if let Some(bytes) = memory::peak_working_set(child) {
        *peak_ram = Some(peak_ram.unwrap_or(0).max(bytes));
    }
    let status = child.try_wait()?;
    if status.is_some() {
        if let Some(bytes) = memory::peak_working_set(child) {
            *peak_ram = Some(peak_ram.unwrap_or(0).max(bytes));
        }
    }
    Ok(status)
}

pub fn history(library: &Path) -> Result<Vec<Benchmark>> {
    let root = root_existing(library)?;
    let connection = db(&root)?;
    let mut statement = connection.prepare("SELECT data FROM benchmarks ORDER BY rowid DESC")?;
    let results = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect();
    results
}

pub fn run(library: &Path, request: &BenchmarkRequest, cancel: &AtomicBool) -> Result<Benchmark> {
    if ![32, 64, 128, 256].contains(&request.tokens) {
        return Err("Select a supported benchmark token count".into());
    }
    if request.runtime == Runtime::Mlx && !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("MLX benchmarking requires Apple Silicon".into());
    }
    let root = root_existing(library)?;
    let _guard = lock_library(&root)?;
    let path = model_path(&request.model, request.runtime)?;
    let device = hardware::detect();
    let unified = device.gpus.iter().any(|gpu| gpu.unified);
    let mut command = command(request, &path)?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Benchmark cancelled".into());
    }
    let started = Instant::now();
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().ok_or("Missing benchmark output")?;
    let stderr = child.stderr.take().ok_or("Missing benchmark diagnostics")?;
    let output = thread::spawn(move || read_tail(stdout));
    let diagnostics = thread::spawn(move || read_tail(stderr));
    let mut peak_ram = None;
    let mut monitor = memory::Monitor::new(child.id(), request.mode == Mode::Gpu);
    let mut stopped = false;
    let status = loop {
        monitor.sample();
        match poll_child(&mut child, &mut peak_ram) {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        if !stopped && (cancel.load(Ordering::Relaxed) || started.elapsed() > DEADLINE) {
            stopped = true;
            let _ = child.kill();
        }
        thread::sleep(Duration::from_millis(50));
    };
    let (stdout, _) = output
        .join()
        .map_err(|_| "Benchmark output reader failed")?;
    let (stderr, gpu_offloaded) = diagnostics
        .join()
        .map_err(|_| "Benchmark diagnostics reader failed")?;
    if stopped {
        return Err(if cancel.load(Ordering::Relaxed) {
            "Benchmark cancelled"
        } else {
            "Benchmark timed out"
        }
        .into());
    }
    if !status.success() {
        let log = String::from_utf8_lossy(&stderr);
        let message = log
            .lines()
            .rev()
            .filter(|line| !line.trim().is_empty())
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(format!("Local inference failed ({status}): {message}").into());
    }
    let timing = if request.runtime == Runtime::LlamaCpp {
        let log = String::from_utf8_lossy(&stderr);
        if request.mode == Mode::Gpu && !gpu_offloaded {
            return Err("llama.cpp did not confirm GPU layer offload. Check that the selected runtime supports your GPU, or select CPU mode.".into());
        }
        llama_timings(&log)?
    } else {
        let stdout = String::from_utf8_lossy(&stdout);
        let json = stdout
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("UMA_BENCHMARK "))
            .ok_or("Runtime did not return benchmark metrics")?;
        serde_json::from_str(json)?
    };
    if !timing.load_ms.is_finite()
        || timing.load_ms < 0.0
        || !timing.tokens_per_second.is_finite()
        || timing.tokens_per_second <= 0.0
        || timing.generated_tokens == 0
    {
        return Err("Runtime returned invalid benchmark metrics".into());
    }
    let benchmark = Benchmark {
        id: uuid::Uuid::new_v4().to_string(),
        model_id: request.model.id.clone(),
        model_name: request.model.name.clone(),
        runtime: request.runtime,
        executable: request.executable.clone(),
        mode: request.mode,
        requested_tokens: request.tokens,
        generated_tokens: timing.generated_tokens,
        load_ms: timing.load_ms,
        tokens_per_second: timing.tokens_per_second,
        throughput_kind: timing.throughput_kind,
        peak_ram_bytes: peak_ram,
        unified_memory: unified,
        peak_unified_bytes: unified.then_some(monitor.peak_footprint).flatten(),
        peak_vram_bytes: if unified || request.mode == Mode::Cpu {
            None
        } else {
            monitor.peak_vram
        },
        gpu_peak_bytes: timing.gpu_peak_bytes,
        gpu_peak_source: timing.gpu_peak_source,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        timestamp: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
    };
    db(&root)?.execute(
        "INSERT INTO benchmarks(id,data) VALUES (?1,?2)",
        params![benchmark.id, serde_json::to_string(&benchmark)?],
    )?;
    Ok(benchmark)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_decode_metrics_instead_of_prompt_speed() {
        let parsed = llama_timings("0.0 I common_perf_print: load time = 120.25 ms\n0.0 I common_perf_print: prompt eval time = 2 ms / 8 tokens ( 4000 tokens per second)\n0.0 I common_perf_print: eval time = 200 ms / 31 runs ( 6.45 ms per token, 155.0 tokens per second)\n").unwrap();
        assert_eq!(parsed.load_ms, 120.25);
        assert_eq!(parsed.generated_tokens, 31);
        assert_eq!(parsed.tokens_per_second, 155.0);
        assert!(llama_gpu_offload(
            "load_tensors: offloaded 7/7 layers to GPU"
        ));
        assert!(!llama_gpu_offload(
            "load_tensors: offloaded 0/7 layers to GPU"
        ));
    }
}
