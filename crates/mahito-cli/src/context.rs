//! What a command needs to know about how `ma` was started, and the one way to run a command.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mahito_model::Model;
use mahito_script::policy::{self, Cap, Caps};
use serde_json::{Map, Value as Json, json};

use crate::commands::{self, Place};
use crate::{Failure, document, fusion, store};

type Params = Map<String, Json>;

/// The most designs remembered, and how many bytes they may take together.
const DESIGNS: usize = 8;
const TOGETHER: usize = 256 << 20;

/// The designs used last, by their text and with the latest at the end: a server that is asked one
/// thing after another does not have to work out the same ones every time.
#[derive(Debug, Default)]
pub struct Remembered(Vec<(String, Model)>);

impl Remembered {
    pub fn find(&mut self, text: &str) -> Option<Model> {
        let at = self.0.iter().position(|(known, _)| known == text)?;
        let found = self.0.remove(at);
        self.0.push(found);
        self.0.last().map(|(_, model)| model.clone())
    }

    /// The latest stays, however large it is.
    pub fn add(&mut self, text: String, model: Model) {
        self.0.retain(|(known, _)| *known != text);
        self.0.push((text, model));
        let mut room = TOGETHER;
        let fits = |(_, model): &&(String, Model)| {
            let left = room.checked_sub(model.size());
            room = left.unwrap_or(0);
            left.is_some()
        };
        let many = self.0.iter().rev().take(DESIGNS).take_while(fits).count().max(1);
        self.0.drain(..self.0.len() - many);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The folder scripts may read and write files in, and where documents are looked for.
    pub project: PathBuf,
    pub document: Option<PathBuf>,
    pub session: Option<String>,
    pub allow: Vec<String>,
    pub force: bool,
    pub wait_ms: Option<u64>,
    /// What to call a script in the document's history.
    pub label: Option<String>,
    /// Whether pictures come back in the answer, for a caller that cannot open files.
    pub inline: bool,
    pub remembered: Arc<Mutex<Remembered>>,
    /// The folder with the designs that are worked out, or nowhere.
    pub kept: Option<PathBuf>,
}

impl Context {
    /// Runs a command, whoever asked for it.
    pub fn perform(&self, place: Place, name: &str, given: &Params) -> Result<Json, Failure> {
        let params = commands::find(place, name)?.check(place, given)?;
        match place {
            Place::Document => document::perform(self, name, params),
            Place::Fusion => fusion::perform(self, name, params),
        }
    }

    pub fn caps(&self) -> Caps {
        self.allow.iter().filter_map(|name| Cap::parse(name)).fold(Caps::none(), Caps::with)
    }

    /// The document meant: the one named, or the only one in the folder.
    pub fn document(&self) -> Result<PathBuf, Failure> {
        let missing = |message: String, hint: String| Err(Failure::new("NO_DOCUMENT", message).hint(hint));
        if let Some(named) = &self.document {
            let path = store::with_ending(&self.project.join(named));
            if path.is_file() {
                return Ok(path);
            }
            return missing(format!("There is no document {}.", path.display()), "`ma new <file>` makes one.".into());
        }
        let mut found = store::documents(&self.project);
        if found.len() > 1 {
            let names: Vec<String> = found.iter().map(|p| store::stem(p)).collect();
            let message = format!("There are {} documents in {}.", found.len(), self.project.display());
            return missing(message, format!("Name one with --document: {}.", names.join(", ")));
        }
        found.pop().map_or_else(
            || {
                missing(
                    format!("There is no document in {}.", self.project.display()),
                    "`ma new <file>` makes one. For the design open in Fusion, use `ma fusion ...`.".into(),
                )
            },
            Ok,
        )
    }

    /// A path inside the project folder, as scripts are held to.
    pub fn inside(&self, given: &str) -> Result<PathBuf, Failure> {
        policy::resolve_path(given, Some(&self.project), self.caps()).map_err(|_| {
            Failure::new(
                "OUTSIDE_PROJECT",
                format!("{given:?} is outside the project folder {}.", self.project.display()),
            )
            .hint("Use a path inside it, or start ma with another --project.")
        })
    }
}

/// The parameters of the picture that goes with a command, if one is wanted.
pub fn picture(context: &Context, params: &Params, name: &str) -> Params {
    let mut out: Params = params.iter().filter(|(k, _)| *k != "preview").map(|(k, v)| (k.clone(), v.clone())).collect();
    let given = |name: &str| params.get(name).and_then(Json::as_str);
    // A component and a body can have one name, and so can a setup and an operation.
    let kind = |kind: &str| given(kind).map(|name| format!("{kind}-{name}"));
    let (body, setup, operation) = (kind("body"), kind("setup"), kind("operation"));
    let view = given("view").unwrap_or("iso");
    let of = [Some(name), given("component"), body.as_deref(), setup.as_deref(), operation.as_deref(), Some(view)];
    let name = of.into_iter().flatten().collect::<Vec<_>>().join("-");
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { '-' }).collect();
    out.entry("out").or_insert_with(|| json!(format!(".mahito/previews/{safe}.png")));
    if context.inline {
        out.insert("inline".into(), json!(true));
    }
    out
}

/// Turns what the engine reports about a script into an answer or a failure.
pub fn settle(mut outcome: Json, document: &str, probe: bool, atomic: bool) -> Result<Json, Failure> {
    let mut take = |key: &str| outcome.get_mut(key).map(Json::take).unwrap_or_default();
    let mut extra = Map::new();
    for key in ["first_error", "truncated"] {
        let value = take(key);
        if !value.is_null() {
            extra.insert(key.into(), value);
        }
    }
    let (logs, stats) = (take("logs"), take("stats"));
    if take("ok") != true {
        let mut failure = Failure::from_json(&take("error"));
        failure.details["rolled_back"] = json!(atomic);
        for (key, value) in
            [("logs", logs), ("stats", stats)].into_iter().chain(extra.iter().map(|(k, v)| (&**k, v.clone())))
        {
            // Most often the first error is the one that ended the script.
            if value != json!([]) && !(key == "first_error" && value["message"] == json!(failure.message)) {
                failure.details[key] = value;
            }
        }
        if !atomic {
            let more = "It did not run as one step: what it changed before it failed is still in the design.";
            failure.hint = Some(failure.hint.map_or(more.to_owned(), |hint| format!("{hint} {more}")));
        }
        return Err(failure);
    }
    let mut out = json!({ "document": document, "result": take("result"), "logs": logs });
    out[if probe { "would_change" } else { "changed" }] = take("changed");
    out["issues"] = take("issues");
    out["stats"] = stats;
    for (key, value) in extra {
        out[key] = value;
    }
    Ok(out)
}

/// The result of one of Mahito's own scripts, with the document it is about.
pub fn unwrap(mut outcome: Json, document: &str) -> Result<Json, Failure> {
    if outcome["ok"] != true {
        return Err(Failure::from_json(&outcome["error"]));
    }
    let mut out = json!({ "document": document });
    match outcome["result"].take() {
        Json::Object(map) => {
            for (key, value) in map {
                out[key] = value;
            }
        }
        other => out["result"] = other,
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mahito_model::Document;
    use mahito_model::units::Units;

    #[test]
    fn the_designs_used_last_are_remembered() {
        let model = Model::new(Document::new("part", Units::Millimetres)).unwrap();
        let mut remembered = Remembered::default();
        for i in 0..DESIGNS {
            remembered.add(i.to_string(), model.clone());
        }
        assert!(remembered.find("0").is_some());
        remembered.add("one more".into(), model);
        assert!(remembered.find("1").is_none(), "the one that was not used the longest is gone");
        assert!(remembered.find("0").is_some() && remembered.find("one more").is_some());
        assert_eq!(remembered.0.len(), DESIGNS);
    }
}
