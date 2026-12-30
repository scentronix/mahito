use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Barrier, OnceLock};
use std::time::Duration;

use serde_json::{Value as Json, json};

use crate::*;

/// A server whose main thread is a thread that does what `work` says with each job.
struct Fixture {
    server: Arc<Server>,
    endpoint: Endpoint,
    home: PathBuf,
}

type Work = fn(&Json) -> Result<String, String>;

fn start(config: Json, work: Option<Work>) -> Fixture {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let id = COUNT.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("mahito-link-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("config.json"), config.to_string()).unwrap();
    let slot: Arc<OnceLock<Arc<Server>>> = Arc::default();
    let wake = {
        let slot = slot.clone();
        move || {
            let (server, Some(work)) = (slot.wait().clone(), work) else { return Ok(()) };
            std::thread::spawn(move || {
                if let Some((id, request)) = server.take() {
                    server.finish(id, work(&request));
                }
            });
            Ok(())
        }
    };
    let server = Arc::new(Server::start(&home, "secret", "9.9", wake).unwrap());
    let _ = slot.set(server.clone());
    let endpoint = Endpoint { host: "127.0.0.1".into(), port: server.port(), token: "secret".into(), local: true };
    Fixture { server, endpoint, home }
}

impl Fixture {
    fn ask(&self, cmd: &str, change: impl FnOnce(&mut Request)) -> Result<Json, Failure> {
        let mut request = Request { cmd: cmd.into(), ..Request::default() };
        change(&mut request);
        send(&self.endpoint, &request)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.stop();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn code(result: Result<Json, Failure>) -> String {
    result.expect_err("it should fail").code
}

#[test]
fn a_command_goes_through_and_comes_back() {
    let echo = start(json!({}), Some(|request| Ok(request["params"].to_string())));
    assert_eq!(echo.ask("run", |r| r.params = json!({ "code": "é\n" })), Ok(json!({ "code": "é\n" })));
    assert_eq!(echo.ask("status", |_| ()).unwrap()["fusion"], "9.9");
    let written = std::fs::read_to_string(echo.home.join("endpoint.json")).unwrap();
    assert_eq!(serde_json::from_str::<Json>(&written).unwrap()["port"], echo.server.port());
    #[cfg(unix)]
    {
        let mode = echo.home.join("endpoint.json").metadata().unwrap();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777, 0o600);
    }
    echo.server.stop();
    assert!(!echo.home.join("endpoint.json").exists());
    assert_eq!(code(echo.ask("run", |_| ())), "NOT_RUNNING");
}

#[test]
fn an_error_keeps_what_it_says() {
    let fails = start(json!({}), Some(|_| Err(json!({ "code": "NO_DESIGN", "message": "m", "line": 3 }).to_string())));
    let failure = fails.ask("run", |_| ()).unwrap_err();
    assert_eq!((failure.code.as_str(), failure.message.as_str()), ("NO_DESIGN", "m"));
    assert_eq!(*failure.details, json!({ "line": 3 }));
}

#[test]
fn strangers_and_other_versions_are_refused() {
    let mut echo = start(json!({ "allow_ceiling": ["fs"] }), Some(|_| Ok("1".into())));
    assert_eq!(code(echo.ask("run", |r| r.allow = vec!["cloud".into()])), "DENIED");
    assert_eq!(code(echo.ask("run", |r| r.allow = vec!["magic".into()])), "BAD_PARAMS");
    assert_eq!(echo.ask("run", |r| r.allow = vec!["fs".into()]), Ok(json!(1)));
    echo.endpoint.token = "secreT".into();
    assert_eq!(code(echo.ask("run", |_| ())), "UNAUTHORIZED");
    let old = json!({ "token": "secret", "protocol": 2, "cmd": "status" });
    for (line, code) in [(old.to_string(), "PROTOCOL"), ("POST / HTTP/1.1".into(), "BAD_PARAMS")] {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", echo.server.port())).unwrap();
        stream.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains(code), "{answer}");
    }
}

#[test]
fn projects_can_be_held_to_one_folder() {
    let most = std::env::temp_dir().join(format!("mahito-projects-{}", std::process::id()));
    std::fs::create_dir_all(most.join("one")).unwrap();
    let echo = start(json!({ "project_ceiling": most }), Some(|_| Ok("1".into())));
    let ask = |project: &std::path::Path| echo.ask("run", |r| r.project = Some(project.to_string_lossy().into_owned()));
    assert_eq!(ask(&most.join("one")), Ok(json!(1)));
    assert_eq!(echo.ask("run", |r| r.project = None), Ok(json!(1)));
    for outside in [std::path::Path::new("/"), &most.join("one/../.."), &most.join("none")] {
        assert_eq!(code(ask(outside)), "DENIED");
    }
    std::fs::remove_dir_all(most).unwrap();
}

/// A limit nobody can read is not the same as none.
#[test]
fn limits_that_make_no_sense_stop_the_server() {
    let home = std::env::temp_dir().join(format!("mahito-limits-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    for config in [json!({ "project_ceiling": ["/"] }), json!({ "allow_ceiling": "fs" })] {
        std::fs::write(home.join("config.json"), config.to_string()).unwrap();
        assert!(Server::start(&home, "secret", "9.9", || Ok(())).is_err(), "{config}");
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn one_command_runs_at_a_time() {
    // Met once when the command has begun, and once when it may end.
    static GATE: Barrier = Barrier::new(2);
    let slow = start(
        json!({}),
        Some(|request| {
            if request["params"]["hold"] == true {
                GATE.wait();
                GATE.wait();
            }
            Ok("\"done\"".into())
        }),
    );
    std::thread::scope(|scope| {
        let first = scope.spawn(|| slow.ask("run", |r| r.params = json!({ "hold": true })));
        GATE.wait();
        let busy = slow.ask("undo", |_| ());
        let status = slow.ask("status", |_| ());
        GATE.wait();
        let busy = busy.unwrap_err();
        assert_eq!((busy.code.as_str(), busy.retryable), ("BUSY", true));
        assert_eq!(busy.details["cmd"], "run");
        let status = status.unwrap();
        assert_eq!((&status["responsive"], &status["busy"]["cmd"]), (&json!(false), &json!("run")));
        assert_eq!(first.join().unwrap(), Ok(json!("done")));
    });
    assert_eq!(slow.ask("run", |_| ()), Ok(json!("done")));
}

#[test]
fn a_fusion_that_does_not_answer_is_given_up_on() {
    let stuck = start(json!({}), None);
    assert_eq!(code(stuck.ask("run", |r| r.wait_ms = Some(50))), "UNRESPONSIVE");
    assert!(stuck.server.take().is_none(), "what was given up on must not run later");
    let status = stuck.ask("status", |r| r.wait_ms = Some(50)).unwrap();
    assert_eq!(status["responsive"], false);
    // Stopping lets go of whoever still waits.
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| stuck.ask("run", |_| ()));
        std::thread::sleep(Duration::from_millis(100));
        stuck.server.stop();
        assert_eq!(code(waiting.join().unwrap()), "NOT_RUNNING");
    });
}
