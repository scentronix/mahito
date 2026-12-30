//! Talking to the add-in: finding it, sending one request, reading the response.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value as Json, json};

/// A failed command: what the add-in reported, or why it could not be asked.
#[derive(Debug, Clone)]
pub struct Failure {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    pub retryable: bool,
    pub details: Option<Json>,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Failure {
            code: code.to_owned(),
            message: message.into(),
            hint: None,
            retryable: false,
            details: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }

    pub fn to_json(&self) -> Json {
        let mut out = json!({ "code": self.code, "message": self.message });
        if let Some(hint) = &self.hint {
            out["hint"] = json!(hint);
        }
        if self.retryable {
            out["retryable"] = json!(true);
        }
        if let Some(details) = &self.details {
            out["details"] = details.clone();
        }
        out
    }

    fn from_json(error: &Json) -> Self {
        Failure {
            code: error["code"].as_str().unwrap_or("INTERNAL").to_owned(),
            message: error["message"]
                .as_str()
                .unwrap_or("The add-in reported an error without a message.")
                .to_owned(),
            hint: error["hint"].as_str().map(str::to_owned),
            retryable: error["retryable"].as_bool().unwrap_or(false),
            details: error
                .get("details")
                .filter(|details| !details.is_null())
                .cloned(),
        }
    }
}

/// Mahito's own folder: `MAHITO_HOME`, or `~/.mahito`.
pub fn home() -> PathBuf {
    if let Some(home) = std::env::var_os("MAHITO_HOME").filter(|home| !home.is_empty()) {
        return PathBuf::from(home);
    }
    let user = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(user).join(".mahito")
}

#[derive(Debug, Clone)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// The add-in is on this machine, so its file paths are this machine's.
    pub local: bool,
}

impl Endpoint {
    /// Where the add-in listens: `MAHITO_HOST`, `MAHITO_PORT` and `MAHITO_TOKEN` for a Fusion on
    /// another machine, otherwise the file the add-in on this machine wrote when it started.
    pub fn find() -> Result<Endpoint, Failure> {
        let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        if let (Some(host), Some(token)) = (env("MAHITO_HOST"), env("MAHITO_TOKEN")) {
            let port = env("MAHITO_PORT")
                .and_then(|port| port.parse().ok())
                .ok_or_else(|| {
                    Failure::new(
                        "NOT_RUNNING",
                        "MAHITO_HOST is set, so MAHITO_PORT must be the add-in's port.",
                    )
                })?;
            let local = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1");
            return Ok(Endpoint {
                host,
                port,
                token,
                local,
            });
        }
        let path = home().join(mahito_spec::ENDPOINT_FILE);
        let text = std::fs::read_to_string(&path).map_err(|_| not_running())?;
        let file: Json = serde_json::from_str(&text).map_err(|_| not_running())?;
        match (
            file["host"].as_str(),
            file["port"].as_u64(),
            file["token"].as_str(),
        ) {
            (Some(host), Some(port), Some(token)) => Ok(Endpoint {
                host: host.to_owned(),
                port: port as u16,
                token: token.to_owned(),
                local: true,
            }),
            _ => Err(not_running()),
        }
    }
}

fn not_running() -> Failure {
    let mut hint = String::from(
        "Start Fusion: the Mahito add-in starts with it. `ma install` puts the add-in there if it is missing.",
    );
    // The add-in leaves a note when it could not start.
    if let Ok(note) = std::fs::read_to_string(home().join("addin-error.txt"))
        && let Some(last) = note.lines().rev().find(|line| !line.trim().is_empty())
    {
        hint = format!(
            "The add-in failed to start: {}. The full report is in {}.",
            last.trim(),
            home().join("addin-error.txt").display()
        );
    }
    Failure::new(
        "NOT_RUNNING",
        "Fusion is not running, or the Mahito add-in is not started in it.",
    )
    .hint(hint)
    .retryable()
}

/// One command for the add-in.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub cmd: String,
    pub params: Json,
    pub session: Option<String>,
    pub project: Option<String>,
    pub allow: Vec<String>,
    pub force: bool,
    pub wait_ms: Option<u64>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Sends the request and returns the command's result.
pub fn send(endpoint: &Endpoint, request: &Request) -> Result<Json, Failure> {
    let id = format!(
        "{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    );
    let mut message = json!({
        "id": id,
        "protocol": mahito_spec::PROTOCOL,
        "token": endpoint.token,
        "cmd": request.cmd,
        "params": if request.params.is_null() { json!({}) } else { request.params.clone() },
    });
    if let Some(session) = &request.session {
        message["session"] = json!(session);
    }
    if let Some(project) = &request.project {
        message["project"] = json!(project);
    }
    if !request.allow.is_empty() {
        message["allow"] = json!(request.allow);
    }
    if request.force {
        message["force"] = json!(true);
    }
    if let Some(wait_ms) = request.wait_ms {
        message["wait_ms"] = json!(wait_ms);
    }

    let unreachable = |error: std::io::Error| {
        Failure::new(
            "NOT_RUNNING",
            format!(
                "The add-in at {}:{} does not answer ({error}).",
                endpoint.host, endpoint.port
            ),
        )
        .hint("Fusion was closed or the add-in was stopped. Start Fusion again.")
        .retryable()
    };
    let address = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(unreachable)?
        .next()
        .ok_or_else(|| {
            Failure::new(
                "NOT_RUNNING",
                format!("{} is not an address.", endpoint.host),
            )
        })?;
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(5)).map_err(unreachable)?;
    let _ = stream.set_nodelay(true);
    let mut line = message.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(unreachable)?;
    // A script may run for minutes: the add-in answers when it is done, and closes.
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).map_err(unreachable)?;
    if answer.is_empty() {
        return Err(Failure::new(
            "NOT_RUNNING",
            "The add-in closed the connection without answering.",
        )
        .hint("Fusion may have been closed while the command ran.")
        .retryable());
    }
    let response: Json = serde_json::from_slice(&answer).map_err(|error| {
        Failure::new(
            "PROTOCOL",
            format!("The add-in's answer is not JSON: {error}"),
        )
    })?;
    if response["ok"].as_bool() == Some(true) {
        Ok(response.get("result").cloned().unwrap_or(Json::Null))
    } else {
        Err(Failure::from_json(&response["error"]))
    }
}
