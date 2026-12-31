//! The add-in: Fusion's events, its commands, and which document is meant.
//!
//! A request reaches Fusion's main thread through a custom event. One that changes the design runs
//! inside a single Fusion command, which is what makes a script one step to undo and lets a failed
//! one roll back.

use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use mahito_link::{Failure, Server};
use mahito_script::builtins::{self, Mode};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyTuple, PyType};
use serde_json::{Value as Json, json};

use crate::run::{Outcome, run};

const EVENT: &str = "MahitoWake";
const COMMAND: &str = "MahitoStep";
/// What `ui.activeCommand` says when the person is not in the middle of anything.
const IDLE: [&str; 3] = ["SelectCommand", COMMAND, ""];
/// Mahito's own scripts that need no open document: they look at the API, or open one.
const ALONE: [&str; 3] = ["describe", "push.check", "restore"];
/// The attribute a document keeps the names of its sessions in, by its group and its name. It goes
/// where the document goes, also into an archive, and an undo leaves it alone.
const NAMES: (&str, &str) = ("Mahito", "sessions");
const UNITS: [(&str, &str); 5] =
    [("mm", "Millimeter"), ("cm", "Centimeter"), ("m", "Meter"), ("in", "Inch"), ("ft", "Foot")];

/// Why a request was not done.
enum Undone {
    /// It cannot be, for a reason the caller can act on.
    Refused(Failure),
    /// Something raised that was not to.
    Broke(PyErr),
}

impl From<Failure> for Undone {
    fn from(failure: Failure) -> Undone {
        Undone::Refused(failure)
    }
}

impl From<PyErr> for Undone {
    fn from(error: PyErr) -> Undone {
        Undone::Broke(error)
    }
}

type Got<T> = Result<T, Undone>;
type Object<'py> = Bound<'py, PyAny>;

/// A `run` or `builtin` request to do.
struct Task {
    request: Json,
    document: Option<Py<PyAny>>,
    /// The document's name from before the script, which may close it.
    name: Option<String>,
    /// Whether the changes stay.
    keep: bool,
}

/// What the running command has to do, and then what came of it.
#[derive(Default)]
struct Step {
    todo: Option<Task>,
    done: Option<PyResult<Outcome>>,
}

pub struct Addin {
    app: Py<PyAny>,
    modules: Py<PyDict>,
    server: OnceLock<Server>,
    definition: OnceLock<Py<PyAny>>,
    /// Those in use. A document has the names of its sessions as well, for after a restart.
    sessions: Mutex<BTreeMap<String, Py<PyAny>>>,
    step: Mutex<Step>,
    /// Fusion does not keep handlers alive.
    handlers: Mutex<Vec<Py<PyAny>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The items of one of Fusion's collections that are there: some hold holes.
fn each<'py>(collection: &Object<'py>) -> PyResult<Vec<Object<'py>>> {
    let count: usize = collection.getattr("count")?.extract()?;
    let items = (0..count).map(|i| collection.call_method1("item", (i,)));
    items.filter(|item| !item.as_ref().is_ok_and(Bound::is_none)).collect()
}

/// A property that may not apply: Fusion raises for what the document in front does not have.
fn ask<'py>(target: &Object<'py>, name: &str) -> Option<Object<'py>> {
    target.getattr(name).ok().filter(|value| !value.is_none())
}

fn text(target: &Object<'_>, name: &str) -> PyResult<String> {
    target.getattr(name)?.extract()
}

fn yes(target: &Object<'_>, name: &str) -> PyResult<bool> {
    target.getattr(name)?.is_truthy()
}

fn product<'py>(document: &Object<'py>, kind: &str) -> Option<Object<'py>> {
    // Raising is how Fusion says that the document has none.
    document.getattr("products").ok()?.call_method1("itemByProductType", (kind,)).ok().filter(|found| !found.is_none())
}

/// The attribute with the names of a document's sessions, if it has one.
fn names_attribute<'py>(document: &Object<'py>) -> Option<Object<'py>> {
    ask(document, "attributes")?.call_method1("itemByName", NAMES).ok().filter(|found| !found.is_none())
}

/// The names of the sessions that are written on a document.
fn names_on(document: &Object<'_>) -> Vec<String> {
    let written = names_attribute(document).and_then(|found| text(&found, "value").ok());
    written.and_then(|names| serde_json::from_str(&names).ok()).unwrap_or_default()
}

/// Writes them in place of those that were there.
fn write_names(document: &Object<'_>, names: &[String]) -> PyResult<()> {
    if !names.is_empty() {
        document.getattr("attributes")?.call_method1("add", (NAMES.0, NAMES.1, json!(names).to_string()))?;
    } else if let Some(old) = names_attribute(document) {
        old.call_method0("deleteMe")?;
    }
    Ok(())
}

/// How it went to write a session's name on its document only.
#[derive(Default)]
struct Written {
    /// The name was on a document before.
    known: bool,
    /// The document of the session did not take it.
    refused: bool,
    /// The others that did not let go of it.
    left: Vec<String>,
}

impl Addin {
    // --- starting and stopping -------------------------------------------------------------

    pub fn start(py: Python<'_>) -> PyResult<Arc<Addin>> {
        let adsk = py.import("adsk")?;
        let modules = PyDict::new(py);
        for name in ["core", "fusion", "cam"] {
            // There are Fusions without the Manufacture workspace.
            match py.import(format!("adsk.{name}")) {
                Ok(_) => modules.set_item(name, adsk.getattr(name)?)?,
                Err(_) if name == "cam" => {}
                Err(error) => return Err(error),
            }
        }
        let addin = Arc::new(Addin {
            app: adsk.getattr("core")?.getattr("Application")?.call_method0("get")?.unbind(),
            modules: modules.unbind(),
            server: OnceLock::new(),
            definition: OnceLock::new(),
            sessions: Mutex::default(),
            step: Mutex::default(),
            handlers: Mutex::default(),
        });
        match addin.listen(py) {
            Ok(()) => Ok(addin),
            Err(error) => {
                addin.stop(py);
                Err(error)
            }
        }
    }

    fn listen(self: &Arc<Self>, py: Python<'_>) -> PyResult<()> {
        let app = self.app.bind(py);
        let _ = app.call_method1("unregisterCustomEvent", (EVENT,)); // left by one that did not stop
        let event = app.call_method1("registerCustomEvent", (EVENT,))?;
        self.handle(&event, "CustomEventHandler", |addin, args| addin.tick(args.py()))?;

        let definitions = app.getattr("userInterface")?.getattr("commandDefinitions")?;
        let stale = definitions.call_method1("itemById", (COMMAND,))?;
        if !stale.is_none() {
            stale.call_method0("deleteMe")?;
        }
        let definition =
            definitions.call_method1("addButtonDefinition", (COMMAND, "Mahito", "One step of Mahito's."))?;
        let created = definition.getattr("commandCreated")?;
        let _ = self.definition.set(definition.unbind());
        self.handle(&created, "CommandCreatedEventHandler", |addin, args| {
            let mut handlers = lock(&addin.handlers);
            let ours = handlers.len().min(2);
            let over = handlers.split_off(ours); // those of commands that are over
            drop(handlers);
            drop(over);
            let execute = args.getattr("command")?.getattr("execute")?;
            addin.handle(&execute, "CommandEventHandler", Addin::execute)
        })?;

        let token: String = py.import("secrets")?.call_method1("token_urlsafe", (32,))?.extract()?;
        let waker = self.app.clone_ref(py);
        let wake = move || {
            Python::attach(|py| waker.call_method1(py, "fireCustomEvent", (EVENT, "")).map(drop))
                .map_err(|error| error.to_string())
        };
        let server = Server::start(&mahito_link::home(), &token, &text(app, "version")?, wake);
        let _ = self.server.set(server.map_err(PyRuntimeError::new_err)?);
        Ok(())
    }

    pub fn stop(&self, py: Python<'_>) {
        if let Some(server) = self.server.get() {
            py.detach(|| server.stop());
        }
        let _ = self.app.call_method1(py, "unregisterCustomEvent", (EVENT,));
        if let Some(definition) = self.definition.get().map(|definition| definition.bind(py))
            && yes(definition, "isValid").unwrap_or(false)
        {
            let _ = definition.call_method0("deleteMe");
        }
        let handlers = std::mem::take(&mut *lock(&self.handlers));
        drop(handlers);
    }

    /// Has `work` done at each `event`. Fusion calls `notify` of an object whose class extends the
    /// one it has for that event.
    fn handle(
        self: &Arc<Self>,
        event: &Object<'_>,
        base: &str,
        work: impl Fn(&Arc<Addin>, &Object<'_>) -> PyResult<()> + Send + Sync + 'static,
    ) -> PyResult<()> {
        let py = event.py();
        let addin = Arc::downgrade(self);
        let notify = PyCFunction::new_closure(py, Some(c"notify"), None, move |args, _| match addin.upgrade() {
            Some(addin) => work(&addin, &args.get_item(args.len().saturating_sub(1))?),
            None => Ok(()),
        })?;
        let members = PyDict::new(py);
        members.set_item("notify", notify)?;
        let base = self.modules.bind(py).as_any().get_item("core")?.getattr(base)?;
        let class = py.get_type::<PyType>().call1(("MahitoHandler", PyTuple::new(py, [base])?, members))?;
        let handler = class.call0()?;
        event.call_method1("add", (&handler,))?;
        lock(&self.handlers).push(handler.unbind());
        Ok(())
    }

    // --- one request at a time ---------------------------------------------------------------

    /// Does what waits, if anything does. Fusion calls this on its main thread.
    fn tick(&self, py: Python<'_>) -> PyResult<()> {
        let Some((server, (number, request))) = self.server.get().and_then(|s| Some((s, s.take()?))) else {
            return Ok(());
        };
        // A mistake of ours has to reach the caller, not Fusion's event loop.
        let mistake =
            |trace: String| Failure::new("INTERNAL", "Mahito made a mistake.").details(json!({ "traceback": trace }));
        let answer = match catch_unwind(AssertUnwindSafe(|| self.answer(py, &request))) {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(Undone::Refused(failure))) => Err(failure),
            Ok(Err(Undone::Broke(error))) => Err(mistake(trace(py, &error))),
            Err(panic) => Err(mistake(said(&*panic))),
        };
        server.finish(number, answer.map_err(|failure| failure.to_json().to_string()));
        Ok(())
    }

    /// The result of a request, as JSON text.
    fn answer(&self, py: Python<'_>, request: &Json) -> Got<String> {
        let params = &request["params"];
        let name = params["name"].as_str().unwrap_or_default();
        let command = request["cmd"].as_str().unwrap_or_default();
        let result = match command {
            "status" => self.status(py)?,
            "run" => {
                let mode = match (params["probe"] == true, params["atomic"] != false) {
                    (true, _) => Mode::Probe,
                    (_, true) => Mode::Edit,
                    _ => Mode::Direct,
                };
                return self.script(py, request, mode);
            }
            "builtin" => match builtins::find(name) {
                Some(builtin) => return self.script(py, request, builtin.mode),
                None => {
                    return Err(
                        Failure::new("UNKNOWN_COMMAND", format!("There is no built-in script '{name}'.")).into()
                    );
                }
            },
            "undo" => self.undo(py, request, "UndoCommand")?,
            "redo" => self.undo(py, request, "RedoCommand")?,
            "session.new" => self.session_new(py, request, name)?,
            "session.attach" => self.session_attach(py, request, name)?,
            "session.close" => {
                self.check_idle(py, request)?;
                let written = self.write_owner(py, name, None)?;
                if !written.left.is_empty() {
                    let left = written.left.join(", ");
                    let message = format!("Session '{name}' is not closed: its name is still on {left}.");
                    return Err(Failure::new("FUSION_ERROR", message)
                        .hint("Fusion did not let that document be changed. It may be read-only.")
                        .into());
                }
                let held = lock(&self.sessions).remove(name);
                if !written.known && held.is_none() {
                    return Err(self.no_session(py, name)?.into());
                }
                json!({ "closed": name })
            }
            _ => return Err(Failure::new("UNKNOWN_COMMAND", format!("There is no command '{command}'.")).into()),
        };
        Ok(result.to_string())
    }

    /// The command the person is in the middle of, if there is one.
    fn user_command(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let active = ask(&self.app.bind(py).getattr("userInterface")?, "activeCommand");
        let active: Option<String> = active.map(|name| name.extract()).transpose()?;
        Ok(active.filter(|name| !IDLE.contains(&name.as_str())))
    }

    fn check_idle(&self, py: Python<'_>, request: &Json) -> Got<()> {
        match self.user_command(py)? {
            Some(active) if request["force"] != true => Err(Failure::new(
                "USER_BUSY",
                format!("The person at the keyboard is in the middle of a command of Fusion's ({active})."),
            )
            .hint("Try again later. With --force it runs anyway, which ends their command.")
            .details(json!({ "command": active }))
            .into()),
            _ => Ok(()),
        }
    }

    // --- scripts -----------------------------------------------------------------------------

    fn script(&self, py: Python<'_>, request: &Json, mode: Mode) -> Got<String> {
        let session = request["session"].as_str().filter(|name| !name.is_empty());
        let alone = request["cmd"] == "builtin" && ALONE.iter().any(|name| request["params"]["name"] == *name);
        let document = if alone { self.active(py)? } else { Some(self.document(py, session)?) };
        if mode != Mode::Read {
            self.check_idle(py, request)?;
        }
        let before = self.documents(py)?;
        let task = Task {
            request: request.clone(),
            name: document.as_ref().map(|document| text(document, "name")).transpose()?,
            document: document.map(Bound::unbind),
            keep: mode == Mode::Edit,
        };
        let outcome = match mode {
            Mode::Read | Mode::Direct => self.perform(py, &task)?,
            Mode::Edit => self.transact(py, task)?,
            Mode::Probe => {
                let selected = self.selected(py);
                let outcome = self.transact(py, task);
                // Not worth losing the answer for.
                let _ = selected.and_then(|selected| self.select(py, &selected));
                outcome?
            }
        };
        if outcome.ok
            && mode == Mode::Direct
            && let Some(now) = self.active(py)?
            && !contains(&before, &now)?
        {
            if alone {
                // A snapshot has the names of the document it was made of, and this is only a copy.
                let _ = write_names(&now, &[]);
            }
            if let Some(session) = session {
                // A script that opens a document takes its session along.
                self.remember(session, now)?;
            }
        }
        Ok(outcome.text)
    }

    /// What the person has selected.
    fn selected<'py>(&self, py: Python<'py>) -> PyResult<Vec<Object<'py>>> {
        let selections = self.app.bind(py).getattr("userInterface")?.getattr("activeSelections")?;
        Ok(each(&selections)?.iter().filter_map(|selection| ask(selection, "entity")).collect())
    }

    /// Selects that again, if it is not what is selected now. A command that is taken back brings back
    /// the design, but not this.
    fn select(&self, py: Python<'_>, wanted: &[Object<'_>]) -> PyResult<()> {
        let now = self.selected(py)?;
        if now.len() == wanted.len() && now.iter().zip(wanted).all(|(a, b)| a.eq(b).unwrap_or(false)) {
            return Ok(());
        }
        let selections = self.app.bind(py).getattr("userInterface")?.getattr("activeSelections")?;
        selections.call_method0("clear")?;
        for entity in wanted {
            let _ = selections.call_method1("add", (entity,)); // one that is gone cannot be
        }
        Ok(())
    }

    /// Runs a script. What it starts from is asked for now: beginning a command, or an undo, may
    /// have replaced the design by another object.
    fn perform(&self, py: Python<'_>, task: &Task) -> PyResult<Outcome> {
        let app = self.app.bind(py);
        let document = task.document.as_ref().map(|document| document.bind(py));
        let design = document.map(|document| self.design(document)).transpose()?.flatten();
        let objects = PyDict::new(py);
        objects.set_item("app", app)?;
        objects.set_item("ui", app.getattr("userInterface")?)?;
        objects.set_item("doc", document)?;
        objects.set_item("design", &design)?;
        objects.set_item("root", design.map(|design| design.getattr("rootComponent")).transpose()?)?;
        objects.set_item("cam", document.and_then(|document| product(document, "CAMProductType")))?;
        run(&task.request, &objects, self.modules.bind(py), task.name.as_deref())
    }

    fn design<'py>(&self, document: &Object<'py>) -> PyResult<Option<Object<'py>>> {
        let Some(found) = product(document, "DesignProductType") else { return Ok(None) };
        let design = self.api(document.py(), "Design")?.call_method1("cast", (found,))?;
        Ok(Some(design).filter(|design| !design.is_none()))
    }

    /// A class of `adsk.fusion`.
    fn api<'py>(&self, py: Python<'py>, class: &str) -> PyResult<Object<'py>> {
        self.modules.bind(py).as_any().get_item("fusion")?.getattr(class)
    }

    /// Does the step that waits, inside the command that was started for it.
    fn execute(self: &Arc<Self>, args: &Object<'_>) -> PyResult<()> {
        let Some(task) = lock(&self.step).todo.take() else {
            return Ok(()); // started by something else than `transact`
        };
        let result = catch_unwind(AssertUnwindSafe(|| self.perform(args.py(), &task)))
            .unwrap_or_else(|panic| Err(PyRuntimeError::new_err(said(&*panic))));
        let note = match &result {
            Ok(outcome) if outcome.ok && task.keep => None,
            Ok(outcome) if !outcome.ok => {
                Some(format!("Mahito took a script back: {}", outcome.why.chars().take(200).collect::<String>()))
            }
            _ => Some("Mahito tried something and kept nothing.".to_owned()),
        };
        lock(&self.step).done = Some(result);
        if let Some(note) = note {
            args.setattr("executeFailed", true)?; // which makes Fusion put the design back as it was
            args.setattr("executeFailedMessage", note)?;
        }
        Ok(())
    }

    /// Runs a script inside one command of Fusion's. Its changes stay if it went well and the task
    /// says so.
    fn transact(&self, py: Python<'_>, task: Task) -> Got<Outcome> {
        *lock(&self.step) = Step { todo: Some(task), done: None };
        // This runs the command to its end. The documented `CommandDefinition.execute` only queues
        // it, for a second or more.
        let started = self.start_command(py, COMMAND);
        let step = std::mem::take(&mut *lock(&self.step));
        if let Some(done) = step.done {
            return Ok(done?);
        }
        let refusal = started?.unwrap_or_else(|| "it gave no reason".to_owned());
        Err(Failure::new("FUSION_ERROR", format!("Fusion did not run the command: {refusal}."))
            .hint("It may be in a state that takes no commands, such as an open dialog.")
            .into())
    }

    /// Runs a command of Fusion's, and says what Fusion had against it, if anything. It raises a
    /// `RuntimeError` for one that is not to be had, and also for one that was taken back.
    fn start_command(&self, py: Python<'_>, command: &str) -> PyResult<Option<String>> {
        match self.app.call_method1(py, "executeTextCommand", (format!("Commands.Start {command}"),)) {
            Ok(_) => Ok(None),
            Err(error) if error.is_instance_of::<PyRuntimeError>(py) => Ok(Some(error.value(py).to_string())),
            Err(error) => Err(error),
        }
    }

    fn undo(&self, py: Python<'_>, request: &Json, command: &str) -> Got<Json> {
        let session = request["session"].as_str().filter(|name| !name.is_empty());
        let document = self.document(py, session)?;
        self.check_idle(py, request)?;
        let look = |name: &str, params: Json| -> PyResult<Json> {
            let request = json!({ "cmd": "builtin", "params": { "name": name, "params": params } });
            let document = Some(document.clone().unbind());
            let outcome = self.perform(py, &Task { request, document, name: None, keep: false })?;
            if !outcome.ok {
                return Err(PyRuntimeError::new_err(format!("{name}: {}", outcome.why)));
            }
            Ok(serde_json::from_str::<Json>(&outcome.text).unwrap_or_default()["result"].take())
        };
        let before = look("digest", json!({}))?;
        let mut done = 0;
        for _ in 0..request["params"]["steps"].as_u64().unwrap_or(1) {
            if self.start_command(py, command)?.is_some() {
                break; // nothing left
            }
            done += 1;
        }
        let mut out = json!({ "steps": done });
        for (key, value) in look("changes", json!({ "before": before }))?.as_object().into_iter().flatten() {
            out[key] = value.clone();
        }
        out["document"] = json!(text(&document, "name")?);
        Ok(out)
    }

    // --- documents ---------------------------------------------------------------------------

    fn documents<'py>(&self, py: Python<'py>) -> PyResult<Vec<Object<'py>>> {
        each(&self.app.bind(py).getattr("documents")?)
    }

    /// The document in front, if one is open.
    fn active<'py>(&self, py: Python<'py>) -> PyResult<Option<Object<'py>>> {
        Ok(Some(self.app.bind(py).getattr("activeDocument")?).filter(|document| !document.is_none()))
    }

    fn hold(&self, session: &str, document: &Object<'_>) {
        let replaced = lock(&self.sessions).insert(session.to_owned(), document.clone().unbind());
        drop(replaced);
    }

    /// Gives a document a session, and its name to find it by after a restart. Says what of that
    /// did not work out.
    fn remember(&self, session: &str, document: Object<'_>) -> PyResult<Option<String>> {
        self.hold(session, &document);
        let written = self.write_owner(document.py(), session, Some(&document))?;
        let mut notes = Vec::new();
        if written.refused {
            notes.push(
                "The name could not be written on the document: the session lasts until Fusion or the add-in is \
                 restarted."
                    .to_owned(),
            );
        }
        if !written.left.is_empty() {
            notes.push(format!(
                "The name is still on {}, which could not be changed: after a restart the session has to be attached \
                 again.",
                written.left.join(", ")
            ));
        }
        Ok(Some(notes.join(" ")).filter(|note| !note.is_empty()))
    }

    /// Writes a session's name on the document that has it, and takes it off every other that is
    /// open. Fusion may refuse, as for a document that is read-only. Without an owner a refusal
    /// changes nothing: the others get the name back.
    fn write_owner(&self, py: Python<'_>, session: &str, owner: Option<&Object<'_>>) -> PyResult<Written> {
        let (mut out, mut taken) = (Written::default(), Vec::new());
        for (i, document) in self.documents(py)?.into_iter().enumerate() {
            let before = names_on(&document);
            let mut names = before.clone();
            let has = names.iter().any(|name| name == session);
            let owns = owner.map(|owner| document.eq(owner)).transpose()?.unwrap_or(false);
            out.known |= has;
            // Writing marks a document as changed, so only where it says something else.
            if has == owns {
                continue;
            }
            names.retain(|name| name != session);
            names.extend(owns.then(|| session.to_owned()));
            if write_names(&document, &names).is_ok() && names_on(&document) == names {
                taken.push((document, before));
            } else if owns {
                out.refused = true;
            } else {
                out.left.push(format!("#{} '{}'", i + 1, text(&document, "name")?));
            }
        }
        if owner.is_none() && !out.left.is_empty() {
            for (document, before) in taken {
                let _ = write_names(&document, &before);
            }
        }
        Ok(out)
    }

    fn no_session(&self, py: Python<'_>, name: &str) -> PyResult<Failure> {
        let mut known: Vec<String> = lock(&self.sessions).keys().cloned().collect();
        known.extend(self.documents(py)?.iter().flat_map(names_on));
        known.sort();
        known.dedup();
        let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
        Ok(Failure::new("NO_DOCUMENT", format!("There is no session '{name}'."))
            .hint(format!("`ma fusion session new` or `attach` makes one. There are: {known}.")))
    }

    /// Finds the document of a session by the name on it, for when the add-in holds none that is
    /// open: after a restart, or when the document was closed and is open again.
    fn take_up<'py>(&self, py: Python<'py>, session: &str) -> Got<Option<Object<'py>>> {
        let documents = self.documents(py)?.into_iter().enumerate();
        let mut found: Vec<_> =
            documents.filter(|(_, document)| names_on(document).iter().any(|name| name == session)).collect();
        if found.len() > 1 {
            let places = found.iter().map(|(i, document)| Ok(format!("#{} '{}'", i + 1, text(document, "name")?)));
            let places = places.collect::<PyResult<Vec<_>>>()?.join(", ");
            let message = format!("{} open documents have the session '{session}': {places}.", found.len());
            return Err(Failure::new("NO_DOCUMENT", message)
                .hint(format!(
                    "Say which one it is: `ma fusion session attach {session} --document '#{}'`, or another of these \
                     places, in quotes.",
                    found[0].0 + 1
                ))
                .into());
        }
        let document = found.pop().map(|(_, document)| document);
        if let Some(document) = &document {
            self.hold(session, document);
        }
        Ok(document)
    }

    /// The document of a session, in front. Without a session, the one that is in front.
    fn document<'py>(&self, py: Python<'py>, session: Option<&str>) -> Got<Object<'py>> {
        let Some(session) = session else {
            return Ok(self.active(py)?.ok_or_else(|| {
                Failure::new("NO_DOCUMENT", "No document is open in Fusion.")
                    .hint("Open one, or `ma fusion session new <name>` for an empty design.")
            })?);
        };
        let held = lock(&self.sessions).get(session).map(|document| document.bind(py).clone());
        let document = match &held {
            Some(document) if yes(document, "isValid")? => document.clone(),
            _ => match self.take_up(py, session)? {
                Some(document) => document,
                None if held.is_some() => {
                    return Err(Failure::new(
                        "NO_DOCUMENT",
                        format!("The document of session '{session}' was closed."),
                    )
                    .hint(format!("`ma fusion session attach {session}` gives it an open one."))
                    .into());
                }
                None => return Err(self.no_session(py, session)?.into()),
            },
        };
        if !yes(&document, "isActive")? {
            document.call_method0("activate")?;
        }
        Ok(document)
    }

    fn session_new(&self, py: Python<'_>, request: &Json, name: &str) -> Got<Json> {
        self.check_idle(py, request)?;
        let units = request["params"]["units"].as_str().filter(|units| !units.is_empty());
        let units = units.map(|given| {
            let known = UNITS.iter().find(|(short, _)| *short == given);
            known.map(|(_, long)| format!("{long}DistanceUnits")).ok_or_else(|| {
                Failure::new("BAD_PARAMS", format!("There is no unit '{given}'."))
                    .hint(format!("There are: {}.", UNITS.map(|(short, _)| short).join(", ")))
            })
        });
        let units = units.transpose()?;
        let core = self.modules.bind(py).as_any().get_item("core")?;
        let kind = core.getattr("DocumentTypes")?.getattr("FusionDesignDocumentType")?;
        let document = self.app.bind(py).getattr("documents")?.call_method1("add", (kind,))?;
        if let (Some(units), Some(design)) = (units, self.design(&document)?) {
            let units = self.api(py, "DistanceUnits")?.getattr(units)?;
            design.getattr("fusionUnitsManager")?.setattr("distanceDisplayUnits", units)?;
        }
        let mut out = json!({ "session": name, "document": text(&document, "name")? });
        if let Some(note) = self.remember(name, document)? {
            out["note"] = json!(note);
        }
        Ok(out)
    }

    fn session_attach(&self, py: Python<'_>, request: &Json, name: &str) -> Got<Json> {
        self.check_idle(py, request)?;
        let document = match request["params"]["document"].as_str() {
            None => self.document(py, None)?,
            Some(wanted) => {
                let (mut found, mut listed) = (Vec::new(), Vec::new());
                for (i, document) in self.documents(py)?.into_iter().enumerate() {
                    let (place, own) = (format!("#{}", i + 1), text(&document, "name")?);
                    listed.push(format!("{place} '{own}'"));
                    if wanted == own || wanted == place {
                        found.push(document);
                    }
                }
                if found.len() != 1 {
                    let many = match found.len() {
                        0 => "No open document is".to_owned(),
                        n => format!("{n} open documents are"),
                    };
                    let listed = if listed.is_empty() { "none".to_owned() } else { listed.join(", ") };
                    return Err(Failure::new("NO_DOCUMENT", format!("{many} '{wanted}'."))
                        .hint(format!("Name one, or its place as in '#2'. There are: {listed}."))
                        .into());
                }
                found.remove(0)
            }
        };
        let mut out = json!({ "session": name, "document": text(&document, "name")? });
        if let Some(note) = self.remember(name, document)? {
            out["note"] = json!(note);
        }
        Ok(out)
    }

    fn status(&self, py: Python<'_>) -> PyResult<Json> {
        let active = self.active(py)?;
        let held: Vec<(String, Object<'_>)> = {
            let sessions = lock(&self.sessions);
            sessions.iter().map(|(name, document)| (name.clone(), document.bind(py).clone())).collect()
        };
        let (mut open, mut closed) = (Vec::new(), Vec::new());
        for (name, document) in held {
            if yes(&document, "isValid")? { open.push((name, document)) } else { closed.push(name) }
        }
        let mut documents = Vec::new();
        for (i, document) in self.documents(py)?.iter().enumerate() {
            let mut sessions = Vec::new();
            for (name, held) in &open {
                if held.eq(document)? {
                    sessions.push(name.clone());
                }
            }
            for name in names_on(document) {
                // One that is held elsewhere is not this one's: this is a copy.
                if !open.iter().any(|(held, _)| *held == name) {
                    closed.retain(|closed| *closed != name);
                    sessions.push(name);
                }
            }
            sessions.sort();
            documents.push(json!({
                "index": i + 1,
                "name": text(document, "name")?,
                "in_front": active.as_ref().map(|active| document.eq(active)).transpose()?.unwrap_or(false),
                "saved": yes(document, "isSaved")?,
                "modified": yes(document, "isModified")?,
                "design": product(document, "DesignProductType").is_some(),
                "sessions": sessions,
            }));
        }
        let workspace = ask(&self.app.bind(py).getattr("userInterface")?, "activeWorkspace");
        let workspace = workspace.and_then(|workspace| ask(&workspace, "name"));
        Ok(json!({
            "documents": documents,
            "closed_sessions": closed,
            "user_command": self.user_command(py)?,
            "workspace": workspace.map(|name| name.extract::<String>()).transpose()?,
        }))
    }
}

fn contains(all: &[Object<'_>], one: &Object<'_>) -> PyResult<bool> {
    for each in all {
        if each.eq(one)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a panic said.
fn said(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
    format!("The add-in panicked: {}", text.unwrap_or("it did not say why"))
}

/// What Python would print of an exception.
fn trace(py: Python<'_>, error: &PyErr) -> String {
    let lines = py.import("traceback").and_then(|m| m.call_method1("format_exception", (error.value(py),)));
    let lines = lines.and_then(|lines| lines.extract::<Vec<String>>());
    lines.map_or_else(|_| error.to_string(), |lines| lines.concat())
}
