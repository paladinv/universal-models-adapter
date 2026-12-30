//! Explicitly bound TLS companion endpoint. Remote requests require local desktop approval.
use crate::{catalog, Result};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
    ServerConfig, ServerConnection, StreamOwned,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteRequest {
    pub id: String,
    pub job: String,
    pub action: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct CompanionStatus {
    pub address: String,
    pub pairing_code: Option<String>,
    pub device_count: usize,
    pub requests: Vec<RemoteRequest>,
}
struct Pair {
    code: String,
    expires: Instant,
}
struct Access {
    pair: Option<Pair>,
    tokens: BTreeSet<String>,
    requests: BTreeMap<String, RemoteRequest>,
}
pub struct Companion {
    address: SocketAddr,
    library: PathBuf,
    access: Arc<Mutex<Access>>,
    stopped: Arc<AtomicBool>,
}
impl Drop for Companion {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}
fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn new_pair() -> Pair {
    Pair {
        code: Uuid::new_v4().simple().to_string(),
        expires: Instant::now() + Duration::from_secs(300),
    }
}
fn allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_private()
                || ip.is_loopback()
                || (ip.octets()[0] == 100 && (64..=127).contains(&ip.octets()[1]))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}
impl Companion {
    pub fn start(
        address: SocketAddr,
        certificate: &Path,
        key: &Path,
        library: PathBuf,
    ) -> Result<Self> {
        if !allowed(address.ip()) {
            return Err("Bind to a specific private LAN/VPN address or loopback".into());
        }
        let library = library.canonicalize()?;
        catalog(&library)?;
        let certs = CertificateDer::pem_file_iter(certificate)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let key = PrivateKeyDer::from_pem_file(key)?;
        let config = Arc::new(
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()?
                .with_no_client_auth()
                .with_single_cert(certs, key)?,
        );
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let access = Arc::new(Mutex::new(Access {
            pair: Some(new_pair()),
            tokens: BTreeSet::new(),
            requests: BTreeMap::new(),
        }));
        let stopped = Arc::new(AtomicBool::new(false));
        let shared = access.clone();
        let exit = stopped.clone();
        let server_library = library.clone();
        thread::spawn(move || {
            while !exit.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((socket, peer)) if allowed(peer.ip()) => {
                        if let Err(error) = serve(socket, config.clone(), &server_library, &shared)
                        {
                            eprintln!("Companion connection ended: {error}");
                        }
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(70))
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            address,
            library,
            access,
            stopped,
        })
    }
    pub fn library(&self) -> &Path {
        &self.library
    }
    pub fn status(&self) -> CompanionStatus {
        let access = self.access.lock().expect("Companion lock poisoned");
        CompanionStatus {
            address: self.address.to_string(),
            pairing_code: access
                .pair
                .as_ref()
                .filter(|p| p.expires > Instant::now())
                .map(|p| p.code.clone()),
            device_count: access.tokens.len(),
            requests: access.requests.values().cloned().collect(),
        }
    }
    pub fn rotate_pairing(&self) {
        self.access.lock().expect("Companion lock poisoned").pair = Some(new_pair());
    }
    pub fn revoke_all(&self) {
        let mut a = self.access.lock().expect("Companion lock poisoned");
        a.tokens.clear();
        a.requests.clear();
        a.pair = Some(new_pair());
    }
    pub fn take_request(&self, id: &str) -> Result<RemoteRequest> {
        self.access
            .lock()
            .map_err(|_| "Companion lock poisoned")?
            .requests
            .remove(id)
            .ok_or_else(|| "Request expired or already processed".into())
    }
}

fn serve(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    library: &Path,
    access: &Arc<Mutex<Access>>,
) -> Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(8)))?;
    socket.set_write_timeout(Some(Duration::from_secs(8)))?;
    let connection = ServerConnection::new(config)?;
    let mut stream = StreamOwned::new(connection, socket);
    let (method, path, headers, body) = {
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        (&mut reader).take(8193).read_line(&mut line)?;
        if line.len() > 8192 {
            return Err("Request line too long".into());
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("").to_owned();
        let path = parts.next().unwrap_or("").to_owned();
        let mut headers = BTreeMap::new();
        let mut total = 0;
        loop {
            line.clear();
            (&mut reader).take(8193).read_line(&mut line)?;
            total += line.len();
            if total > 8192 {
                return Err("Headers too large".into());
            }
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if let Some((key, value)) = line.split_once(':') {
                headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
            }
        }
        if headers.contains_key("transfer-encoding") {
            return Err("Unsupported transfer encoding".into());
        }
        let length = headers
            .get("content-length")
            .map(|s| s.parse::<usize>())
            .transpose()?
            .unwrap_or(0);
        if length > 16384 {
            return Err("Request body too large".into());
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes)?;
        let body = if length == 0 {
            json!({})
        } else {
            serde_json::from_slice(&bytes)?
        };
        (method, path, headers, body)
    };
    let (code, response) = dispatch(&method, &path, &headers, &body, library, access);
    let bytes = serde_json::to_vec(&response)?;
    let reason = match code {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Bad Request",
    };
    write!(stream,"HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",bytes.len())?;
    stream.write_all(&bytes)?;
    stream.flush()?;
    stream.conn.send_close_notify();
    let _ = stream.flush();
    Ok(())
}
fn dispatch(
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
    body: &Value,
    library: &Path,
    access: &Arc<Mutex<Access>>,
) -> (u16, Value) {
    if method == "POST" && path == "/v1/pair" {
        let mut a = access.lock().expect("Companion lock poisoned");
        if a.pair.as_ref().is_some_and(|pair| {
            pair.expires > Instant::now()
                && body.get("code").and_then(Value::as_str) == Some(&pair.code)
        }) {
            let token = secret();
            a.tokens.insert(token.clone());
            a.pair = None;
            return (200, json!({"token":token}));
        }
        return (401, json!({"error":"Invalid or expired pairing code"}));
    }
    let authorization = headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let mut a = access.lock().expect("Companion lock poisoned");
    if !a.tokens.contains(authorization) {
        return (401, json!({"error":"Pair desktop first"}));
    }
    match (method, path) {
        ("GET", "/v1/catalog") => {
            drop(a);
            match catalog(library) {
                Ok(c) => {
                    let models = c
                        .models
                        .iter()
                        .map(|m| json!({"id":m.id,"name":m.name,"format":m.format,"bytes":m.bytes,"media":m.media}))
                        .collect::<Vec<_>>();
                    let jobs=c.jobs.iter().map(|j|json!({"id":j.id,"state":j.state,"model":{"id":j.model.id,"name":j.model.name,"format":j.model.format,"bytes":j.model.bytes}})).collect::<Vec<_>>();
                    (
                        200,
                        json!({"models":models,"jobs":jobs,"media":crate::media::overview(library).ok()}),
                    )
                }
                Err(_) => (409, json!({"error":"Library unavailable"})),
            }
        }
        ("POST", "/v1/revoke") => {
            a.tokens.remove(authorization);
            a.requests.clear();
            (200, json!({"revoked":true}))
        }
        ("POST", "/v1/request") => {
            let job = body.get("job").and_then(Value::as_str).unwrap_or("");
            let action = body.get("action").and_then(Value::as_str).unwrap_or("");
            if Uuid::parse_str(job).is_err() || !matches!(action, "apply" | "finalize" | "rollback")
            {
                return (400, json!({"error":"Invalid job request"}));
            }
            if !catalog(library).is_ok_and(|c| c.jobs.iter().any(|j| j.id == job)) {
                return (404, json!({"error":"Job not found"}));
            }
            if let Some(request) = a
                .requests
                .values()
                .find(|r| r.job == job && r.action == action)
            {
                return (200, json!({"request":request}));
            }
            if a.requests.len() >= 64 {
                return (409, json!({"error":"Too many pending confirmations"}));
            }
            let request = RemoteRequest {
                id: Uuid::new_v4().to_string(),
                job: job.into(),
                action: action.into(),
            };
            a.requests.insert(request.id.clone(), request.clone());
            (200, json!({"request":request}))
        }
        _ => (404, json!({"error":"Endpoint not found"})),
    }
}
