//! The parity cases in the Fusion that is running, which decides what is right.
//!
//! ```sh
//! # Builds each case in Fusion and writes what it measures to parity/golden, which the tests hold
//! # Mahito's modeller to.
//! cargo run --example parity record [case...]
//! # Builds each case in Mahito's own modeller, pushes it, pulls it back, and compares the shapes
//! # every time.
//! cargo run --example parity cycle [case...]
//! # The same with parts made at random, by their seeds.
//! cargo run --example parity cycle 0..50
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

#[path = "../../../parity/random.rs"]
mod random;

type Got<T> = Result<T, String>;

/// What goes before the error when Mahito itself does not make a part.
const NOT_HERE: &str = "Mahito does not make it: ";

const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../parity");

/// The larger example. Its scripts need Mahito's `import`, so it is pushed, and measured after each feature.
const FRAME: &str = "downhill-frame";

/// Of this run alone, as another one may be using the same Fusion.
fn session() -> String {
    format!("parity-{}", std::process::id())
}

fn say<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String {
    move |e| format!("{what}: {e}")
}

/// Runs `ma` in a folder, with a script on its standard input.
fn ma(folder: &Path, args: &[&str], script: &str) -> Got<Json> {
    let own = std::env::var_os("MA").map(|own| std::path::absolute(own).unwrap_or_default());
    let mut command = Command::new(own.unwrap_or_else(|| "ma".into()));
    // Fusion is found as always, but what these designs work out to is not kept in the home folder.
    let home = folder.join("home");
    std::fs::create_dir_all(&home).map_err(say("a home for ma"))?;
    let _ = std::fs::copy(mahito_link::home().join("endpoint.json"), home.join("endpoint.json"));
    command.env("MAHITO_HOME", home);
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
    let close = ["fusion", "run", "-", "--no-atomic", "--allow", "cloud", "-s", &session()];
    let closed = ma(folder, &close, "doc.close(false)")
        .and_then(|_| ma(folder, &["fusion", "session", "close", &session()], ""));
    work.and_then(|done| closed.map(|_| done))
}

/// A folder for a case, with the files that cases import.
fn prepare(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for entry in std::fs::read_dir(format!("{HERE}/files"))? {
        let entry = entry?;
        std::fs::copy(entry.path(), folder.join(entry.file_name()))?;
    }
    Ok(())
}

/// Makes the document of a case.
fn make(case: &str, script: &str, folder: &Path) -> Got<()> {
    ma(folder, &["new", case], "")?;
    if case != FRAME {
        return ma(folder, &["run", "-", "-d", case], script).map(drop);
    }
    for name in ["lib.js", "parts.js", "frame.js", "swingarm.js", "linkage.js", "shock.js"] {
        std::fs::copy(format!("{HERE}/../examples/{FRAME}/{name}"), folder.join(name)).map_err(say(name))?;
        if name != "lib.js" {
            ma(folder, &["run", name, "-d", case], "")?;
        }
    }
    Ok(())
}

fn record(case: &str, script: &str, folder: &Path) -> Got<String> {
    let ready = if case == FRAME {
        make(case, script, folder)?;
        // Another run may take Fusion between the push and its comparison, which is not needed here.
        ma(folder, &["push", "-d", case, "-s", &session()], "")
            .or_else(|e| if e.contains("\"BUSY\"") { Ok(Json::Null) } else { Err(e) })
    } else {
        ma(folder, &["fusion", "session", "new", &session()], "")
    };
    let measure = |_| ma(folder, &["fusion", "run", "-", "--probe", "-s", &session()], script);
    let measured = closing(folder, ready.and_then(measure))?;
    let measured = &measured["result"];
    // As when Fusion was taken before the push had made anything.
    if *measured == json!([]) || measured.is_null() {
        return Err("there is nothing to measure".to_owned());
    }
    std::fs::write(format!("{HERE}/golden/{case}.json"), golden(measured)).map_err(say("the golden file"))?;
    Ok(format!("{} measured", measured.as_array().map_or(0, Vec::len)))
}

/// As the golden files are written, so that recording the same again changes none.
fn golden(bodies: &Json) -> Vec<u8> {
    let mut out = Vec::new();
    let indent = serde_json::ser::PrettyFormatter::with_indent(b" ");
    bodies.serialize(&mut serde_json::Serializer::with_formatter(&mut out, indent)).expect("JSON can be written");
    out
}

fn cycle(case: &str, script: &str, folder: &Path) -> Got<String> {
    make(case, script, folder).map_err(|e| NOT_HERE.to_owned() + &e)?;
    let there_and_back = || {
        let pushed = ma(folder, &["push", "--sheet-metal", "-d", case, "-s", &session()], "")?;
        ma(folder, &["new", "back"], "")?;
        let pulled = ma(folder, &["pull", "-s", &session(), "-d", "back"], "")?;
        Ok((pushed, pulled, ma(folder, &["verify", "-d", "back", "-s", &session()], "")?))
    };
    let (pushed, pulled, again) = closing(folder, there_and_back())?;
    for (step, answer) in [("push", &pushed), ("pull", &pulled), ("verify", &again)] {
        if answer["same"] != json!(true) {
            return Err(format!("{step}: {answer}"));
        }
    }
    Ok(format!("{} bodies, the same three times", again["bodies"]))
}

/// Why Mahito refuses to make a part, if that is what an error says.
fn refusal(why: &str) -> Option<String> {
    let error: Json = serde_json::from_str(why.strip_prefix(NOT_HERE)?).ok()?;
    let (code, message) = (error["code"].as_str()?, error["message"].as_str()?);
    (random::refuses(code, message) || message.contains(random::NOTHING_THERE)).then(|| message.to_owned())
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
    out.insert(FRAME.to_owned(), read("steps.js")?);
    Ok(out)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let work = match args.first().map(String::as_str) {
        Some("record") => record,
        Some("cycle") => cycle,
        _ => {
            eprintln!(
                "usage: cargo run --example parity <record|cycle> [case...]\n       cargo run --example parity cycle <from>..<to>"
            );
            return ExitCode::FAILURE;
        }
    };
    let cases = cases().expect("the cases in parity/ can be read");
    // The name and the script of each, and whether it is a random part, which Mahito may refuse.
    let mut wanted: Vec<(String, Option<String>, bool)> = Vec::new();
    for arg in args.iter().skip(1) {
        let seeds = arg.split_once("..").and_then(|(a, b)| Some(a.parse::<u64>().ok()?..b.parse().ok()?));
        // Only a part that is kept as a case has anything recorded.
        match seeds.filter(|_| args[0] == "cycle") {
            None => wanted.push((arg.clone(), cases.get(arg).cloned(), false)),
            Some(seeds) => {
                wanted.extend(seeds.map(|seed| (format!("random-{seed}"), Some(random::Part::of(seed).script()), true)))
            }
        }
    }
    if args.len() < 2 {
        wanted.extend(cases.into_iter().map(|(name, script)| (name, Some(script), false)));
    }
    let mut failed = false;
    for (case, script, random) in &wanted {
        let folder = std::env::temp_dir().join(format!("mahito-parity-{}-{case}", std::process::id()));
        let done = prepare(&folder).map_err(say("a folder for the case"));
        let script = script.as_ref().ok_or_else(|| "there is no such case".to_owned());
        match done.and(script).and_then(|script| work(case, script, &folder)) {
            Ok(what) => println!("ok     {case} {what}"),
            Err(why) if *random && refusal(&why).is_some() => {
                println!("-      {case} {}", refusal(&why).unwrap_or_default());
            }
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
