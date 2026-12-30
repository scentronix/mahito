//! Commands on the design that is open in Fusion, by way of the add-in there.

use std::path::Path;

use mahito_link::{Endpoint, Request, send};
use serde_json::{Map, Value as Json, json};

use crate::context::{Context, picture, settle, unwrap};
use crate::store::{cannot, workspace, write};
use crate::{Failure, fusion};

type Params = Map<String, Json>;

/// Asks the add-in one thing.
pub fn ask(context: &Context, cmd: &str, params: Json) -> Result<Json, Failure> {
    let endpoint = Endpoint::find()?;
    let request = Request {
        cmd: cmd.to_owned(),
        params,
        session: context.session.clone(),
        // Elsewhere this folder means nothing: the add-in keeps files in one of its own there.
        project: endpoint.local.then(|| context.project.to_string_lossy().into_owned()),
        allow: context.allow.clone(),
        force: context.force,
        wait_ms: context.wait_ms,
    };
    send(&endpoint, &request)
}

/// Runs one of Mahito's own scripts in Fusion.
pub fn builtin(context: &Context, name: &str, params: Json) -> Result<Json, Failure> {
    // One that has a time of its own to keep reports running out of it better than the engine.
    let timeout = params["timeout_ms"].as_u64().map_or(900_000, |ms| ms + 10_000);
    let outcome = ask(context, "builtin", json!({ "name": name, "params": params, "timeout_ms": timeout }))?;
    let document = outcome["document"].as_str().unwrap_or_default().to_owned();
    unwrap(outcome, &document)
}

pub fn perform(context: &Context, name: &str, params: Params) -> Result<Json, Failure> {
    // Told before anything runs: a script that ran is not to end in a picture that cannot be had.
    let pictured = name == "preview" || params.get("preview") == Some(&json!(true));
    if pictured && params.get("view") == Some(&json!("all")) {
        return Err(Failure::new("BAD_PARAMS", "Fusion takes a picture of one view at a time.")
            .hint("Take front, top, right and iso one after another. `ma preview --view all` has them in one."));
    }
    match name {
        "run" => run(context, params),
        "preview" => preview(context, &params, context.session.as_deref().unwrap_or("fusion")),
        "status" | "undo" | "redo" | "session.new" | "session.attach" | "session.close" => {
            ask(context, name, Json::Object(params))
        }
        "snapshot.save" => save(context, &params),
        "snapshot.list" => {
            let mut list = snapshots(context)?;
            list.reverse();
            Ok(json!({ "snapshots": list }))
        }
        "snapshot.restore" => restore(context, params["name"].as_str().unwrap_or_default()),
        _ => builtin(context, name, Json::Object(params)),
    }
}

fn run(context: &Context, mut params: Params) -> Result<Json, Failure> {
    let wants = params.remove("preview") == Some(json!(true));
    let view: Params = params.remove("view").map(|view| ("view".to_owned(), view)).into_iter().collect();
    let probe = params.get("probe") == Some(&json!(true));
    let atomic = params.get("atomic") != Some(&json!(false));
    if probe && !atomic {
        return Err(Failure::new("BAD_PARAMS", "Only a run that is one step can be a probe, which throws it away."));
    }
    let name = context.session.as_deref().unwrap_or("fusion");
    if wants && probe {
        workspace(&context.project, "previews")?;
        params.insert("picture".into(), Json::Object(picture(context, &view, name)));
    }
    let mut outcome = ask(context, "run", Json::Object(params))?;
    let document = outcome["document"].as_str().unwrap_or_default().to_owned();
    let picture = outcome["preview"].take();
    let mut out = settle(outcome, &document, probe, atomic)?;
    if wants {
        out["preview"] = if probe { unwrap(picture, &document)? } else { preview(context, &view, name)? };
    }
    Ok(out)
}

fn preview(context: &Context, params: &Params, name: &str) -> Result<Json, Failure> {
    workspace(&context.project, "previews")?;
    let given = |names: [&str; 2]| names.iter().any(|name| params.contains_key(*name));
    let script = if given(["setup", "operation"]) {
        "preview.toolpaths"
    } else if given(["component", "body"]) {
        "preview.alone"
    } else {
        "preview"
    };
    fusion::builtin(context, script, Json::Object(picture(context, params, name)))
}

// --- snapshots -----------------------------------------------------------------------------------

const FOLDER: &str = "snapshots";

/// The snapshots of the project, oldest first. One whose file is gone is gone.
fn snapshots(context: &Context) -> Result<Vec<Json>, Failure> {
    let index = workspace(&context.project, FOLDER)?.join("index.json");
    let list: Vec<Json> =
        std::fs::read(index).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    let here = Endpoint::find().map_or(true, |endpoint| endpoint.local);
    let kept = |entry: &Json| !here || context.project.join(entry["file"].as_str().unwrap_or_default()).is_file();
    Ok(list.into_iter().filter(kept).collect())
}

fn save(context: &Context, params: &Params) -> Result<Json, Failure> {
    let mut list = snapshots(context)?;
    let name = params.get("name").and_then(Json::as_str).unwrap_or_default();
    let time = mahito_script::now();
    let mut id = time.replace([':', '-'], "").replace('T', "-");
    while list.iter().any(|entry| entry["id"] == id.as_str()) {
        id.push('b'); // two within a second
    }
    let safe: String = name.chars().filter(|c| c.is_alphanumeric() || "-_ ".contains(*c)).take(40).collect();
    let ending = if safe.is_empty() { String::new() } else { format!("-{}", safe.replace(' ', "-")) };
    let file = format!(".mahito/{FOLDER}/{id}{ending}.f3d");
    let written = builtin(context, "export", json!({ "out": file, "format": "f3d" }))?;
    let entry = json!({
        "id": id, "name": params.get("name"), "note": params.get("note"), "time": time,
        "document": written["document"], "file": file, "bytes": written["bytes"],
    });
    list.push(entry.clone());
    let index = context.project.join(".mahito").join(FOLDER).join("index.json");
    write(&index, format!("{:#}\n", json!(list)).as_bytes())?;
    Ok(entry)
}

fn restore(context: &Context, wanted: &str) -> Result<Json, Failure> {
    let list = snapshots(context)?;
    let found = if wanted == "latest" {
        list.last()
    } else {
        let is = |key: &'static str| list.iter().rev().find(move |entry| entry[key] == wanted);
        is("id").or_else(|| is("name"))
    };
    let Some(entry) = found else {
        let known = list.iter().rev().take(12).map(|e| e["name"].as_str().or(e["id"].as_str()).unwrap_or_default());
        let known = known.collect::<Vec<_>>().join(", ");
        return Err(Failure::new("BAD_PARAMS", format!("There is no snapshot '{wanted}'."))
            .hint(if known.is_empty() { "There are none yet.".to_owned() } else { format!("There are: {known}.") }));
    };
    let opened = builtin(context, "restore", json!({ "file": entry["file"] }))?;
    Ok(json!({ "restored": entry["id"], "name": entry["name"], "time": entry["time"], "document": opened["document"] }))
}

/// Reads a script for the command line: from a file, or from standard input as `-`.
pub fn read_script(path: &str) -> Result<String, Failure> {
    if path == "-" {
        return std::io::read_to_string(std::io::stdin()).map_err(cannot("read", Path::new("standard input")));
    }
    std::fs::read_to_string(path).map_err(cannot("read", Path::new(path)))
}
