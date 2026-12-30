//! The parity cases in the Fusion that is running, which decides what is right.
//!
//! ```sh
//! # Builds each case in Fusion and writes what it measures to parity/golden, which the tests hold
//! # Mahito's modeller to.
//! cargo run --example parity record [case...]
//! # Builds each case in Mahito's own modeller, pushes it, pulls it back, and compares the shapes
//! # every time.
//! cargo run --example parity cycle [case...]
//! ```
//!
//! Uses `ma` from the path, or the one in $MA. Works in documents of its own and closes them unsaved.
//! Look at `git diff parity/golden` after recording: a difference is a change in Fusion or in a case.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde::Serialize;
use serde_json::{Value as Json, json};

type Got<T> = Result<T, String>;

const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity");

fn say<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String {
    move |e| format!("{what}: {e}")
}

/// Runs `ma` in a folder, with a script on its standard input.
fn ma(folder: &Path, args: &[&str], script: &str) -> Got<Json> {
    let own = std::env::var_os("MA").map(|own| std::path::absolute(own).unwrap_or_default());
    let mut command = Command::new(own.unwrap_or_else(|| "ma".into()));
    command.args(args).arg("--json").current_dir(folder).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = command.spawn().map_err(say("ma does not run"))?;
    // One that does not read its input closes it.
    let _ = child.stdin.take().map(|mut input| input.write_all(script.as_bytes()));
    let out = child.wait_with_output().map_err(say("ma"))?;
    let mut answer: Json = serde_json::from_slice(&out.stdout).map_err(say("what ma answered"))?;
    if answer["ok"] == true { Ok(answer["result"].take()) } else { Err(answer["error"].to_string()) }
}

/// Closes the document that `work` had in Fusion, however that went.
fn closing<T>(folder: &Path, work: Got<T>) -> Got<T> {
    let close = ["fusion", "run", "-", "--no-atomic", "--allow", "cloud", "-s", "parity"];
    let closed =
        ma(folder, &close, "doc.close(false)").and_then(|_| ma(folder, &["fusion", "session", "close", "parity"], ""));
    work.and_then(|done| closed.map(|_| done))
}

fn record(case: &str, script: &str, folder: &Path) -> Got<String> {
    ma(folder, &["fusion", "session", "new", "parity"], "")?;
    let bodies = closing(folder, ma(folder, &["fusion", "run", "-", "--probe", "-s", "parity"], script))?;
    let bodies = &bodies["result"];
    std::fs::write(format!("{HERE}/golden/{case}.json"), golden(bodies)).map_err(say("the golden file"))?;
    Ok(format!("{} bodies", bodies.as_array().map_or(0, Vec::len)))
}

/// As the golden files are written, so that recording the same again changes none.
fn golden(bodies: &Json) -> Vec<u8> {
    let mut out = Vec::new();
    let indent = serde_json::ser::PrettyFormatter::with_indent(b" ");
    bodies.serialize(&mut serde_json::Serializer::with_formatter(&mut out, indent)).expect("JSON can be written");
    out
}

fn cycle(case: &str, script: &str, folder: &Path) -> Got<String> {
    ma(folder, &["new", case], "")?;
    ma(folder, &["run", "-", "-d", case], script)?;
    let pushed = ma(folder, &["push", "-d", case, "-s", "parity"], "")?;
    let there_and_back = || {
        ma(folder, &["new", "back"], "")?;
        let pulled = ma(folder, &["pull", "-s", "parity", "-d", "back"], "")?;
        Ok((pulled, ma(folder, &["verify", "-d", "back", "-s", "parity"], "")?))
    };
    let (pulled, again) = closing(folder, there_and_back())?;
    for (step, answer) in [("push", &pushed), ("pull", &pulled), ("verify", &again)] {
        if answer["same"] != json!(true) {
            return Err(format!("{step}: {answer}"));
        }
    }
    Ok(format!("{} bodies, the same three times", again["bodies"]))
}

fn cases() -> std::io::Result<BTreeMap<String, String>> {
    let read = |name: &str| std::fs::read_to_string(format!("{HERE}/{name}"));
    let shared = read("lib.js")?;
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(format!("{HERE}/cases"))? {
        let path: PathBuf = entry?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        out.insert(name, shared.clone() + &std::fs::read_to_string(&path)?);
    }
    out.insert("everything".to_owned(), read("everything.js")?); // one of everything, in one document
    Ok(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let work = match args.first().map(String::as_str) {
        Some("record") => record,
        Some("cycle") => cycle,
        _ => {
            eprintln!("usage: cargo run --example parity <record|cycle> [case...]");
            return ExitCode::FAILURE;
        }
    };
    let cases = cases().expect("the cases in parity/ can be read");
    let wanted: Vec<&String> = if args.len() > 1 { args[1..].iter().collect() } else { cases.keys().collect() };
    let mut failed = false;
    for case in wanted {
        let folder = std::env::temp_dir().join(format!("mahito-parity-{}-{case}", std::process::id()));
        let done = std::fs::create_dir_all(&folder).map_err(say("a folder for the case"));
        let script = cases.get(case).ok_or_else(|| "there is no such case".to_owned());
        match done.and(script).and_then(|script| work(case, script, &folder)) {
            Ok(what) => println!("ok     {case} {what}"),
            Err(why) => {
                failed = true;
                println!("FAILED {case} {why}");
            }
        }
        let _ = std::fs::remove_dir_all(folder);
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_files_are_written_as_they_are() {
        for entry in std::fs::read_dir(format!("{HERE}/golden")).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read(&path).unwrap();
            let bodies: Json = serde_json::from_slice(&text).unwrap();
            assert!(golden(&bodies) == text, "{}", path.display());
        }
    }
}
