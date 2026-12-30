//! Mahito's script engine, as the Python extension module `_mahito` that the add-in loads inside
//! Fusion.
//!
//! A script is Psychoscript: confined JavaScript with no file, network or process access of its
//! own. This crate runs one on the calling thread (Fusion's main thread) with Fusion's object
//! model mirrored into it, so each property read or method call is a direct call into Fusion's
//! API. What the script may reach is decided by [`policy`]; how much it may do, by the limits of
//! the run.
//!
//! The engine does not know about undo, documents or sessions. The add-in runs it inside a Fusion
//! command, which is what makes a script one undo step and lets a failed one roll back.

mod bridge;
pub mod policy;
mod reflect;

use std::path::PathBuf;
use std::time::Instant;

use psychoscript::{Diagnostic, Limits, Runtime};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{Value as Json, json};

use bridge::{Bridge, Setup};
use policy::{Cap, Caps};

/// Evaluated before every script; see the file.
const PRELUDE: &str = include_str!("prelude.js");

/// The limits of a run, with the defaults a script gets when the caller names none.
struct RunLimits {
    timeout_ms: u64,
    max_steps: u64,
    max_heap_bytes: u64,
    max_output_bytes: usize,
    max_result_bytes: usize,
    max_objects: usize,
    max_host_calls: u64,
}

impl RunLimits {
    fn from_json(limits: &Json) -> Self {
        let number = |key: &str, default: u64| {
            limits
                .get(key)
                .and_then(Json::as_u64)
                .filter(|n| *n > 0)
                .unwrap_or(default)
        };
        RunLimits {
            timeout_ms: number("timeout_ms", 120_000),
            // Generous on purpose: the time limit is what stops a runaway script. Psychoscript runs
            // tens of millions of steps a second, and a script that builds a few thousand points
            // must not trip over a step count.
            max_steps: number("max_steps", 5_000_000_000),
            max_heap_bytes: number("max_heap_mb", 512) << 20,
            max_output_bytes: number("max_output_bytes", 256 << 10) as usize,
            max_result_bytes: number("max_result_bytes", 4 << 20) as usize,
            max_objects: number("max_objects", 1_000_000) as usize,
            max_host_calls: number("max_host_calls", 5_000_000),
        }
    }
}

/// Runs one script against the objects given and returns its outcome as JSON text.
///
/// - `roots`: the objects the script starts from, by global name (`app`, `design`, `root`, ...).
///   A value of `None` makes the global null.
/// - `namespaces`: the API modules, by the name under the script's `adsk` (`core`, `fusion`, `cam`).
/// - `options`: JSON text: `allow` (capability names), `project` (the folder file paths are kept
///   in), `params` (the script's parameters), `commands` (the names `ma` offers) and `limits`.
/// - `command`: `command(name, params)`, which runs one of Mahito's own commands for `ma`.
///
/// The outcome is `{ok: true, result, logs, stats}` or `{ok: false, error, logs, stats}`. It never
/// raises for anything the script does: only for arguments the add-in got wrong.
#[pyfunction]
#[pyo3(signature = (source, roots, namespaces, options, command=None))]
fn run(
    py: Python<'_>,
    source: &str,
    roots: &Bound<'_, PyDict>,
    namespaces: &Bound<'_, PyDict>,
    options: &str,
    command: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
    let options: Json = serde_json::from_str(options)
        .map_err(|error| PyValueError::new_err(format!("options is not JSON: {error}")))?;
    let mut caps = Caps::none();
    for name in options
        .get("allow")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let name = name.as_str().unwrap_or_default();
        let cap = Cap::parse(name)
            .ok_or_else(|| PyValueError::new_err(format!("unknown capability {name:?}")))?;
        caps = caps.with(cap);
    }
    let limits = RunLimits::from_json(options.get("limits").unwrap_or(&Json::Null));
    let mut root_objects = Vec::new();
    for (name, object) in roots.iter() {
        root_objects.push((
            name.extract::<String>()?,
            (!object.is_none()).then(|| object.unbind()),
        ));
    }
    let mut modules = Vec::new();
    for (name, module) in namespaces.iter() {
        modules.push((name.extract::<String>()?, module.unbind()));
    }
    let bridge = Bridge::new(
        py,
        Setup {
            roots: root_objects,
            namespaces: modules,
            command: command.map(Bound::unbind),
            commands: options
                .get("commands")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect(),
            params: options.get("params").cloned().unwrap_or(Json::Null),
            caps,
            project: options
                .get("project")
                .and_then(Json::as_str)
                .map(PathBuf::from),
            max_objects: limits.max_objects,
            max_host_calls: limits.max_host_calls,
        },
    )?;

    // The script is the body of an async function, so `return` and `await` work at its top level.
    // It starts on a line of its own: the lines before it are the host's, and an error is
    // reported at the script's own line.
    let prelude_lines = PRELUDE.lines().count() as u32;
    let first = prelude_lines + 2;
    let last = first + source.split('\n').count() as u32 - 1;
    let program = format!(
        "{}\nreturn __mh_out(await (async () => {{\n{source}\n}})());\n",
        PRELUDE.trim_end_matches('\n')
    );

    // Python's lock is let go for as long as the script computes and taken back for each call
    // into Fusion. The add-in's network thread needs it to tell another caller "busy" or to
    // answer `status`; holding it for a whole run would leave them waiting.
    let table = bridge.table();
    let run_bridge = bridge.clone();
    let (mut out, elapsed_ms) = py.detach(move || {
        let runtime = Runtime::make()
            .globals(move |_| [("__mh", table.clone())])
            .limits(Limits {
                timeout_ms: Some(limits.timeout_ms),
                max_steps: Some(limits.max_steps),
                max_heap_bytes: Some(limits.max_heap_bytes),
                max_output_bytes: Some(limits.max_output_bytes),
                max_result_bytes: Some(limits.max_result_bytes),
                ..Limits::default()
            })
            .program_lines(first, last);
        let started = Instant::now();
        let outcome = runtime.execute(program.as_str());
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        drop(runtime);

        let (first_failure, last_failure) = run_bridge.failures();
        let mut out = match &outcome.result {
            Ok(result) => json!({ "ok": true, "result": result.to_json() }),
            Err(diagnostic) => json!({
                "ok": false,
                "error": error_json(diagnostic, first, last, last_failure.as_ref()),
            }),
        };
        out["logs"] = json!(outcome.log_lines());
        if outcome.truncated {
            out["truncated"] = json!(true);
        }
        // The first call into Fusion that failed, kept even when the script caught it: a script
        // that swallows an error and reports success is otherwise hard to see through.
        if let Some(failure) = first_failure {
            out["first_error"] = failure.to_json();
        }
        (out, elapsed_ms)
    });

    let mut stats = bridge.stats();
    stats["elapsed_ms"] = json!((elapsed_ms * 10.0).round() / 10.0);
    bridge.release();
    out["stats"] = stats;
    Ok(out.to_string())
}

/// A failed run's error. When the script died of a call into Fusion, the call's own details
/// (code, member, capability, hint) are carried along.
fn error_json(
    diagnostic: &Diagnostic,
    first: u32,
    last: u32,
    host: Option<&bridge::Failure>,
) -> Json {
    let message = diagnostic.message_lossy();
    let kind = diagnostic.kind.name().to_owned();
    let mut error = match host.filter(|failure| message.contains(&failure.message)) {
        Some(failure) => failure.to_json(),
        None => json!({
            "code": match kind.as_str() {
                "ParseError" | "UnsupportedSyntax" => "SYNTAX_ERROR",
                "TimeoutExceeded" | "SliceExceeded" | "StepExceeded" | "MemoryLimitExceeded"
                | "ResultLimitExceeded" | "ObjectLimitExceeded" | "StringLimitExceeded" => "LIMIT",
                _ => "SCRIPT_ERROR",
            },
        }),
    };
    error["kind"] = json!(kind);
    let mut message = renumber_frame(&message, first, last);
    match diagnostic.location {
        Some((line, column)) if (first..=last).contains(&line) => {
            error["line"] = json!(line - first + 1);
            error["column"] = json!(column);
        }
        // Past the script's last line is the wrapper that closes it: the script stopped short.
        Some((line, _)) if line > last && error["code"] == "SYNTAX_ERROR" => {
            message =
                "SyntaxError: The script ends before a bracket, string or statement is closed."
                    .to_owned();
            error["line"] = json!(last - first + 1);
        }
        _ => {}
    }
    error["message"] = json!(message);
    let suggestions = diagnostic.suggestions_lossy();
    if !suggestions.is_empty() {
        error["suggestions"] = json!(suggestions);
    }
    error
}

/// A diagnostic's source excerpt (`> 269 | const b = a +* 2;`) numbers lines within the whole
/// program, host prelude included. This renumbers them to the script's own lines and drops the
/// lines that are not the script's.
fn renumber_frame(message: &str, first: u32, last: u32) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut drop_caret = false;
    for line in message.lines() {
        let trimmed = line.trim_start();
        let marked = trimmed.starts_with('>');
        let body = trimmed.trim_start_matches('>').trim_start();
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let is_caret = body.starts_with("| ") && body[2..].trim() == "^" || body == "|";
        if digits > 0 && body[digits..].starts_with(" |") {
            let number: u32 = body[..digits].parse().unwrap_or(0);
            drop_caret = !(first..=last).contains(&number);
            if !drop_caret {
                let rest = &body[digits..];
                out.push(format!(
                    "{} {:>4}{rest}",
                    if marked { ">" } else { " " },
                    number - first + 1
                ));
            }
        } else if is_caret {
            if !drop_caret {
                // The caret line is indented to match the `>`, digits and bar above it.
                let shift = line.len() - line.trim_start().len();
                out.push(format!(
                    "{}{}",
                    " ".repeat(6.min(shift + 1)),
                    line.trim_start()
                ));
            }
        } else {
            drop_caret = false;
            out.push(line.to_owned());
        }
    }
    while out.last().is_some_and(|line| line.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// The capabilities a run can be given, with the reason each is withheld by default.
#[pyfunction]
fn capabilities() -> Vec<(&'static str, &'static str)> {
    Cap::ALL
        .into_iter()
        .map(|cap| (cap.name(), cap.reason()))
        .collect()
}

/// Mahito's commands, protocol version and error codes, as JSON text: the add-in's copy of the
/// definitions the CLI was built from.
#[pyfunction]
fn spec() -> String {
    json!({
        "protocol": mahito_spec::PROTOCOL,
        "version": env!("CARGO_PKG_VERSION"),
        "default_session": mahito_spec::DEFAULT_SESSION,
        "endpoint_file": mahito_spec::ENDPOINT_FILE,
        "commands": mahito_spec::commands_json(),
        "capabilities": mahito_spec::CAPABILITIES,
    })
    .to_string()
}

/// The capability a member needs, or None: `how` is `get`, `set` or `call`, and `lineage` the
/// class's name followed by its bases'. `member` empty asks about the class as a whole. For
/// auditing the policy against a running Fusion's API; a run never calls this.
#[pyfunction]
fn policy_check(lineage: Vec<String>, member: &str, how: &str) -> PyResult<Option<&'static str>> {
    if member.is_empty() {
        return Ok(policy::class_rule_in(&lineage).map(Cap::name));
    }
    let how = match how {
        "get" => policy::Use::Get,
        "set" => policy::Use::Set,
        "call" => policy::Use::Call,
        _ => return Err(PyValueError::new_err("how is get, set or call")),
    };
    Ok(policy::member_rule_in(&lineage, member, how).map(Cap::name))
}

#[pymodule(name = "_mahito")]
fn mahito(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(run, m)?)?;
    m.add_function(wrap_pyfunction!(capabilities, m)?)?;
    m.add_function(wrap_pyfunction!(spec, m)?)?;
    m.add_function(wrap_pyfunction!(policy_check, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_excerpt_is_renumbered_to_the_scripts_lines() {
        let message = "SyntaxError: Unexpected token '*'.\n\n  268 | const a = 1;\n> 269 | const b = a +* 2;\n      |              ^";
        let got = renumber_frame(message, 268, 270);
        assert_eq!(
            got,
            "SyntaxError: Unexpected token '*'.\n\n     1 | const a = 1;\n>    2 | const b = a +* 2;\n      |              ^"
        );
    }

    #[test]
    fn lines_that_are_not_the_scripts_are_dropped() {
        let message =
            "SyntaxError: Unexpected token '}'.\n\n  269 | return (a +\n> 270 | })());\n      | ^";
        let got = renumber_frame(message, 268, 269);
        assert_eq!(
            got,
            "SyntaxError: Unexpected token '}'.\n\n     2 | return (a +"
        );
        assert_eq!(renumber_frame("Error: plain", 10, 20), "Error: plain");
    }
}
