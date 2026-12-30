//! How fast `ma` is, how much memory it takes and how long its answers are, held to targets.
//!
//! ```sh
//! cargo build --release
//! # Every case, or the named ones. Fails if one is over its target.
//! MA=target/release/ma cargo run --release --example bench [case...]
//! # The same as JSON, so that two runs can be compared.
//! MA=target/release/ma cargo run --release --example bench -- --json
//! # These need Fusion open, so they run only when named.
//! MA=target/release/ma cargo run --release --example bench push verify
//! ```
//!
//! Uses `ma` from the path, or the one in $MA. Works in folders of its own and removes them; one is
//! left behind if the benchmark is interrupted. A time
//! is the median of 5 runs, or of 3 for those over a second, and it is CPU time that is held to the
//! target, because that says less about what else the machine does. Runs on macOS and Linux.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

use serde_json::{Value as Json, json};

/// What each line may take: about one and a half times what it took on an Apple silicon Mac, to leave
/// room for a slower machine. `start` has more, being too short to hold that closely, and the memory
/// of `preview-4096` is what it should take. The line, then CPU seconds or bytes of the answer, then
/// peak MB.
const TARGETS: &[(&str, Limit, Option<f64>)] = &[
    ("start", Seconds(0.01), None),
    ("bearing-block", Seconds(0.07), None),
    ("long-timeline", Seconds(0.05), None),
    ("long-timeline-changed", Seconds(1.7), None),
    ("session", Seconds(0.45), None),
    ("session-two-designs", Seconds(0.45), None),
    ("boolean", Seconds(0.9), None),
    ("fillet", Seconds(1.0), None),
    ("shell", Seconds(1.5), None),
    ("preview", Seconds(0.19), Some(50.0)),
    ("preview-4096", Seconds(1.9), Some(300.0)),
    ("export-step", Seconds(3.1), Some(600.0)),
    ("export-stl", Seconds(2.0), Some(330.0)),
    ("inspect", Bytes(1000), None),
    ("inspect-all", Bytes(14000), None),
    ("guide", Bytes(4000), None),
    ("tools", Bytes(7000), None),
    // Fusion does the work here, so these are held to the time on the clock.
    ("push", Seconds(1.2), None),
    ("verify", Seconds(0.1), None),
];

#[derive(Clone, Copy)]
enum Limit {
    Seconds(f64),
    Bytes(u64),
}

use Limit::{Bytes, Seconds};

type Got<T> = Result<T, String>;
type Case = fn(&mut Bench) -> Got<()>;

const CASES: &[(&str, Case)] = &[
    ("start", start),
    ("bearing-block", bearing_block),
    ("long-timeline", long_timeline),
    ("session", session),
    ("boolean", boolean),
    ("fillet", fillet),
    ("shell", shell),
    ("preview", preview),
    ("export", export),
    ("answers", answers),
    ("push", push),
    ("verify", verify),
];

/// Left out unless named.
const WITH_FUSION: &[&str] = &["push", "verify"];

const BEARING_BLOCK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/bearing-block.js");

/// A plate with 99 bosses and holes: 100 features, all of which follow parameters. Each row of ten has
/// a sketch of its own, as one sketch with all of the circles takes many times as long.
const LONG_TIMELINE: &str = r#"
const define = (name, expression) => design.userParameters.add(name, value(expression), "mm", "")
define("thickness", "5 mm")
define("boss", "3 mm")
const { NewBodyFeatureOperation: NEW, JoinFeatureOperation: JOIN, CutFeatureOperation: CUT } = adsk.fusion.FeatureOperations
const extrudes = root.features.extrudeFeatures
const plate = root.sketches.add(root.xYConstructionPlane)
plate.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(10, 10, 0))
extrudes.addSimple(plate.profiles.item(0), value("thickness"), NEW)
let row
for (let i = 0; i < 99; i++) {
  if (i % 10 === 0) row = root.sketches.add(root.xYConstructionPlane)
  row.sketchCurves.sketchCircles.addByCenterRadius(point(0.5 + (i % 10), 0.5 + Math.floor(i / 10), 0), 0.3)
  const boss = i % 2 === 0
  const profile = row.profiles.item(row.profiles.count - 1)
  extrudes.addSimple(profile, value(boss ? "thickness + boss" : "thickness"), boss ? JOIN : CUT)
}
return { features: root.features.extrudeFeatures.count, faces: root.bRepBodies.item(0).faces.count }
"#;

/// The first parameter, to one value or the other, so that every run changes it.
const CHANGE: [&str; 2] = [
    "design.userParameters.item(0).expression = '6 mm'; return 1",
    "design.userParameters.item(0).expression = '5 mm'; return 1",
];

/// A block with 30 rods cut out of it one way and 30 the other, each crossing all of the others.
const BOOLEAN: &str = r#"
const { NewBodyFeatureOperation: NEW, CutFeatureOperation: CUT } = adsk.fusion.FeatureOperations
const extrudes = root.features.extrudeFeatures
const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(60, 60, 0))
extrudes.addSimple(s.profiles.item(0), value("20 mm"), NEW)
const rods = (plane, at) => {
  const sketch = root.sketches.add(plane)
  for (let i = 0; i < 30; i++) sketch.sketchCurves.sketchCircles.addByCenterRadius(sketch.modelToSketchSpace(at(2 * i + 1)), 0.5)
  const input = extrudes.createInput(collection([...sketch.profiles]), CUT)
  const all = () => adsk.fusion.ThroughAllExtentDefinition.create()
  input.setTwoSidesExtent(all(), all())
  extrudes.add(input)
}
rods(root.xZConstructionPlane, (x) => point(x, 0, 0.8))
rods(root.yZConstructionPlane, (y) => point(0, y, 1.2))
"#;

/// Every edge of a block with a grid of pockets rounded: the upright ones first, because inside and
/// outside rounds of different edges cannot meet in one corner.
const FILLET: &str = r#"
const { NewBodyFeatureOperation: NEW, CutFeatureOperation: CUT } = adsk.fusion.FeatureOperations
const extrudes = root.features.extrudeFeatures
const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(4, 4, 0))
const block = extrudes.addSimple(s.profiles.item(0), value("10 mm"), NEW).bodies.item(0)
const pockets = root.sketches.add(block.faces.toArray().find((f) => f.centroid.z > 0.99))
const at = (x, y) => pockets.modelToSketchSpace(point(x, y, 1))
for (let i = 0; i < 2; i++) for (let j = 0; j < 2; j++)
  pockets.sketchCurves.sketchLines.addTwoPointRectangle(at(2 * i + 0.4, 2 * j + 0.4), at(2 * i + 1.6, 2 * j + 1.6))
const input = extrudes.createInput(collection([...pockets.profiles].filter((p) => p.areaProperties().area < 2)), CUT)
input.setDistanceExtent(false, value("-6 mm"))
extrudes.add(input)
const upright = (e) => e.startVertex && Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) > 0.1
const round = (wanted, radius) => {
  const fillet = root.features.filletFeatures.createInput()
  const edges = root.bRepBodies.item(0).edges.toArray().filter(wanted)
  fillet.edgeSetInputs.addConstantRadiusEdgeSet(collection(edges), value(radius), false)
  root.features.filletFeatures.add(fillet)
}
round(upright, "3 mm")
round((e) => !upright(e), "1 mm")
"#;

/// The plate with 100 holes of issue #10, shelled.
const SHELL: &str = r#"
const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(20, 20, 0))
root.features.extrudeFeatures.addSimple(s.profiles.item(0), value("10 mm"), adsk.fusion.FeatureOperations.NewBodyFeatureOperation)
const c = root.sketches.add(root.xYConstructionPlane)
for (let i = 0; i < 10; i++) for (let j = 0; j < 10; j++) c.sketchCurves.sketchCircles.addByCenterRadius(point(1 + 2 * i, 1 + 2 * j, 0), 0.5)
const all = adsk.core.ObjectCollection.create()
for (const q of c.profiles) all.add(q)
root.features.extrudeFeatures.addSimple(all, value("10 mm"), adsk.fusion.FeatureOperations.CutFeatureOperation)
let top
for (const f of root.bRepBodies.item(0).faces) if (f.geometry.objectType.endsWith("Plane") && f.centroid.z > 0.99) top = f
const open = adsk.core.ObjectCollection.create()
open.add(top)
const input = root.features.shellFeatures.createInput(open, false)
input.insideThickness = value("1 mm")
root.features.shellFeatures.add(input)
"#;

fn say<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String {
    move |e| format!("{what}: {e}")
}

/// What one run of `ma` took.
struct Took {
    wall: f64,
    cpu: f64,
    /// The most memory it held at once, in MB.
    peak: f64,
    out: Vec<u8>,
}

/// wait4, which says what a child took. From libc, which std links, so that there is no dependency
/// for one call. The layout is that of the 64-bit macOS and Linux.
#[cfg(all(any(target_os = "macos", target_os = "linux"), target_pointer_width = "64"))]
mod usage {
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, ExitStatus};

    #[repr(C)]
    #[derive(Default)]
    struct Time {
        seconds: i64,
        #[cfg(target_os = "macos")]
        micros: i32,
        #[cfg(target_os = "linux")]
        micros: i64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Usage {
        user: Time,
        system: Time,
        /// Bytes on macOS, KiB on Linux.
        max_rss: i64,
        rest: [i64; 13],
    }

    unsafe extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, usage: *mut Usage) -> i32;
    }

    /// Waits for the child: how it ended, its CPU seconds, and its peak memory in MB.
    pub fn wait(child: &Child) -> std::io::Result<(ExitStatus, f64, f64)> {
        let (pid, mut status, mut used) = (child.id() as i32, 0, Usage::default());
        // Safe: the child is ours and not yet waited for, and both pointers are to values of the
        // right size that live through the call.
        if unsafe { wait4(pid, &mut status, 0, &mut used) } != pid {
            return Err(std::io::Error::last_os_error());
        }
        let seconds = |t: Time| t.seconds as f64 + t.micros as f64 / 1e6;
        let unit = if cfg!(target_os = "macos") { 1.0 } else { 1024.0 };
        Ok((ExitStatus::from_raw(status), seconds(used.user) + seconds(used.system), used.max_rss as f64 * unit / 1e6))
    }
}

#[cfg(not(all(any(target_os = "macos", target_os = "linux"), target_pointer_width = "64")))]
mod usage {
    pub fn wait(_: &std::process::Child) -> std::io::Result<(std::process::ExitStatus, f64, f64)> {
        Err(std::io::Error::other("the benchmark does not run on this system, only on macOS and Linux"))
    }
}

/// Whether `ma` answered what was asked of it. One that fails and still ends well would otherwise
/// pass for a fast one. If not, what it answered.
fn real(args: &[&str], out: &[u8]) -> Got<()> {
    let text = String::from_utf8_lossy(out);
    let answer: Json = serde_json::from_slice(out).unwrap_or_default();
    let listed = |list: &Json| list.as_array().is_some_and(|list| !list.is_empty());
    let done = |line| {
        let result = &serde_json::from_str::<Json>(line).unwrap_or_default()["result"];
        listed(&result["tools"]) || listed(&result["content"]) && result["isError"] != true
    };
    let good = match args[0] {
        "--version" => text.starts_with("ma "),
        "guide" => text.starts_with("# Mahito"),
        "mcp" => !text.is_empty() && text.lines().all(done),
        // Asked without --json, for its length: the result alone, with issues only if asked for.
        "inspect" if !args.contains(&"--json") => {
            answer["document"].is_string() && answer["issues"]["count"].as_u64().unwrap_or(0) == 0
        }
        // `same` is what push and verify say of the two shapes.
        _ => answer["ok"] == true && !listed(&answer["result"]["issues"]) && answer["result"]["same"] != false,
    };
    if good { Ok(()) } else { Err(text.into_owned()) }
}

/// The case that is running.
struct Bench {
    folder: PathBuf,
    /// Whether it works with the Fusion that is running.
    fusion: bool,
    json: bool,
    lines: Vec<Json>,
    failed: bool,
}

impl Bench {
    /// Runs `ma` in the case's folder.
    fn measure(&self, args: &[&str], input: &str) -> Got<Took> {
        let own = std::env::var_os("MA").map(|own| std::path::absolute(own).unwrap_or_default());
        let mut command = Command::new(own.unwrap_or_else(|| "ma".into()));
        // Standard error goes to a file, which never makes `ma` wait for someone to read it.
        let errors = self.folder.join("stderr");
        let file = std::fs::File::create(&errors).map_err(say("a file for what ma says"))?;
        command.args(args).current_dir(&self.folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(file);
        command.env_remove("MAHITO_DOCUMENT").env_remove("MAHITO_SESSION");
        // One of its own, so that designs kept before make nothing faster, and nothing finds a Fusion that
        // is running unless it should.
        let home = self.folder.join("home");
        std::fs::create_dir_all(&home).map_err(say("a home for ma"))?;
        if self.fusion {
            let _ = std::fs::copy(mahito_link::home().join("endpoint.json"), home.join("endpoint.json"));
        } else {
            command.env_remove("MAHITO_HOST");
        }
        command.env("MAHITO_HOME", home);
        let started = Instant::now();
        let mut child = command.spawn().map_err(say("ma does not run"))?;
        // One that does not read its input closes it.
        let _ = child.stdin.take().map(|mut stdin| stdin.write_all(input.as_bytes()));
        // Read before waiting: a child with a long answer waits for someone to take it.
        let mut out = Vec::new();
        child.stdout.take().expect("it is piped").read_to_end(&mut out).map_err(say("what ma answered"))?;
        let (status, cpu, peak) = usage::wait(&child).map_err(say("waiting for ma"))?;
        let wall = started.elapsed().as_secs_f64();
        let answered =
            if status.success() { real(args, &out) } else { Err(String::from_utf8_lossy(&out).into_owned()) };
        if let Err(said) = answered {
            let errors = std::fs::read_to_string(errors).unwrap_or_default();
            let mut why = [said.trim(), errors.trim()].join("\n").trim().to_owned();
            if why.is_empty() {
                why = "it said nothing".to_owned();
            }
            return Err(format!("ma {} failed ({status}): {why}", args[0]));
        }
        Ok(Took { wall, cpu, peak, out })
    }

    /// A step of setting up, which is not timed.
    fn ma(&self, args: &[&str]) -> Got<()> {
        let args: Vec<&str> = args.iter().copied().chain(["--json"]).collect();
        self.measure(&args, "").map(drop)
    }

    /// A new document with what a script makes in it.
    fn document(&self, name: &str, script: &str) -> Got<()> {
        self.ma(&["new", name])?;
        self.ma(&["run", "-e", script, "-d", name])
    }

    /// Times a command. `ready` sets up for each run and says what to time.
    fn time(&mut self, name: &str, ready: impl FnMut(&Bench, usize) -> Got<Vec<String>>) -> Got<()> {
        self.time_with(name, "", ready)
    }

    /// The same, with what the command reads.
    fn time_with(
        &mut self,
        name: &str,
        input: &str,
        mut ready: impl FnMut(&Bench, usize) -> Got<Vec<String>>,
    ) -> Got<()> {
        let mut runs: Vec<Took> = Vec::new();
        while runs.len() < if runs.first().is_some_and(|first| first.wall > 1.0) { 3 } else { 5 } {
            let args = ready(self, runs.len())?;
            let args: Vec<&str> = args.iter().map(String::as_str).chain(["--json"]).collect();
            runs.push(self.measure(&args, input)?);
        }
        let median = |of: fn(&Took) -> f64| {
            let mut all: Vec<f64> = runs.iter().map(of).collect();
            all.sort_by(f64::total_cmp);
            all[all.len() / 2]
        };
        let (wall, cpu, peak) = (median(|t| t.wall), median(|t| t.cpu), median(|t| t.peak));
        let (limit, most) = target(name);
        let held = if self.fusion { wall } else { cpu };
        let slow = matches!(limit, Seconds(s) if held > s);
        let big = most.is_some_and(|most| peak > most);
        let seconds = match limit {
            Seconds(s) => Some(s),
            _ => None,
        };
        let of = seconds.map_or_else(|| "no target".to_owned(), |s| format!("target {s} s"));
        let mut text = format!("{name:<22} {cpu:.3} s CPU, {wall:.3} s wall ({of})");
        if let Some(most) = most {
            text += &format!(", {peak:.0} MB (target {most:.0} MB)");
        }
        let target = json!({ "seconds": seconds, "peak_mb": most });
        let line = json!({
            "name": name, "ok": !slow && !big, "cpu_s": cpu, "wall_s": wall, "peak_mb": peak,
            "runs": runs.len(), "target": target,
        });
        self.report(!slow && !big, text, line);
        Ok(())
    }

    /// Holds the length of one answer to its target.
    fn size(&mut self, name: &str, args: &[&str], input: &str) -> Got<()> {
        let bytes = self.measure(args, input)?.out.len() as u64;
        let (limit, _) = target(name);
        let most = match limit {
            Bytes(most) => Some(most),
            _ => None,
        };
        let ok = most.is_none_or(|most| bytes <= most);
        let of = most.map_or_else(|| "no target".to_owned(), |most| format!("target {most} bytes"));
        let text = format!("{name:<22} {bytes} bytes ({of})");
        self.report(ok, text, json!({ "name": name, "ok": ok, "bytes": bytes, "target": { "bytes": most } }));
        Ok(())
    }

    fn report(&mut self, ok: bool, text: String, line: Json) {
        self.failed |= !ok;
        if !self.json {
            println!("{}{text}", if ok { "ok     " } else { "OVER   " });
        }
        self.lines.push(line);
    }
}

fn target(name: &str) -> (Limit, Option<f64>) {
    let found = TARGETS.iter().find(|(of, ..)| *of == name);
    let &(_, limit, peak) = found.unwrap_or_else(|| panic!("{name} has no line in TARGETS"));
    (limit, peak)
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|&a| a.to_owned()).collect()
}

fn start(bench: &mut Bench) -> Got<()> {
    bench.time("start", |_, _| Ok(words(&["--version"])))
}

/// Times a script, each run in a new document.
fn scripted(bench: &mut Bench, name: &str, script: &[&str]) -> Got<()> {
    bench.time(name, |bench, run| {
        let document = format!("{name}-{run}");
        bench.ma(&["new", &document])?;
        let mut args = words(&["run"]);
        args.extend(words(script));
        args.extend(words(&["-d", &document]));
        Ok(args)
    })
}

fn bearing_block(bench: &mut Bench) -> Got<()> {
    scripted(bench, "bearing-block", &[BEARING_BLOCK])
}

fn boolean(bench: &mut Bench) -> Got<()> {
    scripted(bench, "boolean", &["-e", BOOLEAN])
}

fn fillet(bench: &mut Bench) -> Got<()> {
    scripted(bench, "fillet", &["-e", FILLET])
}

fn shell(bench: &mut Bench) -> Got<()> {
    scripted(bench, "shell", &["-e", SHELL])
}

fn long_timeline(bench: &mut Bench) -> Got<()> {
    bench.document("long", LONG_TIMELINE)?;
    bench.time("long-timeline", |_, _| Ok(words(&["run", "-e", "return 1"])))?;
    bench.time("long-timeline-changed", |_, run| Ok(words(&["run", "-e", CHANGE[run % 2]])))
}

/// Twenty scripts in one MCP session that look at the long design, or in turn at it and at another.
fn session(bench: &mut Bench) -> Got<()> {
    bench.document("long", LONG_TIMELINE)?;
    bench.document("other", LONG_TIMELINE)?;
    for (name, designs) in [("session", ["long", "long"]), ("session-two-designs", ["long", "other"])] {
        let call = |id: usize| {
            let arguments = json!({ "document": designs[id % 2], "code": "return 1" });
            let params = json!({ "name": "run", "arguments": arguments });
            json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params }).to_string() + "\n"
        };
        bench.time_with(name, &(0..20).map(call).collect::<String>(), |_, _| Ok(words(&["mcp"])))?;
    }
    Ok(())
}

fn bearing_block_document(bench: &Bench) -> Got<()> {
    bench.ma(&["new", "block"])?;
    bench.ma(&["run", BEARING_BLOCK, "-d", "block"])
}

fn preview(bench: &mut Bench) -> Got<()> {
    bearing_block_document(bench)?;
    bench.time("preview", |_, _| Ok(words(&["preview"])))?;
    bench.time("preview-4096", |_, _| Ok(words(&["preview", "--width", "4096", "--height", "4096"])))
}

/// The plate of `boolean`, which takes longer to write than to work out. A bearing block is written
/// in next to no time.
fn export(bench: &mut Bench) -> Got<()> {
    bench.document("plate", BOOLEAN)?;
    bench.time("export-step", |_, _| Ok(words(&["export", "plate.step"])))?;
    bench.time("export-stl", |_, _| Ok(words(&["export", "plate.stl"])))
}

/// What an agent reads, and pays for.
fn answers(bench: &mut Bench) -> Got<()> {
    bearing_block_document(bench)?;
    bench.size("inspect", &["inspect"], "")?;
    let all = "summary,components,bodies,sketches,parameters,joints,cam,timeline,issues,selection";
    bench.size("inspect-all", &["inspect", all], "")?;
    bench.size("guide", &["guide"], "")?;
    bench.size("tools", &["mcp"], "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
}

/// The session of the designs that `push` and `verify` open in Fusion.
const SESSION: &str = "mahito-bench";

/// Closes the design that a push opened, unsaved, and its session.
fn close(bench: &Bench) -> Got<()> {
    let run = ["fusion", "run", "-", "--no-atomic", "--allow", "cloud", "-s", SESSION];
    let run: Vec<&str> = run.into_iter().chain(["--json"]).collect();
    bench.measure(&run, "doc.close(false)")?;
    bench.ma(&["fusion", "session", "close", SESSION])
}

fn push(bench: &mut Bench) -> Got<()> {
    bearing_block_document(bench)?;
    let mut open = false;
    let done = bench.time("push", |bench, _| {
        if std::mem::take(&mut open) {
            close(bench)?;
        }
        open = true;
        Ok(words(&["push", "-s", SESSION]))
    });
    // The last one, also when its push failed half way.
    let closed = if open { close(bench) } else { Ok(()) };
    done.and(closed)
}

fn verify(bench: &mut Bench) -> Got<()> {
    bearing_block_document(bench)?;
    let pushed = bench.ma(&["push", "-s", SESSION]);
    let done = pushed.and_then(|()| bench.time("verify", |_, _| Ok(words(&["verify", "-s", SESSION]))));
    let closed = close(bench);
    done.and(closed)
}

fn main() -> ExitCode {
    let mut named: Vec<String> = std::env::args().skip(1).collect();
    let before = named.len();
    named.retain(|a| a != "--json");
    let json = named.len() < before;
    if let Some(wrong) = named.iter().find(|n| !CASES.iter().any(|(name, _)| name == n)) {
        let names: Vec<&str> = CASES.iter().map(|(name, _)| *name).collect();
        eprintln!("There is no case '{wrong}'. It is one of: {}.", names.join(", "));
        return ExitCode::FAILURE;
    }
    let wanted = |name: &str| {
        if named.is_empty() { !WITH_FUSION.contains(&name) } else { named.iter().any(|n| n == name) }
    };
    let mut bench = Bench { folder: PathBuf::new(), fusion: false, json, lines: Vec::new(), failed: false };
    for &(name, case) in CASES.iter().filter(|(name, _)| wanted(name)) {
        bench.folder = std::env::temp_dir().join(format!("mahito-bench-{}-{name}", std::process::id()));
        bench.fusion = WITH_FUSION.contains(&name);
        let made = std::fs::create_dir_all(&bench.folder).map_err(say("a folder for the case"));
        if let Err(why) = made.and_then(|()| case(&mut bench)) {
            bench.failed = true;
            if !json {
                println!("FAILED {name} {why}");
            }
            bench.lines.push(json!({ "name": name, "ok": false, "error": why }));
        }
        let _ = std::fs::remove_dir_all(&bench.folder);
    }
    if json {
        println!("{:#}", json!({ "cases": bench.lines }));
    }
    if bench.failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
