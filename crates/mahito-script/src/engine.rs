//! Runs a script against a host.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use psychoscript::{Args, Diagnostic, HostCtx, HostFunction, HostValue, Limits, Runtime, Val};
use serde_json::{Value as Json, json};

use crate::builtins::{self, Builtin};
use crate::host::{Class, Failure, Host, Kind, Object, Value};
use crate::policy::{self, Cap, Caps, PathError, Use};

const PRELUDE: &str = include_str!("prelude.js");
/// The deepest a value may nest where it crosses between a script and its host.
const MAX_DEPTH: usize = 64;

/// What to run.
#[derive(Clone, Copy, Debug)]
pub enum Job<'a> {
    Script(&'a str),
    /// One of Mahito's own scripts, with the capabilities that one is given.
    Builtin(&'static Builtin),
}

/// How to run it.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub params: Json,
    pub caps: Caps,
    /// The folder file paths are kept in.
    pub project: Option<PathBuf>,
    /// Limits by name, as in [`Options::limit`]; anything left out has its default.
    pub limits: Json,
}

impl Options {
    fn limit(&self, name: &str) -> u64 {
        let default = match name {
            "timeout_ms" => 120_000,
            // Generous on purpose: the time limit is what stops a runaway script.
            "max_steps" => 5_000_000_000,
            "max_heap_mb" => 512,
            "max_output_bytes" => 256 << 10,
            "max_result_bytes" => 32 << 20,
            "max_objects" => 2_000_000,
            _ => 10_000_000, // max_host_calls
        };
        self.limits.get(name).and_then(Json::as_u64).filter(|n| *n > 0).unwrap_or(default)
    }
}

/// Runs a script that may change the design, and reports what it changed.
///
/// The outcome is `{ok, result, logs, changed, issues, stats}`, or `{ok: false, error, ...}`.
/// Undoing a failed run's changes is up to the caller, who knows how.
pub fn edit(host: &Arc<dyn Host>, source: &str, options: &Options) -> Json {
    let quiet = |name: &str, params: Json| {
        let Some(builtin) = builtins::find(name) else { return Json::Null };
        let own = Options { params, project: options.project.clone(), ..Options::default() };
        execute(host, Job::Builtin(builtin), &own)["result"].take()
    };
    let before = quiet("digest", Json::Null);
    let mut out = execute(host, Job::Script(source), options);
    if out["ok"] == true {
        let after = quiet("changes", json!({ "before": before }));
        out["changed"] = after["changed"].clone();
        out["issues"] = after["issues"].clone();
    }
    out
}

/// Runs a script. Nothing it does makes this fail: that is what the outcome is for.
pub fn execute(host: &Arc<dyn Host>, job: Job<'_>, options: &Options) -> Json {
    let (source, caps, trusted) = match job {
        Job::Script(source) => (source.to_owned(), options.caps, false),
        Job::Builtin(b) => (format!("return await ({})(ma.params, __mh_service)", b.source.trim_end()), b.caps(), true),
    };
    // What a built-in may do is its own; which files it may touch is up to whoever asked for it.
    let files = if options.caps.has(Cap::Fs) { Caps::none().with(Cap::Fs) } else { Caps::none() };
    let bridge = Arc::new(Bridge {
        host: host.clone(),
        params: options.params.clone(),
        caps,
        files,
        trusted,
        project: options.project.clone(),
        max_objects: options.limit("max_objects") as usize,
        max_calls: options.limit("max_host_calls"),
        started: Instant::now(),
        state: Mutex::default(),
    });

    // The script is the body of an async function, so `return` and `await` work at its top level.
    // It starts on a line of its own; the lines before it are ours, and errors are reported at
    // the script's own lines.
    let library = builtins::library();
    let service = if trusted { "const __mh_service = __mh.service;" } else { "" };
    let head = format!("{}\n__mh_library({library});\n{service}\n", PRELUDE.trim_end());
    let first = head.matches('\n').count() as u32 + 2;
    let last = first + source.matches('\n').count() as u32;
    let program = format!("{head}return __mh_out(await (async () => {{\n{source}\n}})());\n");

    let table = bridge.table();
    let runtime = Runtime::make()
        .globals(move |_| [("__mh", table.clone())])
        .limits(Limits {
            timeout_ms: Some(options.limit("timeout_ms")),
            max_steps: Some(options.limit("max_steps")),
            max_heap_bytes: Some(options.limit("max_heap_mb") << 20),
            max_output_bytes: Some(options.limit("max_output_bytes") as usize),
            max_result_bytes: Some(options.limit("max_result_bytes") as usize),
            ..Limits::default()
        })
        .program_lines(first, last);
    let started = Instant::now();
    let outcome = runtime.execute(program.as_str());
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    drop(runtime);

    let state = bridge.state();
    let mut out = match &outcome.result {
        Ok(result) => json!({ "ok": true, "result": result.to_json() }),
        Err(d) => json!({ "ok": false, "error": describe_error(d, first, last, state.last_failure.as_ref()) }),
    };
    out["logs"] = json!(outcome.log_lines());
    if outcome.truncated {
        out["truncated"] = json!(true);
    }
    // The first request that failed, kept even when the script caught it: a script that swallows
    // an error and reports success is otherwise hard to see through.
    if let Some(failure) = &state.first_failure {
        out["first_error"] = failure.to_json();
    }
    out["stats"] = json!({
        "host_calls": state.calls,
        "objects": host.objects(),
        "elapsed_ms": (elapsed * 10.0).round() / 10.0,
    });
    out
}

fn describe_error(diagnostic: &Diagnostic, first: u32, last: u32, host: Option<&Failure>) -> Json {
    let text = diagnostic.message_lossy();
    let kind = diagnostic.kind.name();
    let mut error = match host.filter(|f| text.contains(&f.message)) {
        Some(failure) => failure.to_json(),
        None => json!({ "code": match kind {
            "ParseError" | "UnsupportedSyntax" => "SYNTAX_ERROR",
            _ if kind.ends_with("Exceeded") => "LIMIT",
            _ => "SCRIPT_ERROR",
        }}),
    };
    let mut message = renumber(&text, first, last);
    match diagnostic.location {
        Some((line, column)) if (first..=last).contains(&line) => {
            error["line"] = json!(line - first + 1);
            error["column"] = json!(column);
        }
        // Past the last line is the wrapper that closes the script: it stopped short.
        Some((line, _)) if line > last && error["code"] == "SYNTAX_ERROR" => {
            message = "The script ends before a bracket, string or statement is closed.".to_owned();
            error["line"] = json!(last - first + 1);
        }
        _ => {}
    }
    // The stack and the generic prefix say nothing the fields beside the message do not.
    let lines: Vec<&str> = message.lines().filter(|l| !l.trim_start().starts_with("at ")).collect();
    let message = lines.join("\n");
    let message = message.trim();
    error["message"] = json!(message.strip_prefix("Error: ").unwrap_or(message));
    let suggestions = diagnostic.suggestions_lossy();
    if !suggestions.is_empty() {
        error["suggestions"] = json!(suggestions);
    }
    error
}

/// A source excerpt in an error (`> 269 | const b = a +* 2;`) counts lines in the whole program.
/// This counts them in the script instead, and leaves out the lines that are not the script's.
fn renumber(message: &str, first: u32, last: u32) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut ours = true;
    for line in message.lines() {
        let trimmed = line.trim_start();
        let body = trimmed.trim_start_matches('>').trim_start();
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && body[digits..].starts_with(" |") {
            let number: u32 = body[..digits].parse().unwrap_or(0);
            ours = (first..=last).contains(&number);
            if ours {
                let mark = if trimmed.starts_with('>') { '>' } else { ' ' };
                out.push(format!("{mark} {:>4}{}", number - first + 1, &body[digits..]));
            }
        } else if body == "|" || body.starts_with("| ") && body[2..].trim() == "^" {
            if ours {
                out.push(format!("       {body}"));
            }
        } else {
            ours = true;
            out.push(line.to_owned());
        }
    }
    out.join("\n").trim_end().to_owned()
}

type R<'a> = Result<Val<'a>, Val<'a>>;
type Entry = for<'a> fn(&Bridge, &mut HostCtx<'a>, Args<'a>) -> Result<Val<'a>, Refused<'a>>;

/// Why an entry of the host table throws: a failure of ours, or a value already thrown.
enum Refused<'a> {
    Failure(Failure),
    Thrown(Val<'a>),
}

impl From<Failure> for Refused<'_> {
    fn from(failure: Failure) -> Self {
        Refused::Failure(failure)
    }
}

impl<'a> From<Val<'a>> for Refused<'a> {
    fn from(value: Val<'a>) -> Self {
        Refused::Thrown(value)
    }
}

type Q<'a, T = Val<'a>> = Result<T, Refused<'a>>;

#[derive(Default)]
struct State {
    calls: u64,
    first_failure: Option<Failure>,
    last_failure: Option<Failure>,
}

/// One run's way to its host: every request passes here and is checked against the policy, so a
/// script that forges handles or calls the table directly gets nothing more by it.
struct Bridge {
    host: Arc<dyn Host>,
    params: Json,
    caps: Caps,
    /// `fs` or nothing: whether file paths may leave the project folder.
    files: Caps,
    trusted: bool,
    project: Option<PathBuf>,
    max_objects: usize,
    max_calls: u64,
    started: Instant,
    state: Mutex<State>,
}

impl Bridge {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The host table, the script's global `__mh`.
    fn table(self: &Arc<Self>) -> HostValue {
        let entries: [(&str, Entry); 19] = [
            ("dynamic", |_, cx, a| Ok(cx.host_items(a.get(0), a.get(1), a.get(2))?)),
            ("global", |_, cx, a| {
                let name = text(cx, a.get(0));
                cx.set_global(&name, a.get(1))?;
                Ok(Val::undefined())
            }),
            ("namespaces", |b, cx, _| {
                let list = b.host.namespaces().into_iter().map(|(n, o)| (n, Value::Object(o))).collect();
                b.pairs(cx, list)
            }),
            ("roots", |b, cx, _| {
                let list = b.host.roots()?;
                b.pairs(cx, list)
            }),
            ("params", |b, cx, _| b.give(cx, &Value::from(&b.params), 0)),
            ("class", |b, cx, a| {
                let info = a.get(0).as_f64().and_then(|c| b.host.class(c as u32));
                let info = info.ok_or_else(|| Failure::new("SCRIPT_ERROR", "There is no such class."))?;
                Ok(cx.string(&info.to_json().to_string()))
            }),
            ("get", Bridge::get),
            // A read that may fail quietly, for reports on objects in any state.
            ("peek", |b, cx, a| {
                b.tick()?;
                let (handle, class) = b.object(a.get(0))?;
                let name = text(cx, a.get(1));
                let Some(prop) = class.props.iter().find(|p| p.name == name) else { return Ok(Val::undefined()) };
                match b.allow(&class, &name, Use::Get).and_then(|()| b.host.get(handle, &class, prop)) {
                    Ok(value) => b.give(cx, &value, 0),
                    Err(_) => Ok(Val::undefined()),
                }
            }),
            ("set", Bridge::set),
            ("call", Bridge::call),
            ("member", Bridge::member),
            ("same", |b, _, a| {
                let handle = |i| a.get(i).as_f64().unwrap_or(-1.0) as u32;
                Ok(Val::bool(b.host.same(handle(0), handle(1))))
            }),
            ("label", |b, cx, a| {
                let (handle, class) = b.object(a.get(0))?;
                let label = match b.name_of(handle, &class) {
                    Some(name) => format!("[{} {name:?}]", class.qualified()),
                    None => format!("[{}]", class.qualified()),
                };
                Ok(cx.string(&label))
            }),
            ("brief", Bridge::brief),
            ("members", |b, cx, a| {
                let (_, class) = b.object(a.get(0))?;
                b.give(cx, &Value::from(&class.members()), 0)
            }),
            ("describe", |b, cx, a| {
                let limit = a.get(1).as_f64().unwrap_or(40.0) as usize;
                let target = text(cx, a.get(0));
                let found = b.host.describe(&target, limit)?;
                b.give(cx, &found, 0)
            }),
            ("missing", |b, cx, a| {
                let class = a.get(0).as_f64().and_then(|c| b.host.class(c as u32));
                let class = class.ok_or_else(|| Failure::new("SCRIPT_ERROR", "There is no such class."))?;
                let (key, guess) = (text(cx, a.get(1)), text(cx, a.get(2)));
                let what = class.qualified();
                let failure = Failure::new(
                    "NO_MEMBER",
                    format!("{what} has no member '{key}'.{guess} {}", b.host.missing(&class)).trim_end(),
                );
                Ok(b.throw(cx, failure.member(format!("{what}.{key}"))))
            }),
            ("fail", |b, cx, a| {
                let code = if text(cx, a.get(0)) == "READ_ONLY" { "READ_ONLY" } else { "SCRIPT_ERROR" };
                let message = text(cx, a.get(1));
                Ok(b.throw(cx, Failure::new(code, message)))
            }),
            ("service", |b, cx, a| {
                if !b.trusted {
                    return Err(Failure::new("DENIED", "That is for Mahito's own scripts.").into());
                }
                let name = text(cx, a.get(0));
                let mut args = Vec::new();
                for i in 1..4 {
                    args.push(b.take(cx, a.get(i), 0)?);
                }
                let got = match b.service(&name, &args) {
                    Some(got) => got?,
                    None => b.host.service(&name, &args)?,
                };
                b.give(cx, &got, 0)
            }),
        ];
        HostValue::object(entries.map(|(name, entry)| {
            let bridge = self.clone();
            (name, HostValue::Function(HostFunction::direct(move |cx, args| bridge.run(entry, cx, args))))
        }))
    }

    fn run<'a>(&self, entry: Entry, cx: &mut HostCtx<'a>, args: Args<'a>) -> R<'a> {
        entry(self, cx, args).map_err(|refused| match refused {
            Refused::Failure(failure) => self.throw(cx, failure),
            Refused::Thrown(value) => value,
        })
    }

    /// Makes the error a script catches, and remembers it for the run's outcome.
    fn throw<'a>(&self, cx: &mut HostCtx<'a>, failure: Failure) -> Val<'a> {
        let error = cx.error(&failure.message);
        let fields = [
            ("code", Some(failure.code)),
            ("member", failure.member.as_deref()),
            ("capability", failure.capability),
            ("hint", failure.hint.as_deref()),
        ];
        for (key, value) in fields {
            if let Some(value) = value {
                let value = cx.string(value);
                let _ = cx.set(error, key, value);
            }
        }
        let mut state = self.state();
        state.first_failure.get_or_insert_with(|| failure.clone());
        state.last_failure = Some(failure);
        error
    }

    fn tick(&self) -> Result<(), Failure> {
        let mut state = self.state();
        state.calls += 1;
        if state.calls > self.max_calls {
            let message = format!("The script made more than {} calls into {}.", self.max_calls, self.host.name());
            return Err(Failure::new("LIMIT", message).hint("Do less in one script."));
        }
        Ok(())
    }

    fn object(&self, handle: Val<'_>) -> Result<(u32, Arc<Class>), Failure> {
        handle
            .as_f64()
            .filter(|h| h.fract() == 0.0 && (0.0..4e9).contains(h))
            .and_then(|h| Some((h as u32, self.host.class(self.host.class_of(h as u32)?)?)))
            .ok_or_else(|| Failure::new("TYPE_ERROR", format!("That is not an object of {}.", self.host.name())))
    }

    fn denied(&self, what: String, cap: Cap) -> Failure {
        let (why, name) = (cap.reason(), cap.name());
        let message = format!(
            "{what} is blocked: {why}. It needs the '{name}' capability, which only the person running Mahito can grant (--allow {name}).",
        );
        Failure {
            code: "DENIED",
            message,
            member: Some(what),
            capability: Some(cap.name()),
            hint: cap.instead().map(str::to_owned),
        }
    }

    fn allow(&self, class: &Class, member: &str, how: Use) -> Result<(), Failure> {
        let what = format!("{}.{member}", class.qualified());
        if how == Use::Call
            && !self.trusted
            && let Some((why, command)) = policy::command_only_in(&class.lineage, member)
        {
            return Err(Failure::new("DENIED", format!("{what} does not work from a script: {why}."))
                .member(what)
                .hint(format!("Use the {command} command once the script is done.")));
        }
        match policy::member_rule_in(&class.lineage, member, how) {
            Some(cap) if !self.caps.has(cap) => Err(self.denied(what, cap)),
            _ => Ok(()),
        }
    }

    // --- values ----------------------------------------------------------------------------

    fn pairs<'a>(&self, cx: &mut HostCtx<'a>, list: Vec<(String, Value)>) -> Q<'a> {
        let list = list.into_iter().map(|(name, value)| Value::List(vec![Value::Str(name), value])).collect();
        self.give(cx, &Value::List(list), 0)
    }

    /// A value of the host's, as the script gets it.
    fn give<'a>(&self, cx: &mut HostCtx<'a>, value: &Value, depth: usize) -> Q<'a> {
        if depth > MAX_DEPTH {
            return Err(Failure::new("TYPE_ERROR", "A value is nested too deeply.").into());
        }
        Ok(match value {
            Value::Null => Val::null(),
            Value::Bool(b) => Val::bool(*b),
            Value::Num(n) => Val::num(*n),
            Value::Str(s) => cx.string(s),
            Value::Bytes(b) => cx.new_bytes(b),
            Value::List(list) => {
                let mut out = Vec::with_capacity(list.len());
                for item in list {
                    out.push(self.give(cx, item, depth + 1)?);
                }
                cx.array(&out)
            }
            Value::Map(map) => {
                let out = cx.object();
                for (key, item) in map {
                    let item = self.give(cx, item, depth + 1)?;
                    cx.set(out, key, item)?;
                }
                out
            }
            Value::Object(object) => return self.wrap(cx, *object),
        })
    }

    fn wrap<'a>(&self, cx: &mut HostCtx<'a>, object: Object) -> Q<'a> {
        let class = self.host.class(object.class).ok_or_else(|| Failure::new("INTERNAL", "An object has no class."))?;
        if class.kind != Kind::Module {
            let events = (class.is_event && class.kind == Kind::Instance).then_some(Cap::Events);
            if let Some(cap) = policy::class_rule_in(&class.lineage).or(events).filter(|cap| !self.caps.has(*cap)) {
                return Err(self.denied(class.qualified(), cap).into());
            }
        }
        if self.host.objects() > self.max_objects {
            let message = format!("The script holds more than {} objects.", self.max_objects);
            let hint = "Read what you need from each object inside the loop instead of keeping them all.";
            return Err(Failure::new("LIMIT", message).hint(hint).into());
        }
        let wrap = cx.get_global("__mh_wrap")?;
        let args = [Val::num(f64::from(object.handle)), Val::num(f64::from(object.class))];
        Ok(cx.call(wrap, Val::undefined(), &args)?)
    }

    fn handle_in<'a>(&self, cx: &mut HostCtx<'a>, value: Val<'a>) -> Option<Val<'a>> {
        if value.is_null() || cx.type_of(value) != "object" {
            return None;
        }
        cx.get(value, "__h").ok().filter(|handle| handle.as_f64().is_some())
    }

    /// A value of the script's, as the host gets it.
    fn take<'a>(&self, cx: &mut HostCtx<'a>, value: Val<'a>, depth: usize) -> Q<'a, Value> {
        if depth > MAX_DEPTH {
            return Err(Failure::new("TYPE_ERROR", "A value is nested too deeply.").into());
        }
        if value.is_undefined() || value.is_null() {
            return Ok(Value::Null);
        }
        if let Some(b) = value.as_bool() {
            return Ok(Value::Bool(b));
        }
        if let Some(n) = value.as_f64() {
            return Ok(Value::Num(n));
        }
        if let Some(s) = cx.text(value) {
            return Ok(Value::Str(s.into_owned()));
        }
        let kind = cx.type_of(value);
        if kind != "object" {
            let mut message = format!("{} cannot take a {kind}", self.host.name());
            message += if kind == "function" { ": scripts have no callbacks or event handlers." } else { "." };
            return Err(Failure::new("TYPE_ERROR", message).into());
        }
        if let Some(handle) = self.handle_in(cx, value) {
            let (handle, _) = self.object(handle)?;
            let class = self.host.class_of(handle).unwrap_or_default();
            return Ok(Value::Object(Object { handle, class }));
        }
        if let Some(bytes) = cx.bytes(value) {
            return Ok(Value::Bytes(bytes.to_vec()));
        }
        if cx.is_array(value) {
            let length = match cx.array_len(value) {
                Some(length) => length,
                None => cx.get(value, "length")?.as_f64().unwrap_or(0.0) as usize,
            };
            let mut out = Vec::with_capacity(length);
            for i in 0..length {
                let item = cx.get_index(value, i as u32)?;
                out.push(self.take(cx, item, depth + 1)?);
            }
            return Ok(Value::List(out));
        }
        let mut fields = Vec::new();
        cx.for_each_own(value, |key, item| {
            fields.push((key.to_owned(), item));
            Ok(())
        })?;
        let mut out = Vec::with_capacity(fields.len());
        for (key, item) in fields {
            out.push((key, self.take(cx, item, depth + 1)?));
        }
        Ok(Value::Map(out))
    }

    // --- files -----------------------------------------------------------------------------

    /// Checks a file path and makes it absolute.
    fn confine(&self, what: &str, value: Value) -> Result<Value, Failure> {
        match value {
            Value::Str(given) => Ok(Value::Str(self.path(what, &given)?)),
            Value::List(list) => {
                list.into_iter().map(|item| self.confine(what, item)).collect::<Result<_, _>>().map(Value::List)
            }
            other => Ok(other),
        }
    }

    fn path(&self, what: &str, given: &str) -> Result<String, Failure> {
        let project = self.project.as_deref();
        let refuse = |message: String, hint: &str| {
            let mut failure = Failure::new("OUTSIDE_PROJECT", message).member(what).hint(hint);
            failure.capability = Some(Cap::Fs.name());
            failure
        };
        match policy::resolve_path(given, project, self.files) {
            Ok(path) => {
                // Fusion does not make folders: an export into one that is not there reports
                // success and writes nothing. Only ever done inside the project folder.
                if policy::resolve_path(given, project, Caps::none()).is_ok()
                    && let Some(parent) = path.parent()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                Ok(path.to_string_lossy().into_owned())
            }
            Err(PathError::NoProject) => Err(refuse(
                format!("{what} takes a file path, and this run has no project folder to keep files in."),
                "Run with a project folder (--project DIR).",
            )),
            Err(PathError::Outside { resolved, project }) => Err(refuse(
                format!(
                    "{what} was given {given:?}, which is {} and outside the project folder {}.",
                    resolved.display(),
                    project.display()
                ),
                Cap::Fs.instead().unwrap_or_default(),
            )),
        }
    }

    /// Checks text no name marks as a file path. What reads as a path outside the project folder
    /// is refused all the same, because the API takes paths in places that do not say so.
    fn guard(&self, what: &str, value: &Value) -> Result<(), Failure> {
        match value {
            Value::Str(text) if !self.files.has(Cap::Fs) && policy::looks_like_path(text) => {
                let inside = Path::new(text).is_absolute()
                    && policy::resolve_path(text, self.project.as_deref(), self.files).is_ok();
                if inside {
                    return Ok(());
                }
                let mut failure = Failure::new(
                    "OUTSIDE_PROJECT",
                    format!("{what} was given {text:?}, which reads as a file path outside the project folder."),
                )
                .member(what)
                .hint(
                    "Give a path inside the project folder (a relative path is taken from it). \
                     Only the person running Mahito can lift this, with --allow fs.",
                );
                failure.capability = Some(Cap::Fs.name());
                Err(failure)
            }
            Value::List(list) => list.iter().try_for_each(|item| self.guard(what, item)),
            Value::Map(map) => map.iter().try_for_each(|(_, item)| self.guard(what, item)),
            _ => Ok(()),
        }
    }

    // --- services --------------------------------------------------------------------------

    /// What the engine itself does for a built-in script, or nothing if that is the host's to do.
    fn service(&self, name: &str, args: &[Value]) -> Option<Result<Value, Failure>> {
        let word = |i: usize| match args.get(i) {
            Some(Value::Str(text)) => text.as_str(),
            _ => "",
        };
        // Every path comes in through here, whichever service it is for.
        let path = || self.path("The file", word(0)).map(PathBuf::from);
        let broken = |path: &Path, e: std::io::Error| {
            Failure::new("FILE_ERROR", format!("{} could not be read: {e}.", path.display()))
        };
        Some(match name {
            "fail" => {
                let code = CODES.iter().find(|code| **code == word(0)).copied().unwrap_or("SCRIPT_ERROR");
                let failure = Failure::new(code, word(1));
                Err(if word(2).is_empty() { failure } else { failure.hint(word(2)) })
            }
            "clock" => Ok(Value::Num(self.started.elapsed().as_secs_f64() * 1000.0)),
            "path" => path().map(|p| p.to_string_lossy().into_owned().into()),
            "folder" => path().and_then(|p| {
                std::fs::create_dir_all(&p).map_err(|e| broken(&p, e))?;
                Ok(p.to_string_lossy().into_owned().into())
            }),
            "stat" => path().map(|p| p.metadata().ok().filter(|m| m.is_file()).map_or(Value::Null, |m| about(&p, &m))),
            "files" => path().and_then(|p| {
                let mut list: Vec<PathBuf> =
                    p.read_dir().map_err(|e| broken(&p, e))?.filter_map(|e| Some(e.ok()?.path())).collect();
                list.sort();
                let files = list.iter().filter_map(|p| Some((p, p.metadata().ok().filter(|m| m.is_file())?)));
                Ok(Value::List(files.map(|(p, m)| about(p, &m)).collect()))
            }),
            "base64" => path().and_then(|p| Ok(base64(&std::fs::read(&p).map_err(|e| broken(&p, e))?).into())),
            _ => return None,
        })
    }

    // --- requests --------------------------------------------------------------------------

    fn get<'a>(&self, cx: &mut HostCtx<'a>, args: Args<'a>) -> Q<'a> {
        self.tick()?;
        let (handle, class) = self.object(args.get(0))?;
        let prop = member_at(&class.props, args.get(1))?;
        self.allow(&class, &prop.name, Use::Get)?;
        let value = self.host.get(handle, &class, prop)?;
        self.give(cx, &value, 0)
    }

    fn set<'a>(&self, cx: &mut HostCtx<'a>, args: Args<'a>) -> Q<'a> {
        self.tick()?;
        let (handle, class) = self.object(args.get(0))?;
        let prop = member_at(&class.props, args.get(1))?;
        let what = format!("{}.{}", class.qualified(), prop.name);
        if prop.readonly {
            return Err(Failure::new("READ_ONLY", format!("{what} is read-only.")).member(what).into());
        }
        self.allow(&class, &prop.name, Use::Set)?;
        let value = self.take(cx, args.get(2), 0)?;
        let on = !matches!(value, Value::Bool(false) | Value::Null) && value != Value::Num(0.0);
        if let Some(cap) = policy::switch_rule(&prop.name, on).filter(|cap| !self.caps.has(*cap)) {
            return Err(self.denied(what, cap).into());
        }
        let value = if policy::is_path_name(&prop.name) {
            self.confine(&what, value)?
        } else {
            self.guard(&what, &value)?;
            value
        };
        self.host.set(handle, &class, prop, value)?;
        Ok(Val::undefined())
    }

    /// Calls a method. A plain object as the last argument gives arguments by name.
    fn call<'a>(&self, cx: &mut HostCtx<'a>, args: Args<'a>) -> Q<'a> {
        self.tick()?;
        let (handle, class) = self.object(args.get(0))?;
        let method = member_at(&class.methods, args.get(1))?;
        let what = format!("{}.{}", class.qualified(), method.name);
        self.allow(&class, &method.name, Use::Call)?;
        let Value::List(mut given) = self.take(cx, args.get(2), 0)? else { return Ok(Val::undefined()) };
        let mut named = match given.pop() {
            Some(Value::Map(map)) => map,
            Some(other) => {
                given.push(other);
                Vec::new()
            }
            None => Vec::new(),
        };
        for (i, value) in given.iter_mut().enumerate() {
            if method.takes_path(i) {
                *value = self.confine(&what, value.clone())?;
            } else {
                self.guard(&what, value)?;
            }
        }
        for (name, value) in &mut named {
            if policy::is_path_name(name) {
                *value = self.confine(&what, value.clone())?;
            } else {
                self.guard(&what, value)?;
            }
        }
        let result = self.host.call(handle, &class, method, given, named)?;
        self.give(cx, &result, 0)
    }

    fn member<'a>(&self, cx: &mut HostCtx<'a>, args: Args<'a>) -> Q<'a> {
        self.tick()?;
        let (handle, class) = self.object(args.get(0))?;
        let name = text(cx, args.get(1));
        match self.host.member(handle, &name)? {
            Some(object) => self.wrap(cx, object),
            None => {
                let what = class.qualified();
                let message = format!("{what} has no class '{name}'. {}", self.host.missing(&class));
                Err(Failure::new("NO_MEMBER", message.trim_end()).member(format!("{what}.{name}")).into())
            }
        }
    }

    fn name_of(&self, handle: u32, class: &Class) -> Option<String> {
        let prop = class.props.iter().find(|p| class.kind == Kind::Instance && p.name == "name")?;
        match self.host.get(handle, class, prop) {
            Ok(Value::Str(name)) => Some(name),
            _ => None,
        }
    }

    /// What an object becomes in a script's result.
    fn brief<'a>(&self, cx: &mut HostCtx<'a>, args: Args<'a>) -> Q<'a> {
        let (handle, class) = self.object(args.get(0))?;
        let key = match class.kind {
            Kind::Instance => "$type",
            Kind::Class => "$class",
            Kind::Module => "$module",
        };
        let mut out = vec![(key.to_owned(), Value::Str(class.qualified()))];
        if let Some(name) = self.name_of(handle, &class) {
            out.push(("name".into(), Value::Str(name)));
        }
        // Points and vectors are their coordinates.
        if matches!(class.name.as_str(), "Point3D" | "Vector3D" | "Point2D" | "Vector2D")
            && class.kind == Kind::Instance
        {
            for prop in class.props.iter().filter(|p| ["x", "y", "z"].contains(&p.name.as_str())) {
                out.push((prop.name.clone(), self.host.get(handle, &class, prop)?));
            }
        }
        self.give(cx, &Value::Map(out), 0)
    }
}

/// The error codes a built-in script can fail with.
const CODES: &[&str] = &["BAD_PARAMS", "NO_DESIGN", "NO_CAM", "NO_TOOLPATH", "NEEDS_FUSION", "FUSION_ERROR", "LIMIT"];

fn about(path: &Path, file: &std::fs::Metadata) -> Value {
    let modified = file.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    Value::Map(vec![
        ("path".into(), path.to_string_lossy().into_owned().into()),
        ("bytes".into(), (file.len() as f64).into()),
        ("modified".into(), modified.map_or(0.0, |t| t.as_secs_f64()).into()),
    ])
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().fold(0u32, |w, b| w << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let digit = DIGITS[(word >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= chunk.len() { digit as char } else { '=' });
        }
    }
    out
}

fn member_at<'m, T>(list: &'m [T], index: Val<'_>) -> Result<&'m T, Failure> {
    index
        .as_f64()
        .and_then(|i| list.get(i as usize))
        .ok_or_else(|| Failure::new("NO_MEMBER", "There is no such member."))
}

fn text<'a>(cx: &mut HostCtx<'a>, value: Val<'a>) -> String {
    cx.text(value).map(|t| t.into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_excerpt_is_numbered_as_the_script_is() {
        let message = "SyntaxError: Unexpected token '*'.\n\n  268 | const a = 1;\n> 269 | const b = a +* 2;\n      |              ^";
        assert_eq!(
            renumber(message, 268, 270),
            "SyntaxError: Unexpected token '*'.\n\n     1 | const a = 1;\n>    2 | const b = a +* 2;\n       |              ^"
        );
        let past = "SyntaxError: Unexpected token '}'.\n\n  269 | return (a +\n> 270 | })());\n      | ^";
        assert_eq!(renumber(past, 268, 269), "SyntaxError: Unexpected token '}'.\n\n     2 | return (a +");
        assert_eq!(renumber("Error: plain", 10, 20), "Error: plain");
    }

    #[test]
    fn bytes_become_base64() {
        for (bytes, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }
}
