//! Commands on Mahito's own documents, for which no other program has to run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};

use mahito_headless::{Headless, Project, written};
use mahito_model::doc::{Component, Import, ROOT, What};
use mahito_model::files::{Closed, Folder, digest};
use mahito_model::units::Units;
use mahito_model::{Document, Files, Model};
use mahito_script::{Host, Job, Options, builtins, edit, execute, policy};
use serde_json::{Map, Value as Json, json};

use crate::context::{Context, Remembered, picture, settle, unwrap};
use crate::diff::{self, Body, Change, Shapes, Side};
use crate::store::{self, Moment, Since, Store};
use crate::{Failure, compare, fusion, kept};

type Params = Map<String, Json>;

const IN_FUSION: &str = "Go on with this design in Fusion: `ma fusion run`, `ma fusion inspect`, ...";

fn model_error(e: mahito_model::ModelError) -> Failure {
    Failure::new(e.code, e.to_string())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl Context {
    /// Works a document out, unless it is remembered or kept.
    fn model(&self, path: &Path, text: &str) -> Result<Model, Failure> {
        let files = Files::new(Project::new(&self.project, path));
        // A document without imports need not be read to find what is remembered of it.
        let state = if text.contains("\"import\"") { files.state(&store::parse(path, text)?) } else { String::new() };
        let key = format!("{text}{state}");
        if let Some(model) = self.remembered().find(&key) {
            return Ok(model.with_files(files));
        }
        let model = match self.kept.as_ref().and_then(|folder| kept::read(folder, text, &state)) {
            Some(model) => model.with_files(files),
            None => {
                let model = Model::in_folder(store::parse(path, text)?, files).map_err(|e| {
                    model_error(e)
                        .hint("The document does not work out any more. If it was edited by hand, `ma undo` goes back.")
                })?;
                self.write(text, &state, &model);
                model
            }
        };
        self.remembered().add(key, model.clone());
        Ok(model)
    }

    /// Has a document that was changed ready for the next command, which goes by its text and its files.
    fn prepare_next(&self, model: &Model) {
        let (text, afresh) = (model.doc.to_json(), model.afresh());
        let state = model.files().state(&model.doc);
        if let Ok(afresh) = &afresh {
            self.write(&text, &state, afresh);
        }
        self.remembered().add(text + &state, afresh.unwrap_or_else(|_| model.clone()));
    }

    fn write(&self, text: &str, state: &str, model: &Model) {
        if let Some(folder) = &self.kept {
            kept::write(folder, text, state, model);
        }
    }

    fn remembered(&self) -> MutexGuard<'_, Remembered> {
        self.remembered.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn open(&self) -> Result<(PathBuf, Model), Failure> {
        let path = self.document()?;
        let text = std::fs::read_to_string(&path).map_err(store::cannot("read", &path))?;
        let model = self.model(&path, &text)?;
        Ok((path, model))
    }

    fn options(&self, params: Json) -> Options {
        Options { params, caps: self.caps(), project: Some(self.project.clone()), limits: Json::Null }
    }

    fn builtin(&self, model: &Model, name: &str, params: Json, document: &str) -> Result<Json, Failure> {
        self.builtin_on(Arc::new(Headless::new(model.clone(), true)), name, params, document)
    }

    fn builtin_on(&self, host: Arc<Headless>, name: &str, params: Json, document: &str) -> Result<Json, Failure> {
        let host: Arc<dyn Host> = host;
        let builtin = builtins::find(name).ok_or_else(|| Failure::new("INTERNAL", format!("There is no '{name}'.")))?;
        unwrap(execute(&host, Job::Builtin(builtin), &self.options(params)), document)
    }

    fn preview(&self, model: &Model, params: &Params, path: &Path) -> Result<Json, Failure> {
        self.preview_on(Arc::new(Headless::new(model.clone(), true)), params, path, "")
    }

    /// `of` tells the file from that of another kind of picture.
    fn preview_on(&self, host: Arc<Headless>, params: &Params, path: &Path, of: &str) -> Result<Json, Failure> {
        store::workspace(&self.project, "previews")?;
        let params = picture(self, params, &format!("{}{of}", store::stem(path)));
        self.builtin_on(host, "preview", Json::Object(params), &name_of(path))
    }
}

pub fn perform(context: &Context, name: &str, params: Params) -> Result<Json, Failure> {
    let steps = || params.get("steps").and_then(Json::as_i64).unwrap_or(1);
    match name {
        "status" => status(context),
        "new" => new(context, &params),
        "run" => run(context, &params),
        "import" => import(context, params["file"].as_str().unwrap_or_default()),
        "inspect" => {
            let (path, model) = context.open()?;
            let mut out = context.builtin(&model, name, Json::Object(params), &name_of(&path))?;
            // Whoever asks may not have seen the import.
            if out.get("summary").is_some() {
                tell_left_out(&model, &mut out["summary"], |_, _| true);
            }
            // Fusion's API has no word for the file a component is from.
            for component in out.pointer_mut("/components/items").and_then(Json::as_array_mut).into_iter().flatten() {
                let whose = model.doc.components.iter().find(|c| component["name"] == c.name);
                if let Some((_, import)) = whose.and_then(|c| model.doc.imports().find(|(id, _)| *id == c.id)) {
                    component["file"] = json!(import.file);
                    let left_out = model.files().left_out(import);
                    if !left_out.is_empty() {
                        component["left_out"] = json!(left_out);
                    }
                }
            }
            Ok(out)
        }
        "export" => {
            let (path, model) = context.open()?;
            let mut out = context.builtin(&model, name, Json::Object(params), &name_of(&path))?;
            let suppliers = suppliers(&model, out["component"].as_str().unwrap_or_default());
            if !suppliers.is_empty() {
                out["suppliers"] = json!(suppliers);
            }
            Ok(out)
        }
        "undo" => travel(context, -steps()),
        "redo" => travel(context, steps()),
        "history" => {
            let path = context.document()?;
            Ok(json!({ "document": name_of(&path), "steps": Store::open(&path)?.history()? }))
        }
        "diff" => diff(context, &params),
        "push" => push(context),
        "pull" => pull(context, params.get("overwrite") == Some(&json!(true))),
        "verify" => verify(context),
        "preview" => {
            let (path, model) = context.open()?;
            context.preview(&model, &params, &path)
        }
        _ => {
            let (path, model) = context.open()?;
            context.builtin(&model, name, Json::Object(params), &name_of(&path))
        }
    }
}

fn status(context: &Context) -> Result<Json, Failure> {
    let documents = store::documents(&context.project);
    let brief = Context { wait_ms: Some(1500), ..context.clone() };
    let fusion = match fusion::ask(&brief, "status", json!({})) {
        Ok(status) => json!({
            "running": true, "version": status["fusion"], "responsive": status["responsive"],
            "documents": status["documents"].as_array().map_or(0, Vec::len),
        }),
        Err(e) => json!({ "running": false, "reason": e.message }),
    };
    Ok(json!({
        "mahito": env!("CARGO_PKG_VERSION"),
        "project": context.project,
        "documents": documents.iter().map(|p| name_of(p)).collect::<Vec<_>>(),
        "document": context.document().ok().map(|p| name_of(&p)),
        "fusion": fusion,
    }))
}

fn new(context: &Context, params: &Params) -> Result<Json, Failure> {
    let path = store::with_ending(&context.inside(params["file"].as_str().unwrap_or_default())?);
    if path.exists() {
        return Err(Failure::new("BAD_PARAMS", format!("{} is there already.", path.display())));
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(store::cannot("made", folder))?;
    }
    let units = params.get("units").and_then(Json::as_str).and_then(Units::parse).unwrap_or(Units::Millimetres);
    Store::open(&path)?.save(&Document::new(&store::stem(&path), units), "new")?;
    Ok(json!({ "document": name_of(&path), "path": path, "units": units.symbol() }))
}

fn run(context: &Context, params: &Params) -> Result<Json, Failure> {
    let flag = |name: &str| params.get(name) == Some(&json!(true));
    let (code, probe) = (params["code"].as_str().unwrap_or_default(), flag("probe"));
    let path = context.document()?;
    let mut store = if probe { None } else { Some(Store::open(&path)?) }; // held until the result is written
    let text = std::fs::read_to_string(&path).map_err(store::cannot("read", &path))?;
    let model = context.model(&path, &text)?;
    let before: Vec<String> = model.doc.imports().map(|(component, _)| component.to_owned()).collect();
    let headless = Arc::new(Headless::new(model, true));
    let host: Arc<dyn Host> = headless.clone();
    let mut options = context.options(params.get("params").cloned().unwrap_or(json!({})));
    options.limits = json!({ "timeout_ms": params.get("timeout_ms") });
    let mut out = settle(edit(&host, code, &options), &name_of(&path), probe, true)?;
    let model = headless.model();
    // By the component: the file of one that was there can be another now.
    let new = |component: &str, _: &Import| !before.iter().any(|known| known == component);
    tell_left_out(&model, &mut out, new);
    if let Some(store) = &mut store
        && headless.modified()
    {
        let first = code.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        let label = context.label.clone().unwrap_or_else(|| first.chars().take(60).collect());
        keep_out(context, &path, &model.doc, &mut out, |c, import| import.supplier.is_some() && new(c, import))?;
        out["step"] = json!(store.save(&model.doc, &label)?);
        context.prepare_next(&model);
    }
    if flag("preview") {
        let view = params.iter().filter(|(k, _)| *k == "view").map(|(k, v)| (k.clone(), v.clone())).collect();
        out["preview"] = context.preview(&model, &view, &path)?;
    }
    Ok(out)
}

/// Imports a STEP file, and first copies one from outside the project beside the document.
fn import(context: &Context, given: &str) -> Result<Json, Failure> {
    let document = context.document()?;
    let mut file = context.inside(given).map_err(|e| e.hint("With --allow fs it is copied beside the document."))?;
    let mut copied = None;
    if policy::inside(&file, &context.project).is_err() {
        let beside = document.with_file_name(file.file_name().unwrap_or_default());
        let read = |path: &Path| match path.is_file() {
            true => std::fs::read(path).map_err(store::cannot("read", path)),
            false => Err(Failure::new("FILE_ERROR", format!("{} is not a file.", path.display()))),
        };
        let bytes = read(&file)?;
        if !beside.exists() {
            store::write(&beside, &bytes)?;
            copied = Some(beside.clone());
        } else if read(&beside)? != bytes {
            let message = format!("Another {} is beside the document already.", name_of(&beside));
            return Err(Failure::new("BAD_PARAMS", message).hint("Give one of the two another name."));
        }
        file = beside;
    }
    const SCRIPT: &str = "const all = app.importManager
        const { component } = all.importToTarget2(all.createSTEPImportOptions(ma.params.file), root).item(0)
        return { component: component.name, part_number: component.partNumber, description: component.description,
          bodies: component.bRepBodies.toArray().map((b) => b.name) }";
    let label = context.label.clone().or_else(|| Some(format!("import {}", name_of(&file))));
    let params = json!({ "code": SCRIPT, "params": { "file": file } });
    let done = run(&Context { label, ..context.clone() }, params.as_object().unwrap_or(&Map::new()));
    if let (Err(_), Some(copy)) = (&done, copied) {
        let _ = std::fs::remove_file(copy);
    }
    let mut out = done?;
    if let Json::Object(told) = out["result"].take()
        && let Some(out) = out.as_object_mut()
    {
        out.retain(|key, _| !["result", "logs", "stats"].contains(&key.as_str()));
        out.extend(told);
    }
    Ok(out)
}

/// The parts in a component that are made from a file of a supplier.
fn suppliers(model: &Model, component: &str) -> Vec<Json> {
    let doc = &model.doc;
    let mut inside: Vec<&str> = doc.components.iter().filter(|c| c.name == component).map(|c| c.id.as_str()).collect();
    let mut i = 0;
    while let Some(&at) = inside.get(i) {
        for feature in doc.timeline.iter().filter(|f| f.component == at) {
            if let What::Occurrence(o) = &feature.what
                && !inside.contains(&o.places.as_str())
            {
                inside.push(&o.places);
            }
        }
        i += 1;
    }
    let there = |id: &str| inside.contains(&id) && model.bodies().iter().any(|b| b.component == id);
    let of = |(id, import): (&str, &Import)| {
        let component = doc.component(id)?;
        let supplier = import.supplier.as_ref().filter(|_| there(id))?;
        Some(json!({ "component": component.name, "part_number": component.part_number, "supplier": supplier }))
    };
    doc.imports().filter_map(of).collect()
}

fn travel(context: &Context, steps: i64) -> Result<Json, Failure> {
    let path = context.document()?;
    let mut store = Store::open(&path)?;
    let digest = |text: Result<String, Failure>| {
        let model = context.model(&path, &text?)?;
        context.builtin(&model, "digest", json!({}), "")
    };
    let before = digest(store.text()); // which may not work out: that is what undo is for
    let done = store.travel(steps)?;
    let mut out = json!({ "document": name_of(&path), "steps": done });
    let model = match store.text().and_then(|text| context.model(&path, &text)) {
        Ok(model) => model,
        // From one broken state to another: there is more to undo, and no features to tell of.
        Err(e) if before.is_err() => {
            out["issues"] = json!([{ "state": "error", "message": e.message }]);
            return Ok(out);
        }
        Err(e) => return Err(e),
    };
    let known = before.is_ok();
    let mut after = context.builtin(&model, "changes", json!({ "before": before.ok() }), "")?;
    if known {
        out["changed"] = after["changed"].take();
    }
    out["issues"] = after["issues"].take();
    Ok(out)
}

/// A state of the document worked out, or why it cannot be.
fn worked_out(context: &Context, path: &Path, moment: Moment) -> (Side, Option<Arc<Headless>>) {
    let mut told = json!({ "step": moment.step, "what": moment.what });
    let made = context.model(path, &moment.text).and_then(|model| {
        let host = Arc::new(Headless::new(model.clone(), true));
        let mut measured = context.builtin_on(host.clone(), "measure", json!({ "each_face": true }), "")?;
        let (bodies, issues) = (Body::all(host.bodies()?, measured["bodies"].take()), measured["issues"].take());
        Ok((Shapes { model, bodies, issues }, host))
    });
    let (shapes, host) = match made {
        Ok((shapes, host)) => (Ok(shapes), Some(host)),
        Err(e) => {
            told["problem"] = json!(e.message);
            (Err(e.message), None)
        }
    };
    let doc = match &shapes {
        Ok(shapes) => Some(shapes.model.doc.clone()),
        Err(_) => store::parse(path, &moment.text).ok(),
    };
    (Side { told, doc, shapes }, host)
}

fn diff(context: &Context, params: &Params) -> Result<Json, Failure> {
    let path = context.document()?;
    let step = |name: &str| params.get(name).and_then(Json::as_u64);
    let ([before, after], pulled) = Store::open(&path)?.moments(step("from"), step("to"))?;
    let (before, _) = worked_out(context, &path, before);
    let (after, host) = worked_out(context, &path, after);
    // Whoever says from where, or where to, wants one.
    let pictured =
        params.get("preview") == Some(&json!(true)) || ["view", "out"].iter().any(|k| params.contains_key(*k));
    let (mut out, change) = diff::compare(&before, &after, pulled, pictured);
    out["document"] = json!(name_of(&path));
    if pictured {
        out["preview"] = match (host, change) {
            (Some(host), Some(Change { added, removed })) => {
                host.show_change(added, removed);
                let wanted = params.iter().filter(|(k, _)| ["view", "out"].contains(&k.as_str()));
                let wanted = wanted.map(|(k, v)| (k.clone(), v.clone())).collect();
                context.preview_on(host, &wanted, &path, "-diff")?
            }
            _ => json!({ "problem": "There is no picture, because one of the two steps could not be worked out." }),
        };
    }
    Ok(out)
}

// --- to Fusion and back --------------------------------------------------------------------------

/// Measures the document here and the session's design in Fusion, and adds what differs to `out`.
fn compare_with_fusion(context: &Context, model: &Model, out: &mut Json) -> Result<(), Failure> {
    let ours = context.builtin(model, "measure", json!({ "each_face": true }), "")?;
    let theirs = fusion::builtin(context, "measure", json!({ "each_face": true }))?;
    let (here, there) =
        (context.builtin(model, "threads", json!({}), "")?, fusion::builtin(context, "threads", json!({}))?);
    let (here, there) = (&here["threads"], &there["threads"]);
    let components = json!({ "what": ["components"], "limit": 10_000 });
    let parts =
        [context.builtin(model, "inspect", components.clone(), "")?, fusion::builtin(context, "inspect", components)?];
    let mut differences = compare::bodies(&ours["bodies"], &theirs["bodies"], &compare::widths(here, there));
    differences.extend(compare::threads(here, there));
    let (here, there) =
        (context.builtin(model, "construction", json!({}), "")?, fusion::builtin(context, "construction", json!({}))?);
    differences.extend(compare::construction(&here["construction"], &there["construction"]));
    let [here, there] = parts.each_ref().map(|told| &told["components"]["items"]);
    differences.extend(compare::parts(here, there));
    out["bodies"] = json!(ours["bodies"].as_array().map_or(0, Vec::len));
    out["same"] = json!(differences.is_empty());
    if !differences.is_empty() {
        out["differences"] = json!(differences);
    }
    Ok(())
}

fn push(context: &Context) -> Result<Json, Failure> {
    let path = context.document()?;
    let text = std::fs::read_to_string(&path).map_err(store::cannot("read", &path))?;
    let model = context.model(&path, &text)?;
    if let Some(issue) = model.first_issue() {
        return Err(Failure::new("MODEL_ERROR", format!("Not everything in the document works out. {issue}"))
            .hint("Mend, suppress or delete that feature first. `ma inspect issues` lists all there are."));
    }
    let outline = model.whole_outline().map_err(model_error)?;
    let session = context.session.clone().unwrap_or_else(|| store::stem(&path));
    let made = fusion::ask(context, "session.new", json!({ "name": session, "units": model.doc.units.symbol() }))?;
    let there = Context { session: Some(session.clone()), ..context.clone() };
    let stamp = json!({ "document": name_of(&path), "content": store::digest(&text) });
    let params = json!({ "outline": outline, "stamp": stamp });
    let pushed = fusion::builtin(&there, "push", params).map_err(|e| {
        let hint = format!("Nothing was kept: the design opened for it in Fusion ({}) is empty.", made["document"]);
        Failure { hint: Some(e.hint.as_ref().map_or(hint.clone(), |h| format!("{h} {hint}"))), ..e }
    })?;
    // The stamp says the same. If this cannot be written, a pull still knows what was pushed.
    let _ = Store::open(&path).and_then(|mut store| store.sync(&store::digest(&text), None));
    let mut out = json!({
        "document": name_of(&path), "session": session, "in_fusion": made["document"],
        "features": pushed["features"], "notes": pushed["notes"],
    });
    for (name, material) in model.asleep() {
        note(&mut out, format!("{name}: it is suppressed, and that it is made of {material} was left out"));
    }
    compare_with_fusion(&there, &model, &mut out)?;
    Ok(out)
}

/// Whether there is nothing in a document yet, as `ma new` leaves it.
fn is_empty(text: &str) -> bool {
    Document::from_json(text).is_ok_and(|doc| doc.timeline.is_empty() && doc.parameters.is_empty())
}

/// Stops a pull that would replace what is only in the document. `text` is what it would write, and
/// `out` its answer so far.
///
/// `known` says whether someone named the document, or the design is known to belong to it.
fn check_loss(
    store: &mut Store,
    path: &Path,
    known: bool,
    stamp: &Json,
    text: &str,
    out: &mut Json,
) -> Result<(), Failure> {
    let now = store.text()?;
    if now == text || is_empty(&now) {
        return Ok(());
    }
    if !known {
        let message = format!("{} is there already, and not known to be this design.", name_of(path));
        return Err(Failure::new("WOULD_OVERWRITE", message).hint(
            "Nothing was changed. Name the document to pull into with --document: this one or another. \
             `ma pull --overwrite` replaces this one whatever is in it, as a step `ma undo` takes back.",
        ));
    }
    let own = stamp["document"] == name_of(path).as_str();
    // What of this document is known to be in Fusion, in this design or another one.
    let (synced, pushed) = (store.synced().map(str::to_owned), stamp["content"].as_str());
    let known: Vec<&str> = synced.as_deref().into_iter().chain(pushed).collect();
    let (mut reasons, mut details) = (Vec::new(), json!({}));
    // An older `ma` did not note what it pushed. Only that is no reason to stop.
    let untold = own && known.is_empty();
    if !untold && !known.contains(&&*store::digest(&now)) {
        reasons.push(
            match (&synced, own) {
                (Some(_), _) => "It was changed since it was last pushed or pulled.",
                (None, true) => "It is not what was pushed to this design, and there is no record of a later pull.",
                (None, false) => "There is no record that it was ever pushed or pulled.",
            }
            .to_owned(),
        );
        match store.since(&known)? {
            Since::Steps(steps) => details["changes"] = json!(steps),
            Since::TakenBack(1) => reasons.push("The last step was taken back.".into()),
            Since::TakenBack(steps) => reasons.push(format!("The last {steps} steps were taken back.")),
            Since::Unknown if synced.is_some() || own => {
                reasons.push(
                    "What was pushed or pulled is no longer in its history, so what changed is not known.".into(),
                );
            }
            Since::Unknown => {}
        }
    }
    if out["same"] != true {
        reasons.push("What Mahito makes of the design is not the same shape as in Fusion.".into());
        details["differences"] = out["differences"].clone();
    }
    if !reasons.is_empty() {
        let message = format!("The pull would replace what is in {}. {}", name_of(path), reasons.join(" "));
        let failure = Failure::new("WOULD_OVERWRITE", message).hint(
            "Nothing was changed. To keep both, pull into another document with --document. `ma pull --overwrite` \
             replaces this one, as a step `ma undo` takes back.",
        );
        return Err(if details == json!({}) { failure } else { failure.details(details) });
    }
    if untold {
        note(
            out,
            format!(
                "The design was pushed by an older ma, which did not note what was in {}. If that was changed since, \
                 `ma undo` brings it back.",
                name_of(path)
            ),
        );
    }
    Ok(())
}

fn note(out: &mut Json, text: String) {
    if out["notes"].is_null() {
        out["notes"] = json!([]);
    }
    if let Some(notes) = out["notes"].as_array_mut() {
        notes.push(json!(text));
    }
}

/// The files of a design that is pulled: those the document was pushed with, and new ones for what was brought
/// in there. The new ones are only written once the pull goes through.
#[derive(Clone)]
struct Brought {
    project: Arc<Project>,
    new: BTreeMap<String, Vec<u8>>,
    /// All that are written from faces, also the ones that are there from an earlier pull.
    written: Vec<String>,
}

impl Folder for Brought {
    fn name(&self, path: &str) -> Result<String, Closed> {
        self.project.name(path)
    }

    fn read(&self, name: &str) -> Result<Vec<u8>, Closed> {
        self.new.get(name).map_or_else(|| self.project.read(name), |bytes| Ok(bytes.clone()))
    }
}

impl Brought {
    /// Gives every import in an outline a file, by its name from the document.
    fn of(outline: &mut Json, project: &Path, document: &Path) -> Result<Brought, Failure> {
        let own = Arc::new(Project::new(project, document));
        let mut out = Brought { project: own, new: BTreeMap::new(), written: Vec::new() };
        let components: Vec<Component> = serde_json::from_value(outline["components"].clone()).unwrap_or_default();
        for step in outline["timeline"].as_array_mut().into_iter().flatten().filter(|s| s["type"] == "import") {
            if let Some(file) = step["file"].as_str() {
                if Path::new(file).file_name().is_none() {
                    return Err(Failure::new(
                        "BAD_OUTLINE",
                        format!("The design says that a part is from the file {file:?}."),
                    ));
                }
                // Another document of the project can be in another folder than the one that was pushed.
                let is_it = |name: &String| out.read(name).is_ok_and(|bytes| step["sum"] == digest(&bytes));
                if !is_it(&file.to_owned())
                    && let Some(there) = out.name(file).ok().filter(is_it)
                {
                    step["file"] = json!(there);
                }
                continue;
            }
            let part = components.iter().find(|c| step["component"] == c.id);
            let part = part.ok_or_else(|| Failure::new("BAD_OUTLINE", "A base feature is in no component."))?;
            let bytes = written(&step["bodies"], part).map_err(|e| model_error(e).hint(IN_FUSION))?.into_bytes();
            let name = if part.id == ROOT { store::stem(document) } else { file_name(&part.name) };
            let names = std::iter::once(format!("{name}.step")).chain((2..).map(|n| format!("{name} ({n}).step")));
            for name in names {
                match out.read(&name) {
                    Ok(there) if there != bytes => continue,
                    Ok(_) => {}
                    Err(_) if document.with_file_name(&name).exists() => continue,
                    Err(_) => drop(out.new.insert(name.clone(), bytes.clone())),
                }
                (step["file"], step["sum"]) = (json!(name), json!(digest(&bytes)));
                out.written.push(name);
                break;
            }
        }
        Ok(out)
    }
}

/// A name as every system takes it for a file.
fn file_name(name: &str) -> String {
    let name: String = name.chars().map(|c| if r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    name.trim().to_owned()
}

/// Says what imports left out, by their file.
fn tell_left_out(model: &Model, out: &mut Json, which: impl Fn(&str, &Import) -> bool) {
    let mut told = Map::new();
    for (_, import) in model.doc.imports().filter(|(component, import)| which(component, import)) {
        let left_out = model.files().left_out(import);
        if !left_out.is_empty() {
            told.insert(import.file.clone(), json!(left_out));
        }
    }
    if !told.is_empty() {
        out["left_out"] = json!(told);
    }
}

/// Has version control leave out the files of imports that may not be passed on, and says which are new
/// there. Git is not asked whether it has one already: it runs what the settings of a project name.
fn keep_out(
    context: &Context,
    path: &Path,
    doc: &Document,
    out: &mut Json,
    which: impl Fn(&str, &Import) -> bool,
) -> Result<(), Failure> {
    // Whoever names a document answers for its folder.
    let folders = [&*context.project, path.parent().unwrap_or(path)];
    let mut ignored = BTreeSet::new();
    for (_, import) in doc.imports().filter(|(component, import)| which(component, import)) {
        if store::ignore(&path.with_file_name(&import.file), &folders)? {
            ignored.insert(&import.file);
        }
    }
    if !ignored.is_empty() {
        out["kept_out_of_git"] = json!(ignored);
        note(out, "A file that git already has stays in it until `git rm --cached` takes it out.".into());
    }
    Ok(())
}

fn pull(context: &Context, overwrite: bool) -> Result<Json, Failure> {
    let mut pulled = fusion::builtin(context, "pull", json!({}))?;
    let from = pulled["document"].as_str().unwrap_or_default().to_owned();
    let mut beyond: Vec<Json> = pulled["beyond"].as_array().cloned().unwrap_or_default();
    beyond.extend(mahito_model::exchange::beyond(&pulled["outline"]).into_iter().map(Json::from));
    if !beyond.is_empty() {
        let message = format!("{from} has {} features that Mahito's own modeller does not have.", beyond.len());
        return Err(Failure::new("NEEDS_FUSION", message).hint(IN_FUSION).details(json!({ "beyond": beyond })));
    }
    let stamp = pulled["stamp"].take();
    let pushed_from = stamp["document"].as_str();
    let stamped = store::documents(&context.project).into_iter().find(|path| pushed_from == Some(&*name_of(path)));
    let by_name = context.document.is_none() && stamped.is_none();
    let lost = pushed_from.filter(|_| context.document.is_none() && stamped.is_none());
    let path = match (&context.document, stamped) {
        (Some(named), _) => store::with_ending(&context.project.join(named)),
        (None, Some(path)) => path,
        (None, None) => context.project.join(format!("{}.{}", file_name(&from), store::ENDING)),
    };
    // Whoever names a document answers for it, and a server has checked that already. This one the
    // design named, and it can be a link that leads out.
    if context.document.is_none() {
        context.inside(&path.to_string_lossy()).map_err(|e| {
            e.hint("It is a link that leads out of it. Name the document to pull into with --document.")
        })?;
    }
    let files = Brought::of(&mut pulled["outline"], &context.project, &path)?;
    let (mut model, more) = Model::from_outline_in(&pulled["outline"], Files::new(files.clone())).map_err(|e| {
        let hint = match e.code {
            "MISSING_FILE" => "The design was pushed with this file. Put it back as it was, and pull again.",
            _ => "The design was read, but Mahito's own modeller does not come to the same shape.",
        };
        model_error(e).hint(hint)
    })?;
    let mut notes = pulled["notes"].take();
    if let Some(list) = notes.as_array_mut() {
        list.extend(more.into_iter().map(Json::from));
    }
    let mut out = json!({ "document": name_of(&path), "path": path, "from": from, "notes": notes });
    if let Some(lost) = lost {
        note(&mut out, format!("The design was pushed from {lost}, which is not in this folder."));
    }
    compare_with_fusion(context, &model, &mut out)?;
    model.doc.name = store::stem(&path);
    let text = model.doc.to_json();
    let mut store = Store::open(&path)?; // held from the check until it is written
    let design = pulled["design"].as_str();
    if path.exists() {
        // Also with --overwrite: what is not a document, `ma undo` may not bring back.
        store::parse(&path, &store.text()?)?;
        if !overwrite {
            let known = !by_name || (design.is_some() && store.design() == design);
            check_loss(&mut store, &path, known, &stamp, &text, &mut out)?;
        }
    }
    // What Fusion had in it does not say whose it is, so it is not passed on either.
    let which = |_: &str, import: &Import| import.supplier.is_some() || files.written.contains(&import.file);
    keep_out(context, &path, &model.doc, &mut out, which)?;
    for (name, bytes) in &files.new {
        store::write(&path.with_file_name(name), bytes)?;
    }
    if !files.new.is_empty() {
        out["files"] = json!(files.new.keys().collect::<Vec<_>>());
    }
    out["features"] = json!(model.doc.timeline.len());
    out["step"] = json!(store.save_pulled(&model.doc, &from)?);
    store.sync(&store::digest(&text), design)?;
    context.prepare_next(&model);
    Ok(out)
}

fn verify(context: &Context) -> Result<Json, Failure> {
    let (path, model) = context.open()?;
    let mut out = json!({ "document": name_of(&path) });
    compare_with_fusion(context, &model, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLIDS: &str = "const solid = (draw, z, how, name) => {
      const s = root.sketches.add(root.xYConstructionPlane); draw(s.sketchCurves)
      const f = root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(z), how)
      if (name) f.bodies.item(0).name = name; return f }
    const box = (x, y, X, Y, z, how, name) =>
      solid((c) => c.sketchLines.addTwoPointRectangle(point(x, y, 0), point(X, Y, 0)), z, how, name)
    const cyl = (x, y, r, z, how, name) =>
      solid((c) => c.sketchCircles.addByCenterRadius(point(x, y, 0), r), z, how, name);
    const body = (name) => root.bRepBodies.itemByName(name)
    ";

    /// The answer about two scripts, one after the other, and how much of each colour is in its picture.
    fn painted(name: &str, scripts: [&str; 2]) -> (Json, [f64; 2]) {
        let project = std::env::temp_dir().join(format!("mahito-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&project).unwrap();
        let path = project.join("part.mahito");
        let context = Context { project: project.clone(), ..Context::default() };
        Store::open(&path).unwrap().save(&Document::new("part", Units::Millimetres), "new").unwrap();
        for script in scripts {
            let params = json!({ "code": format!("{SOLIDS}{script}") });
            run(&context, params.as_object().unwrap()).unwrap();
        }
        let ([before, after], pulled) = Store::open(&path).unwrap().moments(None, None).unwrap();
        let [before, after] = [before, after].map(|moment| worked_out(&context, &path, moment).0);
        let (told, change) = diff::compare(&before, &after, pulled, true);
        std::fs::remove_dir_all(project).unwrap();
        let change = change.unwrap();
        (told, [change.added, change.removed].map(|parts| parts.iter().map(|part| part.volume).sum()))
    }

    #[test]
    fn a_picture_colours_what_no_other_body_took_over() {
        const PIN: f64 = std::f64::consts::PI;
        for (name, scripts, wanted) in [
            // A pin in a block, by accident or not, is there.
            ("pin-in", ["box(0, 0, 6, 4, 1, 3, 'block')", "cyl(3, 2, 1, 1, 3, 'pin')"], [PIN, 0.0]),
            (
                "pin-to",
                [
                    "box(0, 0, 6, 4, 2, 3, 'block'); cyl(9, 2, 1, 1, 3, 'pin')",
                    "root.sketches.item(1).sketchCurves.sketchCircles.item(0).centerSketchPoint
                       .move(adsk.core.Vector3D.create(-6, 0, 0))",
                ],
                [PIN, PIN],
            ),
            (
                "pin-out",
                ["box(0, 0, 6, 4, 1, 3, 'block'); cyl(3, 2, 1, 1, 3, 'pin')", "root.features.item(1).deleteMe()"],
                [0.0, PIN],
            ),
            // Two that overlap are combined, and one is cut in two: there is as much as before.
            (
                "joined",
                [
                    "box(0, 0, 4, 4, 1, 3, 'block'); box(3, 1, 8, 3, 2, 3, 'bar')",
                    "const c = root.features.combineFeatures
                     c.add(c.createInput(body('block'), collection([body('bar')])))",
                ],
                [0.0, 0.0],
            ),
            ("cut", ["box(0, 0, 6, 4, 1, 3, 'block')", "box(2, -1, 3, 5, 1, 1)"], [0.0, 4.0]),
        ] {
            let (told, volumes) = painted(name, scripts);
            for (is, wanted) in volumes.into_iter().zip(wanted) {
                assert!((is - wanted).abs() < 1e-6, "{name}: {volumes:?} {told:#}");
            }
        }
    }

    /// An L in the place of a block that touches what is left of it along an edge.
    #[test]
    fn a_picture_says_what_it_leaves_out() {
        let (told, volumes) = painted(
            "left-out",
            [
                "box(1, 1, 2, 2, 1, 3, 'cube')",
                "root.features.item(0).deleteMe()
                 const s = root.sketches.add(root.xYConstructionPlane), l = s.sketchCurves.sketchLines
                 const at = [[0, 1], [1, 1], [1, 0], [2, 0], [2, 2], [0, 2]].map(([x, y]) => point(x, y, 0))
                 at.forEach((p, i) => l.addByTwoPoints(p, at[(i + 1) % 6]))
                 root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3).bodies.item(0).name = 'L'",
            ],
        );
        let added = &told["bodies"]["added"][0];
        assert_eq!((added["body"].as_str(), &added["volume_cm3"]), (Some("L"), &json!(3.0)), "{told:#}");
        assert!(added["problem"].as_str().unwrap().contains("touch itself along an edge"), "{told:#}");
        assert_eq!(volumes, [0.0, 0.0], "and the cube is in the L");
    }

    /// What `A` lost cannot be worked out, so nor can it be said that `B` is made of it.
    #[test]
    fn a_picture_leaves_out_what_may_come_from_another_body() {
        let (told, volumes) = painted(
            "may-come",
            [
                "box(0, 0, 2, 2, 1, 3, 'A'); box(1, 1, 3, 3, 1, 1); box(5, 0, 6, 1, 1, 3, 'C')",
                "box(1, -1, 3, 3, 1, 1); box(-1, 1, 3, 3, 1, 1); box(1, 0, 2, 1, 1, 3, 'B')
                 box(1, 5, 2, 6, 1, 3, 'D'); box(0, -1, 1, 0, 1, 3, 'E')",
            ],
        );
        let problem = |list: &str, i: usize| told["bodies"][list][i]["problem"].as_str().unwrap_or_default().to_owned();
        assert!(problem("changed", 0).contains("touch itself along an edge"), "{told:#}");
        assert!(problem("added", 0).contains("in the same place as A"), "{told:#}");
        // `D` lies apart, and `E` only has a side against it.
        assert_eq!([problem("added", 1), problem("added", 2)], ["", ""]);
        assert!((volumes[0] - 2.0).abs() < 1e-9 && volumes[1] == 0.0, "{volumes:?}");
    }
}
