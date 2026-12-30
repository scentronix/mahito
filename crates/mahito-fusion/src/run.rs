//! One script, or one of Mahito's own, on Fusion's API.

use std::path::PathBuf;
use std::sync::Arc;

use mahito_script::policy::{Cap, Caps};
use mahito_script::{Host, Job, Options, builtins, edit, execute};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{Value as Json, json};

use crate::host::Fusion;

pub struct Outcome {
    pub ok: bool,
    /// A line that says why not.
    pub why: String,
    /// All of it, as JSON.
    pub text: String,
}

/// Does what a `run` or `builtin` request asks. `objects` is what a script starts from, by name:
/// `app`, `design`, ... `modules` are the API's: `core`, `fusion`, `cam`. `document` is the name of
/// the document to report, if there is one.
pub fn run(
    request: &Json,
    objects: &Bound<'_, PyDict>,
    modules: &Bound<'_, PyDict>,
    document: Option<&str>,
) -> PyResult<Outcome> {
    let py = objects.py();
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
    Ok(Outcome { ok: outcome["ok"] == true, why, text: outcome.to_string() })
}
