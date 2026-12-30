//! Local text conversations and incremental response delivery.
use crate::{
    benchmark::{self, Mode, Runtime},
    lock_library, root_existing, Bundle, Result,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(15 * 60);
const CONTEXT_LIMIT: usize = 128 * 1024;
const RESPONSE_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct RuntimePaths {
    pub llama_server: Option<PathBuf>,
    pub python: Option<PathBuf>,
}

pub fn runtime_paths(completion: Option<&Path>) -> RuntimePaths {
    let sibling = completion
        .and_then(Path::parent)
        .map(|directory| {
            directory.join(if cfg!(windows) {
                "llama-server.exe"
            } else {
                "llama-server"
            })
        })
        .filter(|path| path.is_file());
    RuntimePaths {
        llama_server: sibling.or_else(|| benchmark::find_executable(&["llama-server"])),
        python: benchmark::runtime_paths().python,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub model: Bundle,
    pub executable: PathBuf,
    pub runtime: Runtime,
    pub mode: Mode,
    pub max_tokens: u32,
    pub messages: Vec<Message>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Phase { message: String },
    Delta { text: String },
    Reasoning { text: String },
    Done,
}

#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub text: String,
    pub reasoning: String,
    pub stopped: bool,
}

fn validate(request: &Request) -> Result<()> {
    if !(1..=1024).contains(&request.max_tokens) {
        return Err("Choose an output limit from 1 to 1024 tokens".into());
    }
    if request.messages.is_empty() || request.messages.len() > 128 {
        return Err("Start a new chat or reduce conversation length".into());
    }
    let mut expected = Role::User;
    let mut bytes = 0;
    for message in &request.messages {
        if message.role != expected || message.content.trim().is_empty() {
            return Err("Conversation must contain alternating user and assistant messages".into());
        }
        expected = if expected == Role::User {
            Role::Assistant
        } else {
            Role::User
        };
        bytes += message.content.len();
        if bytes > CONTEXT_LIMIT {
            return Err("Conversation is too large. Start a new chat.".into());
        }
    }
    if expected != Role::Assistant {
        return Err("Enter a user prompt before generating a response".into());
    }
    if request.runtime == Runtime::Mlx && !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err("MLX playground requires Apple Silicon".into());
    }
    Ok(())
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

type Sink<'a> = dyn FnMut(Event) -> Result<()> + Send + 'a;

fn read_lines(
    reader: impl Read,
    stop: &AtomicBool,
    mut line: impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let mut reader = BufReader::new(reader);
    let mut buffer = String::new();
    while !stop.load(Ordering::Relaxed) {
        buffer.clear();
        // Read one complete UTF-8 line. Limit individual records independently
        // from the total streamed response.
        if reader
            .by_ref()
            .take((RESPONSE_LIMIT + 1) as u64)
            .read_line(&mut buffer)?
            == 0
        {
            break;
        }
        if buffer.len() > RESPONSE_LIMIT {
            return Err("Local runtime returned an oversized streaming record".into());
        }
        if line(buffer.trim_end_matches(['\r', '\n']))? {
            return Ok(());
        }
    }
    if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err("Local runtime ended before completing the response".into())
    }
}

fn sse(reader: impl Read, stop: &AtomicBool, emit: &mut Sink<'_>) -> Result<()> {
    read_lines(reader, stop, |line| {
        let Some(payload) = line.strip_prefix("data:") else {
            return Ok(false);
        };
        let payload = payload.trim();
        if payload == "[DONE]" {
            return Ok(true);
        }
        let value: Value = serde_json::from_str(payload)?;
        if let Some(error) = value.get("error") {
            return Err(error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Local chat failed")
                .to_owned()
                .into());
        }
        let delta = &value["choices"][0]["delta"];
        if let Some(text) = delta["reasoning_content"]
            .as_str()
            .filter(|text| !text.is_empty())
        {
            emit(Event::Reasoning { text: text.into() })?;
        }
        if let Some(text) = delta["content"].as_str().filter(|text| !text.is_empty()) {
            emit(Event::Delta { text: text.into() })?;
        }
        Ok(false)
    })
}

fn python_stream(reader: impl Read, stop: &AtomicBool, emit: &mut Sink<'_>) -> Result<()> {
    read_lines(reader, stop, |line| {
        let Some(payload) = line.strip_prefix("UMA_CHAT ") else {
            return Ok(false);
        };
        match serde_json::from_str::<Event>(payload)? {
            Event::Done => Ok(true),
            event => {
                emit(event)?;
                Ok(false)
            }
        }
    })
}

fn llama_command(request: &Request, path: &Path, port: u16, key: &str) -> Result<Command> {
    let mut command = benchmark::local_runtime_command(&request.executable, path)?;
    command.env_remove("LLAMA_API_KEY");
    command.arg("-m").arg(path).args([
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--api-key",
        key,
        "--alias",
        key,
        "--no-webui",
        "--offline",
        "-c",
        "4096",
        "-np",
        "1",
        "--no-context-shift",
        "--reasoning-format",
        "none",
    ]);
    if request.mode == Mode::Cpu {
        command.args(["-ngl", "0", "--device", "none", "--fit", "off"]);
    } else {
        command.args(["-ngl", "99"]);
    }
    Ok(command)
}

fn llama_stream(
    request: &Request,
    port: u16,
    key: &str,
    stop: &AtomicBool,
    emit: &mut Sink<'_>,
) -> Result<()> {
    let base = format!("http://127.0.0.1:{port}");
    let health = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout_connect(Duration::from_millis(300))
        .timeout_read(Duration::from_secs(1))
        .build();
    while !stop.load(Ordering::Relaxed) {
        if health
            .get(&format!("{base}/health"))
            .call()
            .is_ok_and(|response| response.status() == 200)
        {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let models: Value = health
        .get(&format!("{base}/v1/models"))
        .set("Authorization", &format!("Bearer {key}"))
        .call()
        .map_err(|_| "Could not verify the local inference server")?
        .into_json()?;
    if !models["data"]
        .as_array()
        .is_some_and(|models| models.iter().any(|model| model["id"].as_str() == Some(key)))
    {
        return Err("Local inference server identity did not match the launched process".into());
    }
    emit(Event::Phase {
        message: "Generating response".into(),
    })?;
    let client = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout_connect(Duration::from_secs(2))
        .timeout_read(Duration::from_secs(120))
        .build();
    let response = client
        .post(&format!("{base}/v1/chat/completions"))
        .set("Authorization", &format!("Bearer {key}"))
        .send_json(json!({
            "model": key,
            "messages": &request.messages,
            "max_tokens": request.max_tokens,
            "stream": true,
            "temperature": 0.7
        }))
        .map_err(|error| match error {
            ureq::Error::Status(_, response) => response
                .into_json::<Value>()
                .ok()
                .and_then(|value| value["error"]["message"].as_str().map(str::to_owned))
                .unwrap_or_else(|| "Local model rejected the conversation".into()),
            _ => "Local generation connection closed".into(),
        })?;
    if response.status() != 200 {
        return Err("Unexpected response from local inference server".into());
    }
    sse(response.into_reader(), stop, emit)
}

fn python_command(request: &Request, path: &Path) -> Result<Command> {
    let mut command = benchmark::local_runtime_command(&request.executable, path)?;
    let runtime = if request.runtime == Runtime::Mlx {
        "mlx"
    } else {
        "transformers"
    };
    let mode = if request.mode == Mode::Gpu {
        "gpu"
    } else {
        "cpu"
    };
    command
        .stdin(Stdio::piped())
        .args([
            "-I",
            "-u",
            "-c",
            include_str!("playground/worker.py"),
            runtime,
        ])
        .arg(path)
        .arg(mode);
    Ok(command)
}

/// Keep the worker isolated; its process is terminated on success, error,
/// cancellation, timeout, or a disconnected UI channel.
fn supervise(
    process: &mut Process,
    cancel: &AtomicBool,
    emit: &mut Sink<'_>,
    work: impl FnOnce(&AtomicBool, &mut Sink<'_>) -> Result<()> + Send,
    server: bool,
) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    let mut timed_out = false;
    let mut early_exit = false;
    let result = thread::scope(|scope| -> Result<()> {
        let mut sink = |event| {
            if cancel.load(Ordering::Relaxed) {
                return Err("Generation stopped".into());
            }
            let target = match &event {
                Event::Delta { text } => Some((&mut outcome.text, text)),
                Event::Reasoning { text } => Some((&mut outcome.reasoning, text)),
                _ => None,
            };
            if let Some((target, text)) = target {
                if target.len().saturating_add(text.len()) > RESPONSE_LIMIT {
                    return Err("Local response exceeded its size limit".into());
                }
                target.push_str(text);
            }
            emit(event)
        };
        let stop_ref = &stop;
        let worker = scope.spawn(move || work(stop_ref, &mut sink));
        while !worker.is_finished() {
            if cancel.load(Ordering::Relaxed) || started.elapsed() >= DEADLINE {
                timed_out = !cancel.load(Ordering::Relaxed);
                stop.store(true, Ordering::Relaxed);
                let _ = process.0.kill();
                break;
            }
            match process.0.try_wait() {
                Ok(Some(_)) if server => {
                    early_exit = true;
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                Err(_) => {
                    early_exit = true;
                    stop.store(true, Ordering::Relaxed);
                    let _ = process.0.kill();
                    break;
                }
                _ => {}
            }
            thread::sleep(Duration::from_millis(30));
        }
        worker.join().map_err(|_| "Local inference reader failed")?
    });
    if cancel.load(Ordering::Relaxed) {
        outcome.stopped = true;
        return Ok(outcome);
    }
    if timed_out {
        return Err("Local generation timed out".into());
    }
    if early_exit {
        return Err("Local inference server exited unexpectedly".into());
    }
    result?;
    if !server {
        loop {
            if let Some(status) = process.0.try_wait()? {
                if !status.success() {
                    return Err("Local Python runtime exited unsuccessfully".into());
                }
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = process.0.kill();
                outcome.stopped = true;
                return Ok(outcome);
            }
            if started.elapsed() >= DEADLINE {
                let _ = process.0.kill();
                return Err("Local generation timed out".into());
            }
            thread::sleep(Duration::from_millis(30));
        }
    }
    Ok(outcome)
}

pub fn run(
    library: Option<&Path>,
    request: &Request,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Event) -> Result<()> + Send,
) -> Result<Outcome> {
    validate(request)?;
    let _guard = library
        .map(root_existing)
        .transpose()?
        .as_deref()
        .map(lock_library)
        .transpose()?;
    let path = benchmark::model_path(&request.model, request.runtime)?;
    if cancel.load(Ordering::Relaxed) {
        return Ok(Outcome {
            stopped: true,
            ..Outcome::default()
        });
    }
    emit(Event::Phase {
        message: "Loading model".into(),
    })?;
    let server = request.runtime == Runtime::LlamaCpp;
    let (port, key, mut command) = if server {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let key = uuid::Uuid::new_v4().to_string();
        let command = llama_command(request, &path, port, &key)?;
        drop(listener);
        (port, key, command)
    } else {
        (0, String::new(), python_command(request, &path)?)
    };
    let mut process = Process(command.spawn()?);
    let stdout = process
        .0
        .stdout
        .take()
        .ok_or("Missing local runtime output")?;
    let stderr = process
        .0
        .stderr
        .take()
        .ok_or("Missing local runtime diagnostics")?;
    let diagnostics = thread::spawn(move || benchmark::read_tail(stderr));
    let result = if server {
        let output = thread::spawn(move || benchmark::read_tail(stdout));
        let result = supervise(
            &mut process,
            cancel,
            &mut emit,
            |stop, emit| llama_stream(request, port, &key, stop, emit),
            true,
        );
        drop(process);
        let _ = output.join();
        result
    } else {
        let mut stdin = process
            .0
            .stdin
            .take()
            .ok_or("Missing local runtime input")?;
        let payload = serde_json::to_vec(
            &json!({"messages": &request.messages, "max_tokens": request.max_tokens}),
        )?;
        let result = supervise(
            &mut process,
            cancel,
            &mut emit,
            move |stop, emit| {
                stdin.write_all(&payload)?;
                drop(stdin);
                python_stream(stdout, stop, emit)
            },
            false,
        );
        drop(process);
        result
    };
    let (stderr, _) = diagnostics
        .join()
        .map_err(|_| "Local runtime diagnostics reader failed")?;
    result.map_err(|error| {
        let text = String::from_utf8_lossy(&stderr);
        let tail = text
            .lines()
            .rev()
            .filter(|line| !line.trim().is_empty())
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        if tail.is_empty() {
            error
        } else {
            format!("{error}\n{tail}").into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_content_and_reasoning_chunks_in_order() {
        let input = b"data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"thinking\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\" world\"}}]}\n\ndata: [DONE]\n";
        let mut events = Vec::new();
        sse(&input[..], &AtomicBool::new(false), &mut |event| {
            events.push(event);
            Ok(())
        })
        .unwrap();
        assert!(matches!(&events[0], Event::Reasoning {text} if text == "thinking"));
        assert!(matches!(&events[1], Event::Delta {text} if text == "Hello"));
        assert!(matches!(&events[2], Event::Delta {text} if text == " world"));
        assert!(sse(
            &b"data: {\"choices\":[]}\n"[..],
            &AtomicBool::new(false),
            &mut |_| Ok(())
        )
        .is_err());
    }
}
