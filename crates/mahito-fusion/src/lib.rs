//! Mahito inside Autodesk Fusion, as the Python module `_mahito` that the add-in loads.
//!
//! The add-in keeps what only Python can do there: events, commands and which document is meant.
//! This does the rest: it listens for requests, and runs scripts against Fusion's API with the
//! same engine that runs them against Mahito's own modeller.

mod host;
mod reflect;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mahito_script::policy::{Cap, Caps};
use mahito_script::{Host, Job, Options, builtins, edit, execute};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{Value as Json, json};

use host::Fusion;

/// Listens for requests from `ma`.
#[pyclass(frozen)]
struct Server(mahito_link::Server);

#[pymethods]
impl Server {
    /// `wake()` has to get `take` called on Fusion's main thread.
    #[new]
    fn new(home: &str, token: &str, fusion: &str, wake: Py<PyAny>) -> PyResult<Server> {
        let wake = move || Python::attach(|py| wake.call0(py).map(drop).map_err(|e| e.to_string()));
        mahito_link::Server::start(Path::new(home), token, fusion, wake).map(Server).map_err(PyRuntimeError::new_err)
    }

    /// The request that waits, as its number and its JSON text, or None.
    fn take(&self) -> Option<(u64, String)> {
        self.0.take().map(|(id, request)| (id, request.to_string()))
    }

    /// Answers a request with JSON text: its result, or its error if `ok` is false.
    fn finish(&self, id: u64, ok: bool, text: String) {
        self.0.finish(id, if ok { Ok(text) } else { Err(text) });
    }

    fn log(&self, line: &str) {
        self.0.log(line);
    }

    fn stop(&self, py: Python<'_>) {
        py.detach(|| self.0.stop());
    }

    #[getter]
    fn port(&self) -> u16 {
        self.0.port()
    }
}

/// How one of Mahito's own scripts has to be run (`read`, `edit`, `probe` or `direct`), or None if
/// there is no such script.
#[pyfunction]
fn builtin_mode(name: &str) -> Option<&'static str> {
    builtins::find(name).map(|builtin| builtin.mode.name())
}

/// Does what a `run` or `builtin` request asks, and returns whether that worked, a line that says
/// why not, and the outcome as JSON text.
///
/// `objects` are what a script starts from, by name (`app`, `design`, ...), `modules` the API's
/// (`core`, `fusion`, `cam`), and `document` the name to report, if there is one.
#[pyfunction]
fn run(
    py: Python<'_>,
    request: &str,
    objects: &Bound<'_, PyDict>,
    modules: &Bound<'_, PyDict>,
    document: Option<&str>,
) -> PyResult<(bool, String, String)> {
    let request: Json = serde_json::from_str(request).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let given = &request["params"];
    let allow = request["allow"].as_array().into_iter().flatten();
    // A request from another machine names no folder of this one. Its files get one of their own.
    let project = request["project"].as_str().map_or_else(|| mahito_link::home().join("files"), PathBuf::from);
    if request["project"].is_null() {
        std::fs::create_dir_all(&project)?;
    }
    let options = Options {
        params: if given["params"].is_null() { json!({}) } else { given["params"].clone() },
        caps: allow.filter_map(|name| Cap::parse(name.as_str()?)).fold(Caps::none(), Caps::with),
        project: Some(project),
        limits: json!({ "timeout_ms": given["timeout_ms"] }),
    };
    let builtin = if request["cmd"] == "run" {
        None
    } else {
        let name = given["name"].as_str().unwrap_or_default();
        let found = builtins::find(name);
        Some(found.ok_or_else(|| PyValueError::new_err(format!("there is no built-in script '{name}'")))?)
    };
    let fusion: Arc<dyn Host> = Arc::new(Fusion::new(py, objects, modules)?);
    // Python's lock is let go while the script computes, and taken back for each call into Fusion.
    let mut outcome = py.detach(|| match builtin {
        None => {
            let mut outcome = edit(&fusion, given["code"].as_str().unwrap_or_default(), &options);
            // Of a probe there is nothing left to look at afterwards, so its picture is taken here.
            if outcome["ok"] == true
                && let (Some(picture), Some(preview)) = (given.get("picture"), builtins::find("preview"))
            {
                let options = Options { params: picture.clone(), ..options.clone() };
                outcome["preview"] = execute(&fusion, Job::Builtin(preview), &options);
            }
            outcome
        }
        Some(builtin) => execute(&fusion, Job::Builtin(builtin), &options),
    });
    outcome["document"] = json!(document);
    let why = outcome["error"]["message"].as_str().and_then(|m| m.lines().next()).unwrap_or_default().to_owned();
    Ok((outcome["ok"] == true, why, outcome.to_string()))
}

#[pymodule]
fn _mahito(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Server>()?;
    m.add_function(wrap_pyfunction!(builtin_mode, m)?)?;
    m.add_function(wrap_pyfunction!(run, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
