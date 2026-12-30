//! Commands on Mahito's own documents, for which no other program has to run.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mahito_headless::Headless;
use mahito_model::units::Units;
use mahito_model::{Document, Model};
use mahito_script::{Host, Job, Options, builtins, edit, execute};
use serde_json::{Map, Value as Json, json};

use crate::context::{Context, picture, settle, unwrap};
use crate::store::{self, Since, Store};
use crate::{Failure, compare, fusion};

type Params = Map<String, Json>;

fn model_error(e: mahito_model::ModelError) -> Failure {
    Failure::new(e.code, e.to_string())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl Context {
    /// Works a document out, unless that was done for the last command.
    fn model(&self, path: &Path, text: &str) -> Result<Model, Failure> {
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((known, model)) = cache.as_ref()
            && known == text
        {
            return Ok(model.clone());
        }
        let model = Model::new(store::parse(path, text)?).map_err(|e| {
            model_error(e)
                .hint("The document does not work out any more. If it was edited by hand, `ma undo` goes back.")
        })?;
        *cache = Some((text.to_owned(), model.clone()));
        Ok(model)
    }

    fn remember(&self, model: &Model) {
        *self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some((model.doc.to_json(), model.clone()));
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
        let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), true));
        let builtin = builtins::find(name).ok_or_else(|| Failure::new("INTERNAL", format!("There is no '{name}'.")))?;
        unwrap(execute(&host, Job::Builtin(builtin), &self.options(params)), document)
    }

    fn preview(&self, model: &Model, params: &Params, path: &Path) -> Result<Json, Failure> {
        store::workspace(&self.project, "previews")?;
        self.builtin(model, "preview", Json::Object(picture(self, params, &store::stem(path))), &name_of(path))
    }
}

pub fn perform(context: &Context, name: &str, params: Params) -> Result<Json, Failure> {
    let steps = || params.get("steps").and_then(Json::as_i64).unwrap_or(1);
    match name {
        "status" => status(context),
        "new" => new(context, &params),
        "run" => run(context, &params),
        "undo" => travel(context, -steps()),
        "redo" => travel(context, steps()),
        "history" => {
            let path = context.document()?;
            Ok(json!({ "document": name_of(&path), "steps": Store::open(&path)?.history()? }))
        }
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
    let headless = Arc::new(Headless::new(context.model(&path, &text)?, true));
    let host: Arc<dyn Host> = headless.clone();
    let mut options = context.options(params.get("params").cloned().unwrap_or(json!({})));
    options.limits = json!({ "timeout_ms": params.get("timeout_ms") });
    let mut out = settle(edit(&host, code, &options), &name_of(&path), probe, true)?;
    let model = headless.model();
    if let Some(store) = &mut store
        && headless.modified()
    {
        let first = code.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        let label = context.label.clone().unwrap_or_else(|| first.chars().take(60).collect());
        out["step"] = json!(store.save(&model.doc, &label)?);
        context.remember(&model);
    }
    if flag("preview") {
        let view = params.iter().filter(|(k, _)| *k == "view").map(|(k, v)| (k.clone(), v.clone())).collect();
        out["preview"] = context.preview(&model, &view, &path)?;
    }
    Ok(out)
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

// --- to Fusion and back --------------------------------------------------------------------------

/// Measures the document here and the session's design in Fusion, and adds what differs to `out`.
fn compare_with_fusion(context: &Context, model: &Model, out: &mut Json) -> Result<(), Failure> {
    let ours = context.builtin(model, "measure", json!({ "each_face": true }), "")?;
    let theirs = fusion::builtin(context, "measure", json!({ "each_face": true }))?;
    let differences = compare::bodies(&ours["bodies"], &theirs["bodies"]);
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
    let session = context.session.clone().unwrap_or_else(|| store::stem(&path));
    let made = fusion::ask(context, "session.new", json!({ "name": session, "units": model.doc.units.symbol() }))?;
    let there = Context { session: Some(session.clone()), ..context.clone() };
    let stamp = json!({ "document": name_of(&path), "content": store::digest(&text) });
    let params = json!({ "outline": model.outline(), "stamp": stamp });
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
    if let Some(notes) = out["notes"].as_array_mut() {
        notes.push(json!(text));
    }
}

fn pull(context: &Context, overwrite: bool) -> Result<Json, Failure> {
    let mut pulled = fusion::builtin(context, "pull", json!({}))?;
    let from = pulled["document"].as_str().unwrap_or_default().to_owned();
    if let Some(beyond) = pulled["beyond"].as_array().filter(|list| !list.is_empty()) {
        let message = format!("{from} has {} features that Mahito's own modeller does not have.", beyond.len());
        return Err(Failure::new("NEEDS_FUSION", message)
            .hint("Go on with this design in Fusion: `ma fusion run`, `ma fusion inspect`, ...")
            .details(json!({ "beyond": beyond })));
    }
    let (mut model, more) = Model::from_outline(&pulled["outline"]).map_err(|e| {
        model_error(e).hint("The design was read, but Mahito's own modeller does not come to the same shape.")
    })?;
    let mut notes = pulled["notes"].take();
    if let Some(list) = notes.as_array_mut() {
        list.extend(more.into_iter().map(Json::from));
    }

    let stamp = pulled["stamp"].take();
    let pushed_from = stamp["document"].as_str();
    let stamped = store::documents(&context.project).into_iter().find(|path| pushed_from == Some(&*name_of(path)));
    let by_name = context.document.is_none() && stamped.is_none();
    let lost = pushed_from.filter(|_| context.document.is_none() && stamped.is_none());
    let path = match (&context.document, stamped) {
        (Some(named), _) => store::with_ending(&context.project.join(named)),
        (None, Some(path)) => path,
        (None, None) => {
            let name: String = from.chars().map(|c| if r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
            context.project.join(format!("{}.{}", name.trim(), store::ENDING))
        }
    };
    // Whoever names a document answers for it, and a server has checked that already. This one the
    // design named, and it can be a link that leads out.
    if context.document.is_none() {
        context.inside(&path.to_string_lossy()).map_err(|e| {
            e.hint("It is a link that leads out of it. Name the document to pull into with --document.")
        })?;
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
    out["features"] = json!(model.doc.timeline.len());
    out["step"] = json!(store.save(&model.doc, &format!("pulled from {from} in Fusion"))?);
    store.sync(&store::digest(&text), design)?;
    Ok(out)
}

fn verify(context: &Context) -> Result<Json, Failure> {
    let (path, model) = context.open()?;
    let mut out = json!({ "document": name_of(&path) });
    compare_with_fusion(context, &model, &mut out)?;
    Ok(out)
}
