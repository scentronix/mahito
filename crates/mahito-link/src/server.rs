//! The add-in's end: takes requests in and hands them to Fusion's main thread, one at a time.
//!
//! Fusion's API only works on its main thread, so nothing here touches it. A request becomes a
//! job; `wake` asks the add-in to come and `take` it there, and `finish` sends its answer back. A
//! request that arrives meanwhile is told so at once rather than left hanging. All of this runs
//! without Python's lock, which a long command in Fusion may hold for minutes.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use mahito_script::policy::Cap;
use serde_json::{Value as Json, json};

use crate::{Failure, PROTOCOL};

const MAX_REQUEST: u64 = 16 << 20;
/// How long a request waits for Fusion's main thread, and how long a mere question does.
const WAIT: Duration = Duration::from_secs(15);
const WAIT_STATUS: Duration = Duration::from_secs(3);

pub struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
}

struct Shared {
    home: PathBuf,
    token: String,
    fusion: String,
    listening: String,
    /// The most a request may ask for, if the owner of this Fusion set a limit.
    ceiling: Option<Vec<String>>,
    /// The folder every client's project folder has to be in, if there is one.
    projects: Option<PathBuf>,
    started: Instant,
    state: Mutex<State>,
    changed: Condvar,
    wake: Mutex<Sender<()>>,
}

#[derive(Default)]
struct State {
    closing: bool,
    count: u64,
    job: Option<Job>,
}

struct Job {
    id: u64,
    request: Json,
    created: Instant,
    started: Option<Instant>,
    answer: Option<Result<String, String>>,
}

impl Job {
    fn about(&self) -> Json {
        json!({
            "cmd": self.request["cmd"],
            "name": self.request["params"]["name"],
            "session": self.request["session"],
            "ms": self.started.unwrap_or(self.created).elapsed().as_millis() as u64,
        })
    }
}

impl Server {
    /// Starts listening. `<home>/config.json` may set `bind`, `port`, a fixed `token`, an
    /// `allow_ceiling` and a `project_ceiling`; without them it is a free local port and the token
    /// given.
    pub fn start(
        home: &Path,
        token: &str,
        fusion: &str,
        wake: impl Fn() -> Result<(), String> + Send + 'static,
    ) -> Result<Server, String> {
        let config: Json = match std::fs::read(home.join("config.json")) {
            Ok(text) => serde_json::from_slice(&text).map_err(|e| format!("config.json is not JSON: {e}"))?,
            Err(_) => Json::Null,
        };
        let bind = config["bind"].as_str().unwrap_or("127.0.0.1").to_owned();
        let port = config["port"].as_u64().unwrap_or(0) as u16;
        let listener =
            TcpListener::bind((bind.as_str(), port)).map_err(|e| format!("Cannot listen on {bind}:{port}: {e}"))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        // A limit that cannot be read must not pass for none.
        let ceiling = match &config["allow_ceiling"] {
            Json::Null => None,
            Json::Array(list) => Some(list),
            other => return Err(format!("config.json: allow_ceiling is a list of capabilities, not {other}")),
        };
        let projects = match &config["project_ceiling"] {
            Json::Null => None,
            Json::String(given) => {
                let folder = Path::new(given).canonicalize();
                Some(folder.map_err(|e| format!("config.json: the project_ceiling {given} does not open: {e}"))?)
            }
            other => return Err(format!("config.json: project_ceiling is one folder, not {other}")),
        };
        let (waker, wakes) = channel();
        let shared = Arc::new(Shared {
            home: home.to_owned(),
            token: config["token"].as_str().filter(|t| !t.is_empty()).unwrap_or(token).to_owned(),
            fusion: fusion.to_owned(),
            listening: address.to_string(),
            ceiling: ceiling.map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect()),
            projects,
            started: Instant::now(),
            state: Mutex::default(),
            changed: Condvar::new(),
            wake: Mutex::new(waker),
        });
        shared.write_endpoint(address).map_err(|e| format!("Cannot write endpoint.json: {e}"))?;
        shared.log(&format!("listening on {address}, Fusion {fusion}"));
        thread::spawn({
            let shared = shared.clone();
            move || shared.wake_each(&wakes, wake)
        });
        thread::spawn({
            let shared = shared.clone();
            move || {
                for stream in listener.incoming() {
                    if shared.state().closing {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let shared = shared.clone();
                    thread::spawn(move || shared.serve(stream));
                }
            }
        });
        Ok(Server { shared, address })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// The job that waits, now marked as started. For the main thread.
    pub fn take(&self) -> Option<(u64, Json)> {
        let mut state = self.shared.state();
        let job = state.job.as_mut().filter(|job| job.started.is_none())?;
        job.started = Some(Instant::now());
        let taken = (job.id, job.request.clone());
        self.shared.changed.notify_all();
        Some(taken)
    }

    /// Answers a job: with its result or its error, as JSON text.
    pub fn finish(&self, id: u64, answer: Result<String, String>) {
        if let Some(job) = self.shared.state().job.as_mut().filter(|job| job.id == id) {
            job.answer = Some(answer);
        }
        self.shared.changed.notify_all();
    }

    pub fn log(&self, line: &str) {
        self.shared.log(line);
    }

    pub fn stop(&self) {
        self.shared.state().closing = true;
        self.shared.changed.notify_all();
        let endpoint = self.shared.home.join("endpoint.json");
        let ours = std::fs::read_to_string(&endpoint).is_ok_and(|text| text.contains(&self.shared.token));
        if ours {
            let _ = std::fs::remove_file(endpoint);
        }
        // The listener only looks up when somebody calls.
        let mut address = self.address;
        if address.ip().is_unspecified() {
            address.set_ip(if address.is_ipv4() { [127, 0, 0, 1].into() } else { [0u16, 0, 0, 0, 0, 0, 0, 1].into() });
        }
        let _ = TcpStream::connect_timeout(&address, Duration::from_millis(500));
        self.shared.log("stopped");
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Calling `wake` can take as long as Fusion likes, so it has a thread to itself.
    fn wake_each(&self, wakes: &Receiver<()>, wake: impl Fn() -> Result<(), String>) {
        while wakes.recv().is_ok() {
            if let Err(why) = wake() {
                let error = Failure::new("NOT_RUNNING", format!("The add-in cannot reach Fusion's main thread: {why}"));
                if let Some(job) = self.state().job.as_mut().filter(|job| job.started.is_none()) {
                    job.started = Some(Instant::now());
                    job.answer = Some(Err(error.to_json().to_string()));
                }
                self.changed.notify_all();
            }
            if self.state().closing {
                break;
            }
        }
    }

    fn write_endpoint(&self, address: SocketAddr) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.home)?;
        // One that listens everywhere is reached here as this machine.
        let host = if address.ip().is_unspecified() { "127.0.0.1".to_owned() } else { address.ip().to_string() };
        let endpoint = json!({
            "host": host,
            "port": address.port(),
            "token": self.token,
            "protocol": PROTOCOL,
            "mahito": env!("CARGO_PKG_VERSION"),
            "fusion": self.fusion,
            "pid": std::process::id(),
        });
        // Private from the start, and whole: the token in it is what lets a process drive Fusion.
        let scratch = self.home.join(format!("endpoint.{}.new", std::process::id()));
        let _ = std::fs::remove_file(&scratch);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&scratch)?.write_all(format!("{endpoint:#}\n").as_bytes())?;
        std::fs::rename(&scratch, self.home.join("endpoint.json"))
    }

    fn log(&self, line: &str) {
        let path = self.home.join("addin.log");
        if path.metadata().is_ok_and(|m| m.len() > 2 << 20) {
            let _ = std::fs::rename(&path, self.home.join("addin.log.1"));
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
            let _ = writeln!(file, "{} {line}", mahito_script::now());
        }
    }

    fn serve(&self, stream: TcpStream) {
        let started = Instant::now();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = stream.set_nodelay(true);
        let mut line = Vec::new();
        if BufReader::new((&stream).take(MAX_REQUEST)).read_until(b'\n', &mut line).is_err() || line.is_empty() {
            return;
        }
        let request: Json = serde_json::from_slice(&line).unwrap_or(Json::Null);
        let answer = self.answer(&request).map_err(|failure| failure.to_json().to_string());
        let ms = started.elapsed().as_millis();
        let (ok, key, text) = match &answer {
            Ok(result) => (true, "result", result),
            Err(error) => (false, "error", error),
        };
        let code = answer.as_ref().err().and_then(|e| serde_json::from_str::<Json>(e).ok());
        let code = code.as_ref().and_then(|e| e["code"].as_str()).unwrap_or("ok");
        let name = request["params"]["name"].as_str().unwrap_or_default();
        self.log(&format!("{} {name} -> {code} in {ms} ms", request["cmd"].as_str().unwrap_or("?")));
        let _ = (&stream).write_all(format!("{{\"ok\":{ok},\"{key}\":{text},\"ms\":{ms}}}\n").as_bytes());
    }

    fn check(&self, request: &Json) -> Result<(), Failure> {
        if !request.is_object() {
            return Err(Failure::new("BAD_PARAMS", "A request is one line with a JSON object, of at most 16 MiB."));
        }
        if !same(request["token"].as_str().unwrap_or_default(), &self.token) {
            return Err(Failure::new("UNAUTHORIZED", "That is not the token of this add-in.")
                .hint("The add-in makes a new one each time it starts, and writes it to endpoint.json."));
        }
        if request["protocol"] != PROTOCOL {
            let message = format!("The add-in speaks protocol {PROTOCOL}, and the request {}.", request["protocol"]);
            return Err(Failure::new("PROTOCOL", message)
                .hint("Run `ma install` so that both are the same version, then restart Fusion."));
        }
        for name in request["allow"].as_array().into_iter().flatten().filter_map(Json::as_str) {
            if Cap::parse(name).is_none() {
                let known = Cap::ALL.map(Cap::name).join(", ");
                return Err(Failure::new("BAD_PARAMS", format!("There is no capability '{name}'."))
                    .hint(format!("There are: {known}.")));
            }
            if self.ceiling.as_ref().is_some_and(|most| !most.iter().any(|n| n == name)) {
                return Err(Failure::new("DENIED", format!("This Fusion does not hand out the '{name}' capability."))
                    .hint("Its owner said so with allow_ceiling in config.json."));
            }
        }
        if let (Some(most), Some(project)) = (&self.projects, request["project"].as_str())
            && !Path::new(project).canonicalize().is_ok_and(|folder| folder.starts_with(most))
        {
            let message = format!("This Fusion only works with projects in {}, not with {project}.", most.display());
            return Err(Failure::new("DENIED", message)
                .hint("Its owner said so with project_ceiling in config.json. Name one with --project."));
        }
        Ok(())
    }

    /// What is known without asking Fusion.
    fn status(&self) -> Json {
        json!({
            "mahito": env!("CARGO_PKG_VERSION"),
            "protocol": PROTOCOL,
            "fusion": self.fusion,
            "listening": self.listening,
            "allow_ceiling": self.ceiling,
            "project_ceiling": self.projects,
            "uptime_s": self.started.elapsed().as_secs(),
            "responsive": true,
        })
    }

    fn without_fusion(&self, reason: &str, busy: Json) -> String {
        let mut status = self.status();
        status["responsive"] = json!(false);
        status["reason"] = json!(reason);
        status["busy"] = busy;
        status.to_string()
    }

    /// The result of a request as JSON text, or why there is none.
    fn answer(&self, request: &Json) -> Result<String, Failure> {
        self.check(request)?;
        let is_status = request["cmd"] == "status";
        let stopped = || Failure::new("NOT_RUNNING", "The Mahito add-in stopped.");
        let mut state = self.state();
        if state.closing {
            return Err(stopped());
        }
        if let Some(job) = &state.job {
            let about = job.about();
            if is_status {
                return Ok(self.without_fusion("Fusion is running another command of Mahito's.", about));
            }
            let what = match about["name"].as_str() {
                Some(name) => format!("{}: {name}", about["cmd"].as_str().unwrap_or_default()),
                None => about["cmd"].as_str().unwrap_or_default().to_owned(),
            };
            let message = format!("Fusion is running another command of Mahito's ({what}, {} ms so far).", about["ms"]);
            let hint = "Try again when it is done. `ma fusion status` shows what is running.";
            return Err(Failure::new("BUSY", message).hint(hint).details(about));
        }
        state.count += 1;
        let id = state.count;
        state.job = Some(Job { id, request: request.clone(), created: Instant::now(), started: None, answer: None });
        let _ = self.wake.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).send(());

        let wait = request["wait_ms"].as_u64().filter(|ms| *ms > 0).map(Duration::from_millis);
        let wait = wait.unwrap_or(if is_status { WAIT_STATUS } else { WAIT });
        let waiting = |state: &mut State| !state.closing && state.job.as_ref().is_some_and(|j| j.started.is_none());
        let (mut state, _) =
            self.changed.wait_timeout_while(state, wait, waiting).unwrap_or_else(|poisoned| poisoned.into_inner());
        // Settled while holding the lock, so that Fusion cannot begin on it after it was given up.
        if !state.closing && state.job.as_ref().is_some_and(|j| j.started.is_none()) {
            state.job = None;
            let why = "Fusion's main thread is not answering: a dialog is open, or it is computing.";
            if is_status {
                return Ok(self.without_fusion(why, Json::Null));
            }
            let message = format!("Fusion did not begin on this within {} ms. Nothing was changed.", wait.as_millis());
            return Err(Failure::new("UNRESPONSIVE", message).hint(why));
        }
        let unfinished = |state: &mut State| !state.closing && state.job.as_ref().is_some_and(|j| j.answer.is_none());
        let mut state = self.changed.wait_while(state, unfinished).unwrap_or_else(|poisoned| poisoned.into_inner());
        match state.job.take().and_then(|job| job.answer) {
            None => Err(stopped()),
            Some(Err(error)) => {
                Err(Failure::from_json(&serde_json::from_str(&error).unwrap_or(json!({ "message": error }))))
            }
            Some(Ok(result)) if is_status => {
                let mut status = self.status();
                for (key, value) in
                    serde_json::from_str::<Json>(&result).unwrap_or_default().as_object().into_iter().flatten()
                {
                    status[key] = value.clone();
                }
                Ok(status.to_string())
            }
            Some(Ok(result)) => Ok(result),
        }
    }
}

/// Compares in a time that does not depend on where the two differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}
