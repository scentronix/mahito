//! The host side of the mirror: the functions a script's wrapped Fusion objects call into.
//!
//! A Fusion object enters a script as a handle, a number that indexes this run's table of Python
//! objects, wrapped by the prelude in an object whose prototype mirrors the object's class. Reads,
//! writes and calls come back here by handle and member position. Every one is checked against
//! the policy first, so a script that forges handles or calls the table directly reaches nothing
//! the policy would not have let it reach through the wrappers.
//!
//! Only three kinds of Python object are ever wrapped: an object of an `adsk.*` class, such a
//! class itself, and the `adsk.*` modules the add-in hands over. Everything else crosses as data
//! or is refused.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use psychoscript::{Args, HostCtx, HostFunction, HostValue, Val};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple, PyType};
use serde_json::{Value as Json, json};

use crate::policy::{self, Cap, Caps, PathError, Use};
use crate::reflect::{self, Kind, Method, Reflector, TypeInfo};

type R<'a> = Result<Val<'a>, Val<'a>>;
/// A function of the host table: the bridge, the script's context, the arguments.
type HostFn = for<'a> fn(&Bridge, &mut HostCtx<'a>, Args<'a>) -> R<'a>;

/// The deepest a value may nest where it crosses between Fusion and the script.
const MAX_DEPTH: usize = 32;

/// Why a call into Fusion failed, as the script sees it on the error it catches and as the
/// run's outcome reports it.
#[derive(Clone, Debug)]
pub struct Failure {
    /// `DENIED`, `FUSION_ERROR`, `TYPE_ERROR`, `NO_MEMBER`, `READ_ONLY`, ...
    pub code: &'static str,
    pub message: String,
    /// The API member involved: `adsk.fusion.Sketches.add`.
    pub member: Option<String>,
    /// The capability that would have allowed it.
    pub capability: Option<&'static str>,
    pub hint: Option<String>,
}

impl Failure {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Failure {
            code,
            message: message.into(),
            member: None,
            capability: None,
            hint: None,
        }
    }

    fn member(mut self, member: impl Into<String>) -> Self {
        self.member = Some(member.into());
        self
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn to_json(&self) -> Json {
        let mut out = json!({ "code": self.code, "message": self.message });
        if let Some(member) = &self.member {
            out["member"] = json!(member);
        }
        if let Some(capability) = self.capability {
            out["capability"] = json!(capability);
        }
        if let Some(hint) = &self.hint {
            out["hint"] = json!(hint);
        }
        out
    }
}

/// What the add-in gives a run.
pub struct Setup {
    /// Named objects the script starts from: `app`, `design`, `root`, ... `None` reads as null.
    pub roots: Vec<(String, Option<Py<PyAny>>)>,
    /// The API modules, by the name the script uses: `core`, `fusion`, `cam`.
    pub namespaces: Vec<(String, Py<PyAny>)>,
    /// Runs one of Mahito's own commands: `command(name, params)`.
    pub command: Option<Py<PyAny>>,
    /// The commands a script may run through `ma`.
    pub commands: Vec<String>,
    /// The script's parameters, the global `ma.params`.
    pub params: Json,
    pub caps: Caps,
    /// The folder file paths are confined to.
    pub project: Option<PathBuf>,
    pub max_objects: usize,
    pub max_host_calls: u64,
}

struct Slot {
    object: Py<PyAny>,
    ty: u32,
}

#[derive(Default)]
struct State {
    slots: Vec<Slot>,
    types: Vec<Arc<TypeInfo>>,
    type_ids: HashMap<(usize, Kind), u32>,
    /// Keeps each reflected class alive, so its address stays its identity for the run.
    type_refs: Vec<Py<PyAny>>,
    host_calls: u64,
    first_failure: Option<Failure>,
    last_failure: Option<Failure>,
}

pub struct Bridge {
    setup: Setup,
    reflector: Reflector,
    state: Mutex<State>,
}

impl Bridge {
    pub fn new(py: Python<'_>, setup: Setup) -> PyResult<Arc<Self>> {
        Ok(Arc::new(Bridge {
            setup,
            reflector: Reflector::new(py)?,
            state: Mutex::new(State::default()),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// How much the run used of Fusion.
    pub fn stats(&self) -> Json {
        let state = self.state();
        json!({ "host_calls": state.host_calls, "objects": state.slots.len() })
    }

    /// The first failed call into Fusion, even one the script caught, and the latest.
    pub fn failures(&self) -> (Option<Failure>, Option<Failure>) {
        let state = self.state();
        (state.first_failure.clone(), state.last_failure.clone())
    }

    /// Drops the run's Python references. Call while attached to the interpreter.
    pub fn release(&self) {
        let mut state = self.state();
        state.slots.clear();
        state.type_refs.clear();
    }

    /// The table of host functions, the script's global `__mh`.
    pub fn table(self: &Arc<Self>) -> HostValue {
        let entries: [(&str, HostFn); 19] = [
            ("hi", host_items),
            ("global", global),
            ("namespaces", namespaces),
            ("ns", namespace),
            ("roots", roots),
            ("root", root),
            ("params", params),
            ("commands", commands),
            ("cmd", command),
            ("type", type_info),
            ("get", get),
            ("set", set),
            ("call", call),
            ("member", member),
            ("eq", equal),
            ("label", label),
            ("brief", brief),
            ("describe", describe),
            ("fail", fail),
        ];
        HostValue::object(entries.map(|(name, function)| {
            let bridge = self.clone();
            (
                name,
                HostValue::Function(HostFunction::direct(move |cx, args| {
                    function(&bridge, cx, args)
                })),
            )
        }))
    }

    /// Makes the error a host function throws, and remembers it for the run's outcome.
    fn throw<'a>(&self, cx: &mut HostCtx<'a>, failure: Failure) -> Val<'a> {
        let error = cx.error(&failure.message);
        let code = cx.string(failure.code);
        let _ = cx.set(error, "code", code);
        if let Some(member) = &failure.member {
            let member = cx.string(member);
            let _ = cx.set(error, "member", member);
        }
        if let Some(capability) = failure.capability {
            let capability = cx.string(capability);
            let _ = cx.set(error, "capability", capability);
        }
        if let Some(hint) = &failure.hint {
            let hint = cx.string(hint);
            let _ = cx.set(error, "hint", hint);
        }
        let mut state = self.state();
        if state.first_failure.is_none() {
            state.first_failure = Some(failure.clone());
        }
        state.last_failure = Some(failure);
        error
    }

    fn denied<'a>(&self, cx: &mut HostCtx<'a>, what: String, cap: Cap) -> Val<'a> {
        let message = format!(
            "{what} is blocked: {}. It needs the '{}' capability, which only the person running Mahito can grant (--allow {}).",
            cap.reason(),
            cap.name(),
            cap.name()
        );
        self.throw(
            cx,
            Failure {
                code: "DENIED",
                message,
                member: Some(what),
                capability: Some(cap.name()),
                hint: cap.instead().map(str::to_owned),
            },
        )
    }

    /// Counts a call into the host against the run's budget.
    fn tick<'a>(&self, cx: &mut HostCtx<'a>) -> Result<(), Val<'a>> {
        let over = {
            let mut state = self.state();
            state.host_calls += 1;
            state.host_calls > self.setup.max_host_calls
        };
        if over {
            return Err(self.throw(
                cx,
                Failure::new(
                    "HOST_CALL_LIMIT",
                    format!(
                        "The script made more than {} calls into Fusion.",
                        self.setup.max_host_calls
                    ),
                )
                .hint("Do less in one script, or raise max_host_calls."),
            ));
        }
        Ok(())
    }

    /// The Python object and class behind a handle.
    fn slot<'a, 'py>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'py>,
        handle: Val<'a>,
    ) -> Result<(Bound<'py, PyAny>, Arc<TypeInfo>), Val<'a>> {
        let found = handle
            .as_f64()
            .filter(|h| h.fract() == 0.0 && *h >= 0.0)
            .and_then(|h| {
                let state = self.state();
                let slot = state.slots.get(h as usize)?;
                Some((
                    slot.object.clone_ref(py),
                    state.types[slot.ty as usize].clone(),
                ))
            });
        match found {
            Some((object, info)) => Ok((object.into_bound(py), info)),
            None => Err(self.throw(
                cx,
                Failure::new("NOT_FUSION", "That is not a Fusion object."),
            )),
        }
    }

    fn allow<'a>(
        &self,
        cx: &mut HostCtx<'a>,
        info: &TypeInfo,
        member: &str,
        how: Use,
    ) -> Result<(), Val<'a>> {
        if how == Use::Call
            && let Some((why, command)) = policy::command_only_in(&info.lineage, member)
        {
            let what = format!("{}.{member}", info.qualified());
            let failure = Failure::new(
                "DENIED",
                format!("{what} does not work from a script: {why}."),
            )
            .member(what)
            .hint(format!(
                "Use the {command} command once the script is done."
            ));
            return Err(self.throw(cx, failure));
        }
        match policy::member_rule_in(&info.lineage, member, how) {
            Some(cap) if !self.setup.caps.has(cap) => {
                Err(self.denied(cx, format!("{}.{member}", info.qualified()), cap))
            }
            _ => Ok(()),
        }
    }

    /// Turns a Python exception into the error the script catches.
    fn python_error<'a>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'_>,
        error: PyErr,
        what: &str,
        method: Option<&Method>,
    ) -> Val<'a> {
        let kind: String = error
            .get_type(py)
            .getattr("__name__")
            .and_then(|name| name.extract())
            .unwrap_or_default();
        let text = error
            .value(py)
            .str()
            .and_then(|text| text.extract::<String>())
            .unwrap_or_else(|_| kind.clone());
        let mut failure = match kind.as_str() {
            "RuntimeError" => Failure::new("FUSION_ERROR", format!("{what}: {text}")),
            "TypeError" | "ValueError" | "OverflowError" | "NotImplementedError" => {
                let failure = Failure::new("TYPE_ERROR", format!("{what}: {text}"));
                match method {
                    Some(method) if !method.params.is_empty() => {
                        failure.hint(format!("It takes ({}).", method.params.join(", ")))
                    }
                    _ => failure,
                }
            }
            _ => Failure::new("HOST_ERROR", format!("{what}: {kind}: {text}")),
        };
        failure.member = Some(what.to_owned());
        self.throw(cx, failure)
    }

    /// Checks a path a script gave and returns the absolute path Fusion gets.
    fn path<'a>(&self, cx: &mut HostCtx<'a>, what: &str, given: &str) -> Result<String, Val<'a>> {
        match policy::resolve_path(given, self.setup.project.as_deref(), self.setup.caps) {
            Ok(path) => {
                // Fusion does not make folders: an export into a folder that is not there
                // reports success and writes nothing. Only ever done inside the project folder.
                if let (Some(parent), Some(project)) = (path.parent(), self.setup.project.as_deref())
                    && policy::resolve_path(given, Some(project), Caps::none()).is_ok() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                Ok(path.to_string_lossy().into_owned())
            }
            Err(PathError::NoProject) => Err(self.throw(
                cx,
                Failure {
                    code: "OUTSIDE_PROJECT",
                    message: format!(
                        "{what} takes a file path, and this run has no project folder to keep files in."
                    ),
                    member: Some(what.to_owned()),
                    capability: Some(Cap::Fs.name()),
                    hint: Some("Run with a project folder (--project DIR).".to_owned()),
                },
            )),
            Err(PathError::Outside { resolved, project }) => Err(self.throw(
                cx,
                Failure {
                    code: "OUTSIDE_PROJECT",
                    message: format!(
                        "{what} was given {given:?}, which is {} and outside the project folder {}.",
                        resolved.display(),
                        project.display()
                    ),
                    member: Some(what.to_owned()),
                    capability: Some(Cap::Fs.name()),
                    hint: Cap::Fs.instead().map(str::to_owned),
                },
            )),
        }
    }

    /// Confines a path argument: a string, or a list of strings.
    fn confine<'a, 'py>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'py>,
        what: &str,
        value: Bound<'py, PyAny>,
    ) -> Result<Bound<'py, PyAny>, Val<'a>> {
        if let Ok(text) = value.extract::<String>() {
            return Ok(PyString::new(py, &self.path(cx, what, &text)?).into_any());
        }
        if let Ok(list) = value.cast::<PyList>() {
            let mut out = Vec::with_capacity(list.len());
            for item in list.iter() {
                match item.extract::<String>() {
                    Ok(text) => {
                        out.push(PyString::new(py, &self.path(cx, what, &text)?).into_any())
                    }
                    Err(_) => out.push(item),
                }
            }
            return PyList::new(py, out)
                .map(Bound::into_any)
                .map_err(|error| self.python_error(cx, py, error, what, None));
        }
        Ok(value)
    }

    /// Checks text that goes to Fusion somewhere no name marks as a file path. Text that reads
    /// as a path outside the project folder is refused all the same: it is passed on unchanged
    /// only when it stays inside, or when the run has `fs`.
    fn guard<'a>(
        &self,
        cx: &mut HostCtx<'a>,
        what: &str,
        value: &Bound<'_, PyAny>,
    ) -> Result<(), Val<'a>> {
        if self.setup.caps.has(Cap::Fs) {
            return Ok(());
        }
        if let Ok(text) = value.cast::<PyString>() {
            let text = text.to_string_lossy();
            if policy::looks_like_path(&text) {
                self.guard_text(cx, what, &text)?;
            }
        } else if let Ok(list) = value.cast::<PyList>() {
            for item in list.iter() {
                self.guard(cx, what, &item)?;
            }
        }
        Ok(())
    }

    fn guard_text<'a>(&self, cx: &mut HostCtx<'a>, what: &str, text: &str) -> Result<(), Val<'a>> {
        let inside = Path::new(text).is_absolute()
            && policy::resolve_path(text, self.setup.project.as_deref(), self.setup.caps).is_ok();
        if inside {
            return Ok(());
        }
        Err(self.throw(
            cx,
            Failure {
                code: "OUTSIDE_PROJECT",
                message: format!(
                    "{what} was given {text:?}, which reads as a file path outside the project folder."
                ),
                member: Some(what.to_owned()),
                capability: Some(Cap::Fs.name()),
                hint: Some(
                    "Give a path inside the project folder (a relative path is taken from it). \
                     Only the person running Mahito can lift this, with --allow fs."
                        .to_owned(),
                ),
            },
        ))
    }

    /// Registers a Python object for the run and returns the prelude's wrapper for it.
    fn wrap<'a>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'_>,
        object: &Bound<'_, PyAny>,
        kind: Kind,
    ) -> R<'a> {
        let (key, keep) = match kind {
            Kind::Instance => {
                let ty = object.get_type();
                (ty.as_ptr() as usize, ty.into_any())
            }
            Kind::Class | Kind::Module => (object.as_ptr() as usize, object.clone()),
        };
        let known = self.state().type_ids.get(&(key, kind)).copied();
        let ty = match known {
            Some(ty) => ty,
            None => {
                let reflected = match kind {
                    Kind::Module => self.reflector.module(object),
                    _ => keep
                        .cast::<PyType>()
                        .map_err(PyErr::from)
                        .and_then(|class| self.reflector.class(py, class, kind)),
                };
                let info = reflected
                    .map_err(|error| self.python_error(cx, py, error, "reading the API", None))?;
                let mut state = self.state();
                let ty = state.types.len() as u32;
                state.types.push(Arc::new(info));
                state.type_ids.insert((key, kind), ty);
                state.type_refs.push(keep.unbind());
                ty
            }
        };
        let info = self.state().types[ty as usize].clone();
        if kind != Kind::Module {
            if let Some(cap) =
                policy::class_rule_in(&info.lineage).filter(|cap| !self.setup.caps.has(*cap))
            {
                return Err(self.denied(cx, info.qualified(), cap));
            }
            if info.is_event && kind == Kind::Instance && !self.setup.caps.has(Cap::Events) {
                return Err(self.denied(cx, info.qualified(), Cap::Events));
            }
        }
        let handle = {
            let mut state = self.state();
            if state.slots.len() >= self.setup.max_objects {
                None
            } else {
                state.slots.push(Slot {
                    object: object.clone().unbind(),
                    ty,
                });
                Some(state.slots.len() - 1)
            }
        };
        let Some(handle) = handle else {
            return Err(self.throw(
                cx,
                Failure::new(
                    "OBJECT_LIMIT",
                    format!("The script holds more than {} Fusion objects.", self.setup.max_objects),
                )
                .hint("Read what you need from each object inside the loop instead of keeping them all."),
            ));
        };
        let wrap = cx.get_global("__mh_wrap")?;
        cx.call(
            wrap,
            Val::undefined(),
            &[Val::num(handle as f64), Val::num(ty as f64)],
        )
    }

    /// A value from Fusion, as the script gets it.
    fn to_val<'a>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
        depth: usize,
    ) -> R<'a> {
        if value.is_none() {
            return Ok(Val::null());
        }
        if let Ok(flag) = value.cast::<PyBool>() {
            return Ok(Val::bool(flag.is_true()));
        }
        if value.is_instance_of::<PyFloat>() || value.is_instance_of::<PyInt>() {
            return match value.extract::<f64>() {
                Ok(number) => Ok(Val::num(number)),
                Err(error) => Err(self.python_error(cx, py, error, "reading a number", None)),
            };
        }
        if value.is_instance_of::<PyString>() {
            return match value.extract::<String>() {
                Ok(text) => Ok(cx.string(&text)),
                Err(error) => Err(self.python_error(cx, py, error, "reading text", None)),
            };
        }
        if let Ok(class) = value.cast::<PyType>() {
            if reflect::adsk_module(class).is_some() {
                return self.wrap(cx, py, value, Kind::Class);
            }
        } else if reflect::adsk_module(&value.get_type()).is_some() && !is_vector(value) {
            return self.wrap(cx, py, value, Kind::Instance);
        }
        if depth >= MAX_DEPTH {
            return Err(self.throw(
                cx,
                Failure::new("TYPE_ERROR", "A value from Fusion is nested too deeply."),
            ));
        }
        if let Ok(bytes) = value.cast::<PyBytes>() {
            return Ok(cx.new_bytes(bytes.as_bytes()));
        }
        if let Ok(dict) = value.cast::<PyDict>() {
            let out = cx.object();
            for (key, item) in dict.iter() {
                let key: String = match key.str().and_then(|key| key.extract()) {
                    Ok(key) => key,
                    Err(error) => {
                        return Err(self.python_error(cx, py, error, "reading a key", None));
                    }
                };
                let item = self.to_val(cx, py, &item, depth + 1)?;
                cx.set(out, &key, item)?;
            }
            return Ok(out);
        }
        if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() || is_vector(value)
        {
            let items = match value.try_iter() {
                Ok(items) => items,
                Err(error) => return Err(self.python_error(cx, py, error, "reading a list", None)),
            };
            let mut out = Vec::new();
            for item in items {
                match item {
                    Ok(item) => out.push(self.to_val(cx, py, &item, depth + 1)?),
                    Err(error) => {
                        return Err(self.python_error(cx, py, error, "reading a list", None));
                    }
                }
            }
            return Ok(cx.array(&out));
        }
        let kind: String = value
            .get_type()
            .getattr("__name__")
            .and_then(|name| name.extract())
            .unwrap_or_else(|_| "object".to_owned());
        Err(self.throw(
            cx,
            Failure::new(
                "TYPE_ERROR",
                format!("Fusion returned a {kind}, which scripts cannot hold."),
            ),
        ))
    }

    /// The handle of a wrapped object, or `None` for any other value.
    fn handle_of<'a>(&self, cx: &mut HostCtx<'a>, value: Val<'a>) -> Option<Val<'a>> {
        if value.is_null() || cx.type_of(value) != "object" {
            return None;
        }
        cx.get(value, "__h")
            .ok()
            .filter(|handle| handle.as_f64().is_some())
    }

    /// A value from the script, as Fusion gets it.
    fn to_py<'a, 'py>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'py>,
        value: Val<'a>,
        depth: usize,
    ) -> Result<Bound<'py, PyAny>, Val<'a>> {
        if value.is_undefined() || value.is_null() {
            return Ok(py.None().into_bound(py));
        }
        if let Some(flag) = value.as_bool() {
            return Ok(PyBool::new(py, flag).to_owned().into_any());
        }
        if let Some(number) = value.as_f64() {
            // SWIG refuses a float where the API takes an int, and takes an int where it takes a
            // double, so a whole number crosses as an int.
            if number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
                return Ok(PyInt::new(py, number as i64).into_any());
            }
            return Ok(PyFloat::new(py, number).into_any());
        }
        if let Some(text) = cx.text(value) {
            return Ok(PyString::new(py, &text).into_any());
        }
        match cx.type_of(value) {
            "object" => {}
            "function" => {
                return Err(self.throw(
                    cx,
                    Failure::new("TYPE_ERROR", "Fusion cannot take a function: scripts have no callbacks or event handlers."),
                ));
            }
            other => {
                return Err(self.throw(
                    cx,
                    Failure::new("TYPE_ERROR", format!("Fusion cannot take a {other}.")),
                ));
            }
        }
        if let Some(handle) = self.handle_of(cx, value) {
            return self.slot(cx, py, handle).map(|(object, _)| object);
        }
        if depth >= MAX_DEPTH {
            return Err(self.throw(
                cx,
                Failure::new("TYPE_ERROR", "A value for Fusion is nested too deeply."),
            ));
        }
        if let Some(bytes) = cx.bytes(value) {
            return Ok(PyBytes::new(py, bytes).into_any());
        }
        if cx.is_array(value) {
            let length = match cx.array_len(value) {
                Some(length) => length,
                None => cx.get(value, "length")?.as_f64().unwrap_or(0.0) as usize,
            };
            let out = PyList::empty(py);
            for index in 0..length {
                let item = cx.get_index(value, index as u32)?;
                let item = self.to_py(cx, py, item, depth + 1)?;
                out.append(item)
                    .map_err(|error| self.python_error(cx, py, error, "passing a list", None))?;
            }
            return Ok(out.into_any());
        }
        self.to_dict(cx, py, value, depth).map(Bound::into_any)
    }

    /// A plain script object as a Python dict.
    fn to_dict<'a, 'py>(
        &self,
        cx: &mut HostCtx<'a>,
        py: Python<'py>,
        value: Val<'a>,
        depth: usize,
    ) -> Result<Bound<'py, PyDict>, Val<'a>> {
        let mut fields = Vec::new();
        cx.for_each_own(value, |key, item| {
            fields.push((key.to_owned(), item));
            Ok(())
        })?;
        let out = PyDict::new(py);
        for (key, item) in fields {
            let item = self.to_py(cx, py, item, depth + 1)?;
            out.set_item(key, item)
                .map_err(|error| self.python_error(cx, py, error, "passing an object", None))?;
        }
        Ok(out)
    }

    /// Whether a value is a plain object: named arguments, when it is a call's last argument.
    fn is_plain_object<'a>(&self, cx: &mut HostCtx<'a>, value: Val<'a>) -> bool {
        !value.is_null()
            && cx.type_of(value) == "object"
            && !cx.is_array(value)
            && cx.bytes(value).is_none()
            && self.handle_of(cx, value).is_none()
    }
}

/// Whether a value is one of the plain sequences Fusion returns where it has no collection class:
/// `allJoints` is a `JointVector`, a tool query's result a `ToolQueryResultVector`. They are not
/// API objects (no `classType`), only `len()` and indexing, so a script gets them as arrays.
fn is_vector(value: &Bound<'_, PyAny>) -> bool {
    let ty = value.get_type();
    reflect::adsk_module(&ty).is_some()
        && !ty.hasattr("classType").unwrap_or(true)
        && ty.hasattr("__len__").unwrap_or(false)
        && ty.hasattr("__getitem__").unwrap_or(false)
}

fn text_arg<'a>(cx: &mut HostCtx<'a>, value: Val<'a>) -> Option<String> {
    cx.text(value).map(|text| text.into_owned())
}

fn strings<'a>(cx: &mut HostCtx<'a>, names: impl Iterator<Item = String>) -> Val<'a> {
    let items: Vec<Val<'a>> = names.map(|name| cx.string(&name)).collect();
    cx.array(&items)
}

/// `hi(proto, get, set)`: an object whose missing keys are the prelude's to answer.
fn host_items<'a>(_: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    cx.host_items(args.get(0), args.get(1), args.get(2))
}

/// `global(name, value)`: publishes one of the prelude's values to the script.
fn global<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    let Some(name) = text_arg(cx, args.get(0)) else {
        return Err(bridge.throw(
            cx,
            Failure::new("TYPE_ERROR", "global: the name must be text."),
        ));
    };
    cx.set_global(&name, args.get(1))?;
    Ok(Val::undefined())
}

fn namespaces<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, _: Args<'a>) -> R<'a> {
    Ok(strings(
        cx,
        bridge.setup.namespaces.iter().map(|(name, _)| name.clone()),
    ))
}

/// `ns(name)`: one of the API modules, wrapped.
fn namespace<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    let name = text_arg(cx, args.get(0)).unwrap_or_default();
    match bridge
        .setup
        .namespaces
        .iter()
        .find(|(known, _)| *known == name)
    {
        Some((_, module)) => {
            Python::attach(|py| bridge.wrap(cx, py, module.bind(py), Kind::Module))
        }
        None => Ok(Val::null()),
    }
}

fn roots<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, _: Args<'a>) -> R<'a> {
    Ok(strings(
        cx,
        bridge.setup.roots.iter().map(|(name, _)| name.clone()),
    ))
}

/// `root(name)`: one of the objects the script starts from, or null when the session has none.
fn root<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    let name = text_arg(cx, args.get(0)).unwrap_or_default();
    match bridge.setup.roots.iter().find(|(known, _)| *known == name) {
        Some((_, Some(object))) => Python::attach(|py| bridge.to_val(cx, py, object.bind(py), 0)),
        _ => Ok(Val::null()),
    }
}

/// The script's parameters, as plain data.
fn params<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, _: Args<'a>) -> R<'a> {
    json_to_val(cx, &bridge.setup.params)
}

fn json_to_val<'a>(cx: &mut HostCtx<'a>, value: &Json) -> R<'a> {
    Ok(match value {
        Json::Null => Val::null(),
        Json::Bool(flag) => Val::bool(*flag),
        Json::Number(number) => Val::num(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => cx.string(text),
        Json::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(json_to_val(cx, item)?);
            }
            cx.array(&out)
        }
        Json::Object(fields) => {
            let out = cx.object();
            for (key, item) in fields {
                let item = json_to_val(cx, item)?;
                cx.set(out, key, item)?;
            }
            out
        }
    })
}

fn commands<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, _: Args<'a>) -> R<'a> {
    Ok(strings(cx, bridge.setup.commands.iter().cloned()))
}

/// `cmd(name, params)`: runs one of Mahito's own commands inside the script's undo step.
fn command<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    bridge.tick(cx)?;
    let name = text_arg(cx, args.get(0)).unwrap_or_default();
    let Some(run) = bridge
        .setup
        .command
        .as_ref()
        .filter(|_| bridge.setup.commands.contains(&name))
    else {
        return Err(bridge.throw(
            cx,
            Failure::new(
                "UNKNOWN_COMMAND",
                format!("There is no command '{name}' a script can run."),
            ),
        ));
    };
    Python::attach(|py| {
        let params = bridge.to_py(cx, py, args.get(1), 0)?;
        match run.bind(py).call1((name.as_str(), params)) {
            Ok(result) => bridge.to_val(cx, py, &result, 0),
            Err(error) => Err(bridge.python_error(cx, py, error, &format!("ma.{name}"), None)),
        }
    })
}

/// `type(t)`: the JSON description of a reflected class the prelude builds a prototype from.
fn type_info<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    let found = args
        .get(0)
        .as_f64()
        .and_then(|t| bridge.state().types.get(t as usize).cloned());
    match found {
        Some(info) => Ok(cx.string(&info.to_json().to_string())),
        None => Err(bridge.throw(cx, Failure::new("NOT_FUSION", "That is not a Fusion type."))),
    }
}

/// `get(h, i)`: reads property `i` of object `h`.
fn get<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    bridge.tick(cx)?;
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let Some(prop) = args
            .get(1)
            .as_f64()
            .and_then(|i| info.props.get(i as usize))
        else {
            return Err(bridge.throw(cx, Failure::new("NO_MEMBER", "There is no such property.")));
        };
        bridge.allow(cx, &info, &prop.name, Use::Get)?;
        match object.getattr(prop.name.as_str()) {
            Ok(value) => bridge.to_val(cx, py, &value, 0),
            Err(error) => Err(bridge.python_error(
                cx,
                py,
                error,
                &format!("{}.{}", info.qualified(), prop.name),
                None,
            )),
        }
    })
}

/// `set(h, i, value)`: writes property `i` of object `h`.
fn set<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    bridge.tick(cx)?;
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let Some(prop) = args
            .get(1)
            .as_f64()
            .and_then(|i| info.props.get(i as usize))
        else {
            return Err(bridge.throw(cx, Failure::new("NO_MEMBER", "There is no such property.")));
        };
        let what = format!("{}.{}", info.qualified(), prop.name);
        if prop.readonly {
            return Err(bridge.throw(
                cx,
                Failure::new("READ_ONLY", format!("{what} is read-only.")).member(what),
            ));
        }
        bridge.allow(cx, &info, &prop.name, Use::Set)?;
        let mut value = bridge.to_py(cx, py, args.get(2), 0)?;
        if let Some(cap) = policy::switch_rule(&prop.name, value.is_truthy().unwrap_or(true))
            && !bridge.setup.caps.has(cap)
        {
            return Err(bridge.denied(cx, what.clone(), cap));
        }
        if prop.is_path {
            value = bridge.confine(cx, py, &what, value)?;
        } else {
            bridge.guard(cx, &what, &value)?;
        }
        match object.setattr(prop.name.as_str(), value) {
            Ok(()) => Ok(Val::undefined()),
            Err(error) => Err(bridge.python_error(cx, py, error, &what, None)),
        }
    })
}

/// `call(h, i, args)`: calls method `i` of object `h`. A plain object as the last argument gives
/// arguments by name.
fn call<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    bridge.tick(cx)?;
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let Some(method) = args
            .get(1)
            .as_f64()
            .and_then(|i| info.methods.get(i as usize))
        else {
            return Err(bridge.throw(cx, Failure::new("NO_MEMBER", "There is no such method.")));
        };
        let what = format!("{}.{}", info.qualified(), method.name);
        bridge.allow(cx, &info, &method.name, Use::Call)?;
        let given = args.get(2);
        let count = cx.array_len(given).unwrap_or(0);
        let mut positional = Vec::with_capacity(count);
        let mut named = None;
        for index in 0..count {
            let item = cx.get_index(given, index as u32)?;
            if index + 1 == count && bridge.is_plain_object(cx, item) {
                let fields = bridge.to_dict(cx, py, item, 0)?;
                for (key, value) in fields.iter() {
                    let key: String = key.extract().unwrap_or_default();
                    if policy::is_path_name(&key) {
                        let value = bridge.confine(cx, py, &what, value)?;
                        fields.set_item(key, value).map_err(|error| {
                            bridge.python_error(cx, py, error, &what, Some(method))
                        })?;
                    } else {
                        bridge.guard(cx, &what, &value)?;
                    }
                }
                named = Some(fields);
                break;
            }
            let mut value = bridge.to_py(cx, py, item, 0)?;
            if method.path_params.contains(&index) {
                value = bridge.confine(cx, py, &what, value)?;
            } else {
                bridge.guard(cx, &what, &value)?;
            }
            positional.push(value);
        }
        let result = object
            .getattr(method.name.as_str())
            .and_then(|function| function.call(PyTuple::new(py, positional)?, named.as_ref()));
        match result {
            Ok(value) => bridge.to_val(cx, py, &value, 0),
            Err(error) => Err(bridge.python_error(cx, py, error, &what, Some(method))),
        }
    })
}

/// `member(h, name)`: a class of an API module, by name.
fn member<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    bridge.tick(cx)?;
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let name = text_arg(cx, args.get(1)).unwrap_or_default();
        let what = format!("{}.{name}", info.qualified());
        let class = (info.kind == Kind::Module && reflect::is_public_name(&name))
            .then(|| object.getattr(name.as_str()).ok())
            .flatten()
            .and_then(|value| value.cast_into::<PyType>().ok())
            .filter(|class| reflect::adsk_module(class).is_some());
        match class {
            Some(class) => bridge.wrap(cx, py, class.as_any(), Kind::Class),
            None => Err(bridge.throw(
                cx,
                Failure::new(
                    "NO_MEMBER",
                    format!("{} has no class '{name}'.", info.qualified()),
                )
                .member(what),
            )),
        }
    })
}

/// `eq(a, b)`: whether two handles are the same Fusion object. Fusion hands out a new Python
/// object each time it is asked for one, so wrappers of one entity are not `===`.
fn equal<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    Python::attach(|py| {
        let (a, _) = bridge.slot(cx, py, args.get(0))?;
        let (b, _) = bridge.slot(cx, py, args.get(1))?;
        Ok(Val::bool(a.eq(&b).unwrap_or(false)))
    })
}

/// The name of an object, when it has one.
fn name_of(object: &Bound<'_, PyAny>, info: &TypeInfo) -> Option<String> {
    (info.kind == Kind::Instance && info.props.iter().any(|prop| prop.name == "name"))
        .then(|| object.getattr("name").ok()?.extract::<String>().ok())
        .flatten()
}

/// `label(h)`: what a wrapped object prints as.
fn label<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let text = match name_of(&object, &info) {
            Some(name) => format!("[{} {name:?}]", info.qualified()),
            None => format!("[{}]", info.qualified()),
        };
        Ok(cx.string(&text))
    })
}

/// `brief(h)`: what a wrapped object becomes in a script's result or in JSON.
fn brief<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    Python::attach(|py| {
        let (object, info) = bridge.slot(cx, py, args.get(0))?;
        let out = cx.object();
        let key = match info.kind {
            Kind::Instance => "$type",
            Kind::Class => "$class",
            Kind::Module => "$module",
        };
        let qualified = cx.string(&info.qualified());
        cx.set(out, key, qualified)?;
        if info.kind != Kind::Instance {
            return Ok(out);
        }
        if let Some(name) = name_of(&object, &info) {
            let name = cx.string(&name);
            cx.set(out, "name", name)?;
        }
        // Points and vectors are their coordinates.
        if matches!(
            info.class.as_str(),
            "Point3D" | "Vector3D" | "Point2D" | "Vector2D"
        ) {
            for axis in ["x", "y", "z"] {
                if let Some(value) = object
                    .getattr(axis)
                    .ok()
                    .and_then(|v| v.extract::<f64>().ok())
                {
                    cx.set(out, axis, Val::num(value))?;
                }
            }
        }
        Ok(out)
    })
}

/// `describe(target)`: the members of a wrapped object or class, for a script to look around.
fn describe<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    Python::attach(|py| {
        let (_, info) = bridge.slot(cx, py, args.get(0))?;
        let text = json!({
            "type": info.qualified(),
            "properties": info.props.iter().map(|p| {
                if p.readonly { format!("{} (read-only)", p.name) } else { p.name.clone() }
            }).collect::<Vec<_>>(),
            "methods": info.methods.iter().map(|m| format!("{}({})", m.name, m.params.join(", "))).collect::<Vec<_>>(),
            "constants": info.consts.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(),
        });
        json_to_val(cx, &text)
    })
}

/// Builds the error for a mistake the prelude caught (a member that does not exist, an assignment
/// to a namespace), so it is remembered for the run's outcome like any other failure.
fn fail<'a>(bridge: &Bridge, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
    let code = match text_arg(cx, args.get(0)).as_deref() {
        Some("NO_MEMBER") => "NO_MEMBER",
        Some("READ_ONLY") => "READ_ONLY",
        _ => "SCRIPT_ERROR",
    };
    let mut failure = Failure::new(code, text_arg(cx, args.get(1)).unwrap_or_default());
    failure.member = text_arg(cx, args.get(2));
    Ok(bridge.throw(cx, failure))
}
