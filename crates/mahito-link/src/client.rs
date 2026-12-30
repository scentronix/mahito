//! The command line's end: finds the add-in, asks one thing, waits for the answer.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::{Value as Json, json};

use crate::{Failure, PROTOCOL, home};

/// How to reach a running add-in.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// Whether its files are this machine's files.
    pub local: bool,
}

impl Endpoint {
    /// `MAHITO_HOST`, `MAHITO_PORT` and `MAHITO_TOKEN` for a Fusion on another machine, otherwise
    /// what the add-in on this one wrote down when it started.
    pub fn find() -> Result<Endpoint, Failure> {
        let named = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        if let Some(host) = named("MAHITO_HOST") {
            // Falling back on this machine's Fusion would send things to the wrong one.
            let needs = |what: &str| Failure::new("NOT_RUNNING", format!("MAHITO_HOST is set, so {what}."));
            let port = named("MAHITO_PORT").and_then(|port| port.parse().ok());
            let port = port.ok_or_else(|| needs("MAHITO_PORT must be the add-in's port"))?;
            let token = named("MAHITO_TOKEN").ok_or_else(|| needs("MAHITO_TOKEN must be the add-in's token"))?;
            // Not even `localhost` is this machine: that is what a tunnel to another one looks like.
            return Ok(Endpoint { host, port, token, local: false });
        }
        let text = std::fs::read_to_string(home().join("endpoint.json")).map_err(|_| not_running())?;
        let file: Json = serde_json::from_str(&text).map_err(|_| not_running())?;
        match (file["host"].as_str(), file["port"].as_u64(), file["token"].as_str()) {
            (Some(host), Some(port), Some(token)) => {
                Ok(Endpoint { host: host.to_owned(), port: port as u16, token: token.to_owned(), local: true })
            }
            _ => Err(not_running()),
        }
    }
}

fn not_running() -> Failure {
    let note = home().join("addin-error.txt");
    let failure = Failure::new("NOT_RUNNING", "Fusion is not running, or the Mahito add-in is not started in it.");
    // The add-in leaves a note when it could not start.
    match std::fs::read_to_string(&note)
        .ok()
        .and_then(|text| text.lines().rev().find(|line| !line.trim().is_empty()).map(|line| line.trim().to_owned()))
    {
        Some(last) => {
            failure.hint(format!("The add-in could not start: {last}. The whole report is in {}.", note.display()))
        }
        None => failure
            .hint("Start Fusion: the add-in starts with it. `ma install` puts the add-in there if it is missing."),
    }
}

/// One command for the add-in.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub cmd: String,
    pub params: Json,
    pub session: Option<String>,
    pub project: Option<String>,
    pub allow: Vec<String>,
    /// Go ahead although the person is in the middle of a command of Fusion's.
    pub force: bool,
    /// How long to wait for Fusion to start on it.
    pub wait_ms: Option<u64>,
}

/// Asks the add-in to run a command, and returns its result.
pub fn send(endpoint: &Endpoint, request: &Request) -> Result<Json, Failure> {
    let message = json!({
        "protocol": PROTOCOL,
        "token": endpoint.token,
        "cmd": request.cmd,
        "params": if request.params.is_null() { json!({}) } else { request.params.clone() },
        "session": request.session,
        "project": request.project,
        "allow": request.allow,
        "force": request.force,
        "wait_ms": request.wait_ms,
    });
    let gone = |e: std::io::Error| {
        let message = format!("The add-in at {}:{} does not answer: {e}.", endpoint.host, endpoint.port);
        Failure::new("NOT_RUNNING", message).hint("Fusion was closed, or the add-in was stopped. Start Fusion again.")
    };
    // A name can stand for several addresses, and `localhost` does: one of them may listen.
    let mut connected = Err(std::io::ErrorKind::AddrNotAvailable.into());
    for address in (endpoint.host.as_str(), endpoint.port).to_socket_addrs().map_err(gone)? {
        connected = TcpStream::connect_timeout(&address, Duration::from_secs(5));
        if connected.is_ok() {
            break;
        }
    }
    let mut stream = connected.map_err(gone)?;
    let _ = stream.set_nodelay(true);
    stream.write_all(format!("{message}\n").as_bytes()).map_err(gone)?;
    // A script may run for minutes: the add-in answers when it is done, and closes.
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).map_err(gone)?;
    if answer.is_empty() {
        return Err(Failure::new("NOT_RUNNING", "The add-in hung up without an answer.")
            .hint("Fusion may have been closed while the command ran."));
    }
    let answer: Json = serde_json::from_slice(&answer)
        .map_err(|e| Failure::new("PROTOCOL", format!("The add-in's answer is not JSON: {e}.")))?;
    if answer["ok"] == true { Ok(answer["result"].clone()) } else { Err(Failure::from_json(&answer["error"])) }
}
