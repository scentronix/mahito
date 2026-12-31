//! The add-in as Fusion runs it, but on the stand-in in `fake.rs`: `ma` is started as a program,
//! talks to the add-in over its real port, and the test plays Fusion's main thread.
//!
//! Needs `cargo build --workspace` first, for `ma` and the module, and a Python to run in. What only
//! Fusion can show (that a command really rolls back, that the shapes are right) is checked by hand
//! and by `examples/parity.rs`.

mod fake;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mahito_link::{Endpoint, Request, send};
use pyo3::prelude::*;
use pyo3::types::PyModule;
use serde_json::{Value as Json, json};

use crate::_mahito;

const MA: &str = if cfg!(windows) { "ma.exe" } else { "ma" };

/// What `cargo build` made: `ma`, and the module.
static BUILT: LazyLock<PathBuf> = LazyLock::new(|| match std::env::var_os("MAHITO_BUILT") {
    Some(folder) => folder.into(),
    // This runs from somewhere below target/debug, where they are.
    None => {
        let own = std::env::current_exe().unwrap();
        let found = own.ancestors().find(|folder| folder.join(MA).is_file());
        found.expect("run `cargo build --workspace` first").to_owned()
    }
});

/// Mahito's folder, for all the tests. The first to ask for it starts Python.
static HOME: LazyLock<PathBuf> = LazyLock::new(|| {
    let home = BUILT.join("mahito-home"); // the same each time, so that none are left lying about
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let home = mahito_script::policy::canonical(&home).unwrap();
    // SAFETY: every test asks for this before it does anything else, and waits here for it.
    unsafe { std::env::set_var("MAHITO_HOME", &home) };
    pyo3::append_to_inittab!(_mahito);
    Python::initialize();
    Python::attach(fake::install);
    home
});

/// There is one Fusion, so one test at a time.
static TURN: Mutex<()> = Mutex::new(());

fn folder(what: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("mahito-{what}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let path = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&path).unwrap();
    mahito_script::policy::canonical(&path).unwrap()
}

/// Fusion with the add-in in it, and a project folder to call it from.
struct Fusion {
    /// Goes with this.
    folder: PathBuf,
    /// Where `ma` is started, if not in `folder`.
    elsewhere: Option<PathBuf>,
    /// What is set for `ma`, besides Mahito's folder.
    env: Vec<(&'static str, String)>,
    addin: Py<PyModule>,
    _turn: MutexGuard<'static, ()>,
}

impl Fusion {
    fn new() -> Fusion {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        LazyLock::force(&HOME);
        // As Fusion loads it.
        let code = c_str(include_str!("../../../../addin/Mahito/Mahito.py"));
        let addin = Python::attach(|py| {
            fake::restart(py);
            PyModule::from_code(py, &code, c"Mahito.py", c"Mahito").unwrap().unbind()
        });
        let fusion = Fusion { folder: folder("project"), elsewhere: None, env: Vec::new(), addin, _turn: turn };
        fusion.configure(json!({}));
        assert_eq!(fusion.note(), None);
        fusion
    }

    /// Starts the add-in again, as its owner configured it.
    fn configure(&self, config: Json) {
        self.call("stop");
        std::fs::write(HOME.join("config.json"), config.to_string()).unwrap();
        self.call("run");
    }

    /// Starts the add-in again, after `meanwhile` with none.
    fn restart(&self, meanwhile: impl FnOnce(&mut fake::World)) {
        self.call("stop");
        fake::with(meanwhile);
        self.call("run");
    }

    fn call(&self, name: &str) {
        Python::attach(|py| self.addin.call_method1(py, name, (py.None(),)).map(drop)).unwrap();
    }

    fn note(&self) -> Option<String> {
        std::fs::read_to_string(HOME.join("addin-error.txt")).ok()
    }

    fn start(&self, args: &[&str]) -> Child {
        let mut command = Command::new(BUILT.join(MA));
        for name in ["MAHITO_HOST", "MAHITO_PORT", "MAHITO_TOKEN", "MAHITO_SESSION", "MAHITO_DOCUMENT"] {
            command.env_remove(name);
        }
        command.env("MAHITO_HOME", &*HOME).envs(self.env.iter().map(|(name, value)| (name, value)));
        command.arg("fusion").args(args).arg("--json").current_dir(self.elsewhere.as_ref().unwrap_or(&self.folder));
        command.stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap()
    }

    /// Plays Fusion's event loop until `ma` has its answer.
    fn finish(&self, mut ma: Child) -> Json {
        while ma.try_wait().unwrap().is_none() {
            Python::attach(fake::pump);
            std::thread::sleep(Duration::from_millis(2));
        }
        serde_json::from_slice(&ma.wait_with_output().unwrap().stdout).unwrap()
    }

    /// Runs one of Mahito's own scripts and gives all of what it answers, as `ma pull` gets it.
    fn builtin(&self, name: &str) -> Json {
        let request = Request {
            cmd: "builtin".into(),
            params: json!({ "name": name }),
            project: Some(self.folder.to_string_lossy().into_owned()),
            ..Request::default()
        };
        let asked = std::thread::spawn(move || send(&Endpoint::find().unwrap(), &request).unwrap());
        while !asked.is_finished() {
            Python::attach(fake::pump);
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut answer = asked.join().unwrap();
        assert_eq!(answer["ok"], true, "{name}: {answer:#}");
        answer["result"].take()
    }

    fn ma(&self, args: &[&str]) -> Json {
        let mut answer = self.finish(self.start(args));
        assert_eq!(answer["ok"], true, "{args:?}: {answer:#}");
        answer["result"].take()
    }

    fn fails(&self, args: &[&str]) -> Json {
        let mut answer = self.finish(self.start(args));
        assert_eq!(answer["ok"], false, "{args:?} should fail: {answer:#}");
        answer["error"].take()
    }
}

impl Drop for Fusion {
    fn drop(&mut self) {
        self.call("stop");
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn c_str(text: &str) -> std::ffi::CString {
    std::ffi::CString::new(text).unwrap()
}

/// The names of the features in the document in front.
fn names() -> Vec<String> {
    fake::with(|world| {
        let front = &world.documents[world.active.expect("a document is open")];
        front.features.iter().map(|(name, _)| name.clone()).collect()
    })
}

/// How many features each open document has.
fn counts() -> Vec<usize> {
    fake::with(|world| world.open().into_iter().map(|at| world.documents[at].features.len()).collect())
}

fn text<'a>(answer: &'a Json, key: &str) -> &'a str {
    answer[key].as_str().unwrap_or_else(|| panic!("no {key} in {answer:#}"))
}

const SKETCH: &str = "root.sketches.add('XY')";

// --- scripts -----------------------------------------------------------------------------------

#[test]
fn a_script_is_one_step() {
    let fusion = Fusion::new();
    let script = "const a = root.sketches.add('XY'); a.name = ma.params.name; root.sketches.add('XY'); return a";
    let out = fusion.ma(&["run", "-e", script, "--param", "name=outline"]);
    assert_eq!(out["result"], json!({ "$type": "adsk.fusion.Sketch", "name": "outline" }));
    assert_eq!((&out["document"], &out["changed"]["timeline"]), (&json!("Untitled"), &json!("+2")));
    assert_eq!(names(), ["outline", "Sketch2"]);
    assert_eq!(fusion.ma(&["undo"])["changed"]["removed"], json!(["outline", "Sketch2"]));
    assert!(names().is_empty());
    assert_eq!(fusion.ma(&["undo"])["steps"], 0);
    assert_eq!(fusion.ma(&["redo"])["changed"]["timeline"], "+2");
    assert_eq!(fusion.ma(&["undo", "--steps", "0"])["steps"], 0);
    assert_eq!(names(), ["outline", "Sketch2"]);
}

#[test]
fn a_script_that_fails_leaves_nothing() {
    let fusion = Fusion::new();
    let script = "root.sketches.add('XY')\nconsole.log('here')\nroot.sketches.item(0).name = ''";
    let error = fusion.fails(&["run", "-e", script]);
    assert_eq!((&error["code"], &error["details"]["line"]), (&json!("FUSION_ERROR"), &json!(3)));
    assert_eq!((&error["details"]["rolled_back"], &error["details"]["logs"]), (&json!(true), &json!(["here"])));
    assert!(names().is_empty());
    let note = fake::with(|world| world.notes[0].clone());
    assert!(note.contains("a name cannot be empty"), "{note}");
    let error = fusion.fails(&["run", "--no-atomic", "-e", "root.sketches.add('XY'); throw new Error('no')"]);
    assert_eq!(error["details"]["rolled_back"], false);
    assert_eq!(names(), ["Sketch1"]);
}

#[test]
fn a_probe_is_thrown_away() {
    let fusion = Fusion::new();
    let out = fusion.ma(&["run", "--probe", "-e", "root.sketches.add('XY'); return root.sketches.count"]);
    assert_eq!((&out["result"], &out["would_change"]["timeline"]), (&json!(1), &json!("+1")));
    assert!(names().is_empty());
}

#[test]
fn a_picture_of_a_probe_shows_what_it_made() {
    let fusion = Fusion::new();
    let out = fusion.ma(&["run", "--probe", "--preview", "-e", SKETCH]);
    assert!(Path::new(text(&out["preview"], "path")).is_file());
    assert_eq!(fake::with(|world| world.seen.clone()), [[("Sketch1".to_owned(), false)]]);
    assert!(names().is_empty());
}

#[test]
fn what_a_picture_hides_comes_back() {
    let fusion = Fusion::new();
    // As it was opened, and with what someone may have done to it on the screen.
    let ways: [&[(&str, bool)]; 4] =
        [&[], &[("lid:1 isIsolated", true)], &[("lid:1 isLightBulbOn", false)], &[("knob isLightBulbOn", false)]];
    for before in ways {
        let before: fake::Switches = before.iter().map(|(what, on)| ((*what).to_owned(), *on)).collect();
        fake::with(|world| world.documents[0].switches = before.clone());
        let shown = |more: &[&str]| {
            assert!(Path::new(text(&fusion.ma(&[&["preview"], more].concat()), "path")).is_file());
            assert_eq!(fake::with(|world| world.documents[0].switches.clone()), before, "Fusion put it all back");
            fake::with(|world| world.shown.pop()).expect("a picture")
        };
        assert_eq!(shown(&["--body", "block"]), ["block"], "{before:?}");
        assert_eq!(shown(&["--body", "knob"]), ["knob", "knob"], "{before:?}");
        assert_eq!(shown(&["--component", "lid", "--body", "plate"]), ["plate"], "{before:?}");
        assert!(shown(&["--component", "lid"]).starts_with(&["plate"]), "{before:?}");
        assert!(shown(&["--component", "(Unsaved)"]).starts_with(&["block"]), "{before:?}");
        let isolated = before.contains_key("lid:1 isIsolated");
        assert_eq!(shown(&[]).contains(&"block"), !isolated, "without a name it is what the screen shows");
    }
    assert!(text(&fusion.fails(&["preview", "--component", "nose"]), "hint").contains("(Unsaved), lid"));
}

#[test]
fn what_overlaps_is_told_with_its_place() {
    let fusion = Fusion::new();
    let set = |more_lids: usize, overlaps: &[([&'static str; 2], Option<f64>)]| {
        fake::with(|world| {
            (world.documents[0].more_lids, world.documents[0].overlaps) = (more_lids, overlaps.to_vec());
        });
    };
    let pair = |one: &str, two: &str, volume: i64| json!({ "one": one, "two": two, "volume": volume });

    // Placed once.
    set(0, &[(["block", "lid:1/plate"], Some(4.0))]);
    let found = fusion.ma(&["interference"]);
    assert_eq!((&found["compared"], &found["not_checked"]), (&json!(4), &json!([])));
    assert_eq!(found["overlaps"], json!([pair("block", "lid:1/plate", 4)]));

    // Placed three times: in the block, in one another, and one by itself. Two bodies have one name.
    let many = [
        (["block", "lid:2/plate"], Some(4.0)),
        (["lid:1/plate", "lid:3/plate"], Some(3.0)),
        (["lid:2/knob", "lid:3/plate"], Some(2.0)),
    ];
    set(2, &many);
    let expected = [
        pair("block", "lid:2/plate", 4),
        pair("lid:1/plate", "lid:3/plate", 3),
        pair("lid:2/knob", "lid:3/plate", 2),
        pair("lid:2/knob", "lid:3/plate", 2),
    ];
    assert_eq!(fusion.ma(&["interference"])["overlaps"], json!(expected));
    let clearance = |two: &str| {
        let out = fusion.ma(&["clearance", "block", two]);
        (out["distance"].clone(), out["overlap"].clone(), out["volume"].clone(), out["reason"].is_string())
    };
    assert_eq!(clearance("lid:1"), (json!(1), json!(false), Json::Null, false), "what lid:2 does is not its doing");
    assert_eq!(clearance("lid:2"), (json!(0), json!(true), json!(4), false));

    // Bodies that are hidden count.
    let hidden = [("plate isLightBulbOn".to_owned(), false)];
    fake::with(|world| world.documents[0].switches = hidden.into());
    assert_eq!(clearance("lid:2"), (json!(0), json!(true), json!(4), false));
    assert_eq!(fusion.ma(&["interference"])["overlaps"], json!(expected));

    // One pair that Fusion cannot work out costs no other, and does not make an overlap uncertain.
    set(0, &[(["block", "lid:1/plate"], Some(4.0)), (["block", "lid:1/knob"], None)]);
    assert_eq!(clearance("lid"), (json!(0), json!(true), Json::Null, true));
    assert_eq!(clearance("lid:1/plate"), (json!(0), json!(true), json!(4), false));
    let found = fusion.ma(&["interference"]);
    assert_eq!(found["overlaps"], json!([pair("block", "lid:1/plate", 4)]));
    assert_eq!(found["not_checked"][0]["bodies"], json!(["block", "lid:1/knob"]));
    set(0, &[(["block", "lid:1/knob"], None)]);
    assert_eq!(clearance("lid"), (json!(1), Json::Null, Json::Null, true));
}

#[test]
fn four_views_are_refused_before_a_script_runs() {
    let fusion = Fusion::new();
    let error = fusion.fails(&["run", "--preview", "--view", "all", "-e", SKETCH]);
    assert_eq!((&error["code"], names().len()), (&json!("BAD_PARAMS"), 0));
    assert!(text(&error, "hint").contains("one after another"));
    fusion.ma(&["run", "--view", "all", "-e", "1"]); // no picture is asked for
    // Whoever calls the add-in without `ma` is told the same.
    let request = mahito_link::Request {
        cmd: "builtin".into(),
        params: json!({ "name": "preview", "params": { "view": "all", "out": "a.png" } }),
        ..mahito_link::Request::default()
    };
    let asked = std::thread::spawn(move || mahito_link::send(&mahito_link::Endpoint::find()?, &request));
    while !asked.is_finished() {
        Python::attach(fake::pump);
        std::thread::sleep(Duration::from_millis(2));
    }
    let answer = asked.join().unwrap().expect("an answer of the script");
    assert_eq!((&answer["ok"], &answer["error"]["code"]), (&json!(false), &json!("BAD_PARAMS")));
}

#[test]
fn what_fusion_warns_about_is_reported() {
    let fusion = Fusion::new();
    let out = fusion.ma(&["run", "-e", "root.sketches.add('warn')"]);
    assert_eq!(out["issues"][0]["state"], "warning");
    assert_eq!(out["issues"][0]["message"], "the profile is open");
    for args in [&["preview"][..], &["export", "a.f3d"]] {
        assert_eq!(fusion.ma(args)["issues"], out["issues"], "{args:?}");
    }
    assert_eq!(fusion.ma(&["undo"])["issues"], json!([]));
    assert_eq!(fusion.ma(&["redo"])["issues"], out["issues"]);
}

#[test]
fn values_cross_as_what_they_are() {
    let fusion = Fusion::new();
    let script = r#"
        const p = adsk.core.Point3D.create(1, 2.5, -3), a = root.sketches.add('XY'), b = root.sketches[0]
        return { p, list: root.allJoints, same: a.equals(b), none: root.sketches["nope"],
                 cast: adsk.fusion.Design.cast(root), cam, many: root.sketches.map((s) => s.name) }"#;
    assert_eq!(
        fusion.ma(&["run", "-e", script])["result"],
        json!({
            "p": { "$type": "adsk.core.Point3D", "x": 1, "y": 2.5, "z": -3 },
            "list": [1, 2], "same": true, "none": null, "cast": null, "cam": null, "many": ["Sketch1"],
        })
    );
}

#[test]
fn mistakes_are_explained() {
    let fusion = Fusion::new();
    for (script, code, says) in [
        ("root.sketchs", "NO_MEMBER", "'sketches'"),
        ("root.sketches.add(3)", "TYPE_ERROR", "(planarEntity, occurrenceForCreation)"),
        ("design.rootComponent = 1", "READ_ONLY", "read-only"),
        ("adsk.fusion.Nope", "NO_MEMBER", "no class 'Nope'"),
        ("root.__class__", "NO_MEMBER", "__class__"),
        ("adsk.fusion.os", "NO_MEMBER", "no class 'os'"),
    ] {
        let error = fusion.fails(&["run", "-e", script]);
        assert_eq!(error["code"], code, "{error:#}");
        assert!(error.to_string().contains(says), "{says}: {error:#}");
    }
}

// --- confinement -------------------------------------------------------------------------------

#[test]
fn a_script_stays_inside() {
    let fusion = Fusion::new();
    for (script, capability) in [
        ("app.executeTextCommand('x')", "text-commands"),
        ("ui.messageBox('hello')", "ui"),
        ("ui.commandDefinitions", "addins"),
        ("doc.close(false)", "cloud"),
        ("adsk.core.HttpRequest.create('http://x', 0)", "net"),
        ("root.sketches.add('XY').importSVG('/etc/hosts', 1)", "fs"),
        ("root.sketches.add('XY').importSVG('../x.svg', 1)", "fs"),
    ] {
        let error = fusion.fails(&["run", "-e", script]);
        assert_eq!(error["details"]["capability"], capability, "{script}: {error:#}");
        assert!(["DENIED", "OUTSIDE_PROJECT"].contains(&text(&error, "code")), "{error:#}");
    }
    fusion.ma(&["run", "-e", "root.sketches.add('XY').importSVG('/etc/hosts', 1)", "--allow", "fs"]);
    fusion.ma(&["run", "--no-atomic", "-e", "doc.close(false)", "--allow", "cloud"]);
    assert_eq!(fake::with(|world| world.active), None);
    assert_eq!(fusion.fails(&["inspect"])["code"], "NO_DOCUMENT");
}

#[test]
fn another_machine_gets_a_folder_of_its_own() {
    let mut fusion = Fusion::new();
    let endpoint: Json = serde_json::from_slice(&std::fs::read(HOME.join("endpoint.json")).unwrap()).unwrap();
    let there = [
        ("MAHITO_HOST", "localhost".to_owned()),
        ("MAHITO_PORT", endpoint["port"].to_string()),
        ("MAHITO_TOKEN", text(&endpoint, "token").to_owned()),
    ];
    fusion.env = there.to_vec();
    let file = HOME.join("files").join("a.f3d");
    assert_eq!(fusion.ma(&["export", "a.f3d"])["path"], json!(file));
    let own = fusion.folder.join("a.f3d");
    assert_eq!(fusion.fails(&["export", &own.to_string_lossy()])["code"], "OUTSIDE_PROJECT");
    fusion.env[2].1 = "guess".to_owned();
    assert_eq!(fusion.fails(&["inspect"])["code"], "UNAUTHORIZED");
    for missing in [1, 2] {
        // It must not end up at the Fusion on this machine.
        fusion.env = there.to_vec();
        fusion.env[missing].1 = String::new();
        let error = fusion.fails(&["status"]);
        assert!(text(&error, "message").contains(there[missing].0), "{error:#}");
    }
}

#[test]
fn a_script_imports_files_only_from_the_machine_fusion_is_on() {
    let mut fusion = Fusion::new();
    let sketch = "export const sketch = () => {\n  root.sketches.add('XY')\n  return root.sketches.nope\n}";
    std::fs::write(fusion.folder.join("sketch.js"), sketch).unwrap();
    let error = fusion.fails(&["run", "-e", "import { sketch } from './sketch.js'\nsketch()"]);
    assert_eq!((&error["details"]["file"], &error["details"]["line"]), (&json!("sketch.js"), &json!(3)), "{error:#}");
    assert!(names().is_empty());

    let endpoint: Json = serde_json::from_slice(&std::fs::read(HOME.join("endpoint.json")).unwrap()).unwrap();
    fusion.env = vec![
        ("MAHITO_HOST", "127.0.0.1".into()),
        ("MAHITO_PORT", endpoint["port"].to_string()),
        ("MAHITO_TOKEN", text(&endpoint, "token").into()),
    ];
    let error = fusion.fails(&["run", "-e", "await import('./sketch.js')"]);
    assert!(text(&error, "hint").contains("the machine Fusion runs on"), "{error:#}");
}

#[test]
fn the_owner_has_the_last_word() {
    let mut fusion = Fusion::new();
    fusion.configure(json!({ "allow_ceiling": ["fs"] }));
    assert_eq!(fusion.fails(&["run", "-e", "1", "--allow", "cloud"])["code"], "DENIED");
    fusion.ma(&["run", "-e", "1", "--allow", "fs"]);
    fusion.configure(json!({ "project_ceiling": fusion.folder }));
    fusion.ma(&["run", "-e", "1"]);
    fusion.elsewhere = Some(std::env::temp_dir());
    assert_eq!(fusion.fails(&["run", "-e", "1"])["code"], "DENIED");
}

// --- looking and writing -----------------------------------------------------------------------

#[test]
fn reports_and_files() {
    let fusion = Fusion::new();
    fusion.ma(&["run", "-e", SKETCH]);
    assert_eq!(fusion.ma(&["inspect", "timeline"])["timeline"]["count"], 1);
    let shot = fusion.folder.join(".mahito").join("previews").join("fusion-top.png");
    assert_eq!(fusion.ma(&["preview", "--view", "top"])["path"], json!(shot));
    assert!(shot.is_file());
    assert_eq!(fusion.ma(&["export", "out/a.f3d"])["bytes"], "archive".len());
    assert_eq!(fusion.fails(&["export", "../a.f3d"])["code"], "OUTSIDE_PROJECT");
    assert!(text(&fusion.fails(&["export", "a.dxf"]), "hint").contains("`ma pull`"));
    assert!(!text(&fusion.fails(&["export", "a.txt"]), "hint").contains("dxf"));
    let saved = fusion.ma(&["snapshot", "save", "first try"]);
    assert!(fusion.folder.join(text(&saved, "file")).is_file());
    let list = fusion.ma(&["snapshot", "list"]);
    assert_eq!((&list["snapshots"][0]["name"], &list["snapshots"][1]), (&json!("first try"), &Json::Null));
    assert!(text(&fusion.fails(&["snapshot", "restore", "nope"]), "hint").contains("first try"));
    fake::with(|world| world.close(0)); // as in a Fusion that was just started
    fusion.ma(&["snapshot", "restore", "latest", "-s", "again"]);
    assert_eq!(fusion.ma(&["status"])["documents"][0]["sessions"], json!(["again"]));
}

#[test]
fn the_api_describes_itself() {
    let fusion = Fusion::new();
    fake::with(|world| world.close(0)); // it takes none
    let found = fusion.ma(&["describe", "Sketches"]);
    let has = |list: &Json, line: &str| list.as_array().unwrap().iter().any(|each| each == line);
    let add = "add(planarEntity, occurrenceForCreation) -> Sketch // Creates a sketch";
    assert!(has(&found["methods"], add) && has(&found["properties"], "count: int (read-only)"), "{found:#}");
    let member = fusion.ma(&["describe", "adsk.core.Point3D.create"]);
    assert_eq!(member["signature"], "create(x: float, y: float, z: float) -> Point3D");
    assert!(has(&fusion.ma(&["describe", "sketc"])["matches"], "adsk.fusion.Sketches"));
    assert_eq!(fusion.fails(&["describe", "nosuchthing"])["code"], "NO_MEMBER");
}

// --- manufacturing -----------------------------------------------------------------------------

/// The manufacturing data of the document in front.
fn cam<T>(work: impl FnOnce(&mut fake::Cam) -> T) -> T {
    fake::with(|world| {
        let front = world.active.expect("a document is open");
        work(world.documents[front].cam.as_mut().expect("it has manufacturing data"))
    })
}

/// A document with a setup `top` in which there are two operations, and nothing is computed.
fn with_a_setup() -> Fusion {
    let fusion = Fusion::new();
    fusion.ma(&["cam", "enable"]);
    cam(|cam| {
        let top = cam.add_setup("top");
        cam.add_operation(top, "face");
        cam.add_operation(top, "drill");
    });
    fusion
}

/// One value of every operation in an answer.
fn each<'a>(answer: &'a Json, key: &str) -> Vec<&'a Json> {
    answer["operations"].as_array().unwrap().iter().map(|operation| &operation[key]).collect()
}

#[test]
fn a_document_gets_its_manufacturing_data() {
    let fusion = Fusion::new();
    assert_eq!(fusion.fails(&["cam", "generate"])["code"], "NO_CAM");
    assert_eq!(fusion.ma(&["cam", "enable"])["created"], true);
    // The person is back where they were.
    assert_eq!(fake::with(|world| world.workspace.clone()), "FusionSolidEnvironment");
    assert_eq!(fusion.ma(&["cam", "enable"])["created"], false);
    assert_eq!(fusion.ma(&["run", "-e", "return cam.setups.count"])["result"], 0);
    assert!(text(&fusion.fails(&["cam", "post", "grbl"]), "message").contains("no setups"));
}

#[test]
fn toolpaths_are_waited_for() {
    let fusion = with_a_setup();
    let out = fusion.ma(&["cam", "generate"]);
    assert_eq!((&out["computed"], &out["already_valid"], &out["problems"]), (&json!(2), &json!(0), &json!(0)));
    assert_eq!(each(&out, "name"), ["face", "drill"]);
    assert_eq!(each(&out, "toolpath"), ["valid", "valid"]);
    assert_eq!(
        out["operations"][0]["machining"],
        json!({ "seconds": 90, "feed_cm": 120, "rapid_cm": 30, "tool_changes": 1 })
    );
    cam(|cam| cam.operations[1].toolpath = Some(false)); // as when the design changed
    let out = fusion.ma(&["cam", "generate"]);
    assert_eq!((&out["computed"], &out["already_valid"]), (&json!(1), &json!(1)));
    assert_eq!(each(&out, "toolpath"), ["valid", "valid"]);
    assert_eq!(fusion.ma(&["cam", "generate", "--operation", "face", "--all"])["computed"], 1);
    assert!(text(&fusion.fails(&["cam", "generate", "--operation", "bore"]), "hint").contains("'face', 'drill'"));
}

#[test]
fn toolpaths_that_take_too_long_go_on() {
    let fusion = with_a_setup();
    cam(|cam| cam.operations[1].takes = usize::MAX);
    let error = fusion.fails(&["cam", "generate", "--timeout-ms", "200"]);
    assert_eq!(error["code"], "LIMIT", "{error:#}");
    (0..3).for_each(|_| fake::compute()); // on a slow machine the first is not there yet either
    let state = |i: usize| fusion.ma(&["inspect", "cam"])["cam"]["setups"]["items"][0]["operations"]["items"][i].take();
    assert_eq!((&state(0)["toolpath"], &state(1)["toolpath"]), (&json!("valid"), &json!("no toolpath")));
    cam(|cam| cam.operations[1].takes = 3);
    assert_eq!(fusion.ma(&["cam", "generate"])["computed"], 1);
    assert_eq!(state(1)["toolpath"], "valid");
}

#[test]
fn an_operation_that_fails_says_why() {
    let fusion = with_a_setup();
    let why = "Hole Faces: No faces selected for drill operation.";
    cam(|cam| cam.operations[1].error = why);
    let out = fusion.ma(&["cam", "generate"]);
    assert_eq!((&out["computed"], &out["problems"]), (&json!(2), &json!(1)));
    assert_eq!(each(&out, "toolpath"), ["valid", "no toolpath"]);
    assert_eq!(each(&out, "error"), [&Json::Null, &json!(why)]);
    assert_eq!(out["operations"][1]["machining"], Json::Null);
}

/// Each is told by its setup and its name.
#[test]
fn operations_are_not_mixed_up() {
    let fusion = with_a_setup();
    cam(|cam| {
        let other = cam.add_setup("top");
        cam.add_operation(other, "face").error = "nothing to face";
        cam.add_operation(other, "bore");
    });
    fusion.ma(&["run", "-e", "cam.setups.item(1).allOperations.item(1).name = 'face'"]);
    let out = fusion.ma(&["cam", "generate"]);
    assert_eq!(each(&out, "setup"), ["top", "top", "top1", "top1"]);
    assert_eq!(each(&out, "name"), ["face", "drill", "face (2)", "face1"]);
    assert_eq!(each(&out, "toolpath"), ["valid", "valid", "no toolpath", "valid"]);
    assert_eq!(fusion.ma(&["cam", "generate", "--setup", "top"])["already_valid"], 2);
    assert!(text(&fusion.fails(&["cam", "post", "grbl"]), "hint").contains("'top', 'top1'"));
}

#[test]
fn a_picture_has_the_toolpaths_that_were_asked_for() {
    let fusion = with_a_setup();
    cam(|cam| {
        let other = cam.add_setup("bottom");
        cam.add_operation(other, "rough");
        cam.add_setup("empty");
    });
    fusion.ma(&["cam", "generate"]);
    let shown = |more: &[&str]| {
        let out = fusion.ma(&[&["preview"], more].concat());
        assert!(Path::new(text(&out, "path")).is_file());
        let seen = fake::with(|world| world.toolpaths.pop()).expect("a picture");
        assert_eq!(out["operations"], json!(seen), "it says what is in it");
        out
    };
    let out = shown(&["--setup", "top"]);
    assert_eq!((&out["setup"], &out["operations"]), (&json!("top"), &json!(["face", "drill"])));
    assert!(out.get("left_out").is_none() && text(&out, "path").ends_with("fusion-setup-top-iso.png"), "{out:#}");
    let out = shown(&["--operation", "drill", "--view", "top", "--out", "drill.png"]);
    assert_eq!((&out["setup"], &out["operations"]), (&json!("top"), &json!(["drill"])));
    let out = shown(&["--setup", "bottom", "--operation", "rough"]);
    assert_eq!((&out["setup"], &out["operations"]), (&json!("bottom"), &json!(["rough"])));

    let wrong = |more: &[&str], message: &str, hint: &str| {
        let error = fusion.fails(&[&["preview"], more].concat());
        assert!(text(&error, "message").contains(message), "{error:#}");
        assert!(text(&error, "hint").contains(hint), "{error:#}");
        assert!(fake::with(|world| world.toolpaths.is_empty()), "no picture is taken");
        error["code"].as_str().unwrap().to_owned()
    };
    assert_eq!(wrong(&["--setup", "nose"], "no setup named 'nose'", "'top', 'bottom', 'empty'"), "BAD_PARAMS");
    wrong(&["--setup", "empty"], "'empty' has no operations", "setup.operations");
    wrong(&["--setup", "empty", "--operation", "face"], "'empty' has no operations", "setup.operations");
    wrong(&["--setup", "bottom", "--operation", "drill"], "no operation named 'drill'", "There are: 'rough'.");
    wrong(&["--setup", "top", "--body", "block"], "whole part", "Leave");
    wrong(&["--setup", "top", "--view", "all"], "one view at a time", "one after another");

    // One that is not as it should be is told, and never shown as if it were.
    cam(|cam| cam.operations[0].toolpath = Some(false));
    let out = shown(&["--setup", "top"]);
    assert_eq!(out["operations"], json!(["drill"]));
    assert_eq!(out["left_out"], json!([{ "name": "face", "toolpath": "out of date" }]));
    cam(|cam| cam.operations[1].suppressed = true);
    let code = wrong(
        &["--setup", "top"],
        "'face' (out of date), 'drill' (suppressed)",
        "`ma fusion cam generate --setup \"top\"`",
    );
    assert_eq!(code, "NO_TOOLPATH");
    wrong(
        &["--setup", "top", "--operation", "face"],
        "'face' (out of date)",
        "`ma fusion cam generate --setup \"top\" --operation \"face\"`",
    );
    wrong(&["--operation", "drill"], "'drill' (suppressed)", "isSuppressed");
}

#[test]
fn a_picture_of_toolpaths_leaves_fusion_as_it_was() {
    let fusion = with_a_setup();
    fusion.ma(&["cam", "generate"]);
    fusion.ma(&["run", "--no-atomic", "-e", "ui.activeSelections.add(root.bRepBodies.item(0))"]);
    let before = cam(|cam| cam.clone());
    for (workspace, blind) in
        [("FusionSolidEnvironment", false), ("FusionSolidEnvironment", true), ("CAMEnvironment", true)]
    {
        fake::with(|world| (world.workspace, world.blind, world.camera) = (workspace.to_owned(), blind, 5));
        let args = ["preview", "--setup", "top", "--view", "top"];
        if blind {
            assert_eq!(fusion.fails(&args)["code"], "FUSION_ERROR");
        } else {
            fusion.ma(&args);
        }
        let now = fake::with(|world| (world.workspace.clone(), world.camera));
        assert_eq!(now, (workspace.to_owned(), 5));
        let selection = fusion.ma(&["inspect", "selection"])["selection"].take();
        assert_eq!((&selection["count"], &selection["items"][0]["name"]), (&json!(1), &json!("block")));
        assert!(cam(|cam| *cam == before));
        assert_eq!(fusion.ma(&["undo"])["steps"], 0);
    }
    // Changing the workspace would end what the person is doing.
    fake::with(|world| world.active_command = "Extrude".to_owned());
    assert_eq!(fusion.fails(&["preview", "--setup", "top"])["code"], "USER_BUSY");
}

#[test]
fn posts_are_found() {
    let fusion = Fusion::new();
    let out = fusion.ma(&["cam", "posts", "fanuc", "--limit", "1"]);
    let post =
        json!({ "name": "FANUC", "vendor": "Fanuc", "extension": "nc", "library": "fusion", "for": ["milling"] });
    assert_eq!((&out["count"], &out["posts"]), (&json!(2), &json!([post])));
    assert!(out["truncated"].is_string());
    assert_eq!(fusion.ma(&["cam", "posts", "heidenhain"])["count"], 0);
}

#[test]
fn posting_leaves_a_file_and_nothing_else() {
    let fusion = with_a_setup();
    let error = fusion.fails(&["cam", "post", "fanuc"]);
    assert_eq!(error["code"], "NO_TOOLPATH");
    fusion.ma(&["cam", "generate"]);
    cam(|cam| cam.operations[1].toolpath = Some(false));
    let error = fusion.fails(&["cam", "post", "fanuc"]);
    assert_eq!(error["code"], "NO_TOOLPATH");
    assert!(text(&error, "message").contains("1 of the 2") && text(&error, "message").contains("'drill'"), "{error:#}");
    fusion.ma(&["cam", "generate"]);

    let error = fusion.fails(&["cam", "post", "heidenhain"]);
    assert!(text(&error, "message").contains("no post processor named 'heidenhain'"), "{error:#}");
    let error = fusion.fails(&["cam", "post", "fan"]);
    assert!(text(&error, "message").contains("2 post processors match"), "{error:#}");
    assert!(text(&error, "hint").contains("'FANUC', 'FANUC Turning'"), "{error:#}");
    assert_eq!(fusion.fails(&["cam", "post", "fanuc", "--name", "../1001"])["code"], "BAD_PARAMS");
    assert_eq!(fusion.fails(&["cam", "post", "fanuc", "--out", "../nc"])["code"], "OUTSIDE_PROJECT");
    assert!(!fusion.folder.join("nc").exists());

    let before = cam(|cam| cam.clone());
    let out = fusion.ma(&["cam", "post", "fanuc", "--name", "bracket"]);
    let file = fusion.folder.join("nc").join("bracket.nc");
    assert_eq!((&out["post"]["name"], &out["files"][0]["path"]), (&json!("FANUC"), &json!(file)));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "Obracket\nFANUC\nface\ndrill");
    assert!(cam(|cam| *cam == before), "the program it posts through must not stay");
    assert_eq!(fusion.ma(&["undo"])["steps"], 0);
    // Part of a name is enough where only one has it.
    assert_eq!(fusion.ma(&["cam", "post", "gr"])["post"]["name"], "Grbl");
}

// --- documents ---------------------------------------------------------------------------------

#[test]
fn a_session_keeps_to_its_document() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "new", "bracket", "--units", "in"]);
    assert_eq!(fake::with(|world| world.documents[1].units), 3);
    fake::with(|world| world.active = Some(0)); // the person clicks another tab
    fusion.ma(&["run", "-e", SKETCH, "-s", "bracket"]);
    assert_eq!(counts(), [0, 1]);
    let status = fusion.ma(&["status"]);
    let sessions: Vec<_> = status["documents"].as_array().unwrap().iter().map(|d| &d["sessions"]).collect();
    assert_eq!(sessions, [&json!([]), &json!(["bracket"])]);
    assert_eq!(fusion.ma(&["session", "attach", "first", "--document", "#1"])["document"], "Untitled");
    assert_eq!(fusion.fails(&["session", "attach", "x", "--document", "Untitled"])["code"], "NO_DOCUMENT");
    fake::with(|world| world.close(1));
    assert!(text(&fusion.fails(&["inspect", "-s", "bracket"]), "message").contains("closed"));
    assert_eq!(fusion.ma(&["status"])["closed_sessions"], json!(["bracket"]));
    fusion.ma(&["session", "close", "bracket"]);
    fusion.ma(&["run", "--no-atomic", "-e", "app.documents.add(0)", "--allow", "cloud", "-s", "first"]);
    fusion.ma(&["run", "-e", SKETCH, "-s", "first"]);
    assert_eq!(counts(), [0, 1]);
    fusion.ma(&["run", "--no-atomic", "-e", "doc.close(false)", "--allow", "cloud", "-s", "first"]);
    // It must not move to what is left.
    assert!(text(&fusion.fails(&["inspect", "-s", "first"]), "message").contains("closed"));
    assert_eq!(fusion.fails(&["inspect", "-s", "bracket"])["code"], "NO_DOCUMENT");
}

/// The sessions of each open document, as `status` has them.
fn sessions(fusion: &Fusion) -> Vec<Json> {
    let mut status = fusion.ma(&["status"]);
    status["documents"].as_array_mut().unwrap().iter_mut().map(|document| document["sessions"].take()).collect()
}

#[test]
fn a_session_is_found_again_after_a_restart() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "attach", "first"]);
    assert_eq!(fusion.ma(&["status"])["documents"][0]["modified"], true);
    fusion.ma(&["session", "attach", "alias"]); // a document can have several
    fusion.ma(&["session", "attach", "alias"]);
    // One write for each name: taking the old ones off first could lose them.
    assert_eq!(fake::with(|world| world.documents[0].writes), 2);
    fusion.ma(&["session", "new", "bracket"]);
    fusion.ma(&["run", "-e", SKETCH, "-s", "bracket"]);
    fusion.ma(&["undo", "-s", "bracket"]);
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!(["alias", "first"]), json!(["bracket"])]);
    fake::with(|world| world.active = Some(0));
    fusion.ma(&["run", "-e", SKETCH, "-s", "bracket"]);
    assert_eq!(counts(), [0, 1]);
    assert!(text(&fusion.fails(&["inspect", "-s", "nope"]), "hint").contains("alias, bracket, first"));

    // A Fusion that was quit: the person opens the one they had saved.
    fusion.restart(|world| {
        world.close(1);
        world.close(0);
        world.open_again(0);
        world.add();
    });
    fusion.ma(&["run", "-e", SKETCH, "-s", "first"]);
    assert_eq!(counts(), [1, 0]);
    assert_eq!(fusion.fails(&["inspect", "-s", "bracket"])["code"], "NO_DOCUMENT");
    fusion.ma(&["session", "close", "first"]);
    assert_eq!(sessions(&fusion), [json!(["alias"]), json!([])]);
    fusion.restart(|_| ());
    fusion.ma(&["session", "close", "alias"]); // also one it has not used since
    assert_eq!(sessions(&fusion), [json!([]), json!([])]);
    assert_eq!(fusion.fails(&["session", "close", "alias"])["code"], "NO_DOCUMENT");
}

#[test]
fn a_document_that_is_opened_again_has_its_session() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "attach", "bracket"]);
    fake::with(|world| world.close(0));
    assert_eq!(fusion.ma(&["status"])["closed_sessions"], json!(["bracket"]));
    fake::with(|world| world.open_again(0));
    let status = fusion.ma(&["status"]);
    assert_eq!((&status["closed_sessions"], &status["documents"][0]["sessions"]), (&json!([]), &json!(["bracket"])));
    fusion.ma(&["inspect", "-s", "bracket"]);
}

#[test]
fn a_copy_is_not_taken_for_its_document() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "attach", "bracket"]);
    fake::with(|world| world.open_again(0));
    assert_eq!(sessions(&fusion), [json!(["bracket"]), json!([])]);
    fusion.ma(&["run", "-e", SKETCH, "-s", "bracket"]);
    assert_eq!(counts(), [1, 0]);

    fusion.restart(|_| ());
    let error = fusion.fails(&["run", "-e", SKETCH, "-s", "bracket"]);
    let says = "2 open documents have the session 'bracket': #1 'Untitled', #2 'Untitled'.";
    assert_eq!(text(&error, "message"), says);
    // Without the quotes it is a comment to a shell.
    assert!(text(&error, "hint").contains("session attach bracket --document '#1'"), "{error:#}");
    assert_eq!(counts(), [1, 0]);
    fusion.ma(&["session", "attach", "bracket", "--document", "#2"]);
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!([]), json!(["bracket"])]);
}

#[test]
fn a_session_that_moves_leaves_no_name_behind() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "attach", "plate"]);
    fusion.ma(&["snapshot", "save", "before", "-s", "plate"]);
    fusion.ma(&["snapshot", "restore", "before", "-s", "plate"]);
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!([]), json!(["plate"])]);
    fusion.ma(&["session", "new", "plate"]); // which is how `push` starts
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!([]), json!([]), json!(["plate"])]);
}

/// A copy that is open beside its document, or without it, must not pass for it.
#[test]
fn a_restored_snapshot_has_no_session_but_its_own() {
    let fusion = Fusion::new();
    fusion.ma(&["session", "attach", "bracket"]);
    fusion.ma(&["session", "attach", "alias"]);
    fusion.ma(&["snapshot", "save", "before"]);
    fusion.ma(&["snapshot", "restore", "before", "-s", "try"]);
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!(["alias", "bracket"]), json!(["try"])]);
    fake::with(|world| world.close(1));

    fusion.ma(&["inspect", "-s", "bracket"]);
    fusion.ma(&["snapshot", "restore", "before"]);
    fake::with(|world| world.close(0));
    assert!(text(&fusion.fails(&["run", "-e", SKETCH, "-s", "bracket"]), "message").contains("closed"));
    assert_eq!(counts(), [0]);
    fusion.ma(&["session", "close", "bracket"]);
    fusion.ma(&["snapshot", "restore", "before"]);
    assert_eq!(fusion.fails(&["inspect", "-s", "bracket"])["code"], "NO_DOCUMENT");
    assert_eq!(sessions(&fusion), [json!([]), json!([])]);
}

#[test]
fn a_name_that_stays_on_a_document_is_told() {
    let fusion = Fusion::new();
    assert_eq!(fusion.ma(&["session", "attach", "bracket"])["note"], Json::Null);
    fake::with(|world| world.documents[0].read_only = true);
    let error = fusion.fails(&["session", "close", "bracket"]);
    assert_eq!(error["code"], "FUSION_ERROR");
    assert!(text(&error, "message").contains("still on #1 'Untitled'"), "{error:#}");
    fusion.ma(&["inspect", "-s", "bracket"]); // so it is not half closed
    let moved = fusion.ma(&["session", "new", "bracket"]);
    assert!(text(&moved, "note").contains("still on #1 'Untitled'"), "{moved:#}");
    assert_eq!(sessions(&fusion), [json!([]), json!(["bracket"])]);
    // What is refused changes nothing, also not on the document that would have let go of the name.
    assert_eq!(fusion.fails(&["session", "close", "bracket"])["code"], "FUSION_ERROR");
    assert_eq!(sessions(&fusion), [json!([]), json!(["bracket"])]);
    fusion.restart(|_| ());
    assert_eq!(sessions(&fusion), [json!(["bracket"]), json!(["bracket"])]);
    assert!(text(&fusion.fails(&["inspect", "-s", "bracket"]), "message").contains("2 open documents"));
    fake::with(|world| world.documents[0].read_only = false);
    fusion.ma(&["session", "close", "bracket"]);
    assert_eq!(sessions(&fusion), [json!([]), json!([])]);
}

#[test]
fn a_document_that_takes_no_name_has_its_session_until_a_restart() {
    let fusion = Fusion::new();
    fake::with(|world| world.documents[0].read_only = true);
    let out = fusion.ma(&["session", "attach", "bracket"]);
    assert!(text(&out, "note").contains("until Fusion or the add-in is restarted"), "{out:#}");
    fusion.ma(&["inspect", "-s", "bracket"]);
    assert_eq!(sessions(&fusion), [json!(["bracket"])]);
    fusion.restart(|_| ());
    assert_eq!(fusion.fails(&["inspect", "-s", "bracket"])["code"], "NO_DOCUMENT");
}

#[test]
fn the_person_goes_first() {
    let fusion = Fusion::new();
    fake::with(|world| world.active_command = "Extrude".to_owned());
    let error = fusion.fails(&["run", "-e", SKETCH]);
    assert_eq!((&error["code"], &error["retryable"]), (&json!("USER_BUSY"), &json!(true)));
    assert!(names().is_empty());
    assert_eq!(fusion.ma(&["status"])["user_command"], "Extrude");
    fusion.ma(&["inspect"]); // looking does not disturb
    assert_eq!(fusion.fails(&["session", "attach", "bracket"])["code"], "USER_BUSY"); // it writes the name
    fusion.ma(&["run", "-e", SKETCH, "--force"]);
}

// --- the line ----------------------------------------------------------------------------------

#[test]
fn one_at_a_time_and_never_left_hanging() {
    let fusion = Fusion::new();
    fake::with(|world| world.stuck = true); // a dialog is open
    let mut first = fusion.start(&["run", "-e", SKETCH, "--wait-ms", "4000"]);
    while fake::with(|world| world.queue.is_empty()) && first.try_wait().unwrap().is_none() {
        std::thread::sleep(Duration::from_millis(2)); // it is not in the line yet
    }
    assert_eq!(fusion.fails(&["run", "-e", "1"])["code"], "BUSY");
    let status = fusion.ma(&["status"]);
    assert_eq!((&status["responsive"], &status["busy"]["cmd"]), (&json!(false), &json!("run")));
    assert_eq!(fusion.finish(first)["error"]["code"], "UNRESPONSIVE");
    fake::with(|world| world.stuck = false);
    Python::attach(fake::pump);
    assert!(names().is_empty(), "what was given up on must not run later");
}

#[test]
fn starting_and_stopping() {
    let fusion = Fusion::new();
    assert_eq!(fusion.ma(&["status"])["fusion"], "9.9.9");
    fusion.call("stop");
    assert_eq!(fusion.fails(&["status"])["code"], "NOT_RUNNING");
    assert!(fake::with(|world| world.definitions.is_empty()));
    std::fs::write(HOME.join("config.json"), "{").unwrap();
    fusion.call("run");
    let error = fusion.fails(&["status"]);
    assert!(text(&error, "hint").contains("config.json is not JSON"), "{error:#}");
    assert!(fake::with(|world| world.definitions.is_empty()), "what does not start leaves nothing");
}

/// After an upgrade, a Fusion that was not restarted still has the module from before.
#[test]
fn what_goes_wrong_is_noted_and_not_raised() {
    let fusion = Fusion::new();
    fusion.call("stop");
    fn modules(py: Python<'_>) -> Bound<'_, PyAny> {
        py.import("sys").unwrap().getattr("modules").unwrap()
    }
    let own = Python::attach(|py| {
        let own = modules(py).get_item("_mahito").unwrap().unbind();
        modules(py).set_item("_mahito", PyModule::new(py, "_mahito").unwrap()).unwrap();
        own
    });
    for name in ["run", "stop"] {
        fusion.call(name);
        assert!(fusion.note().is_some_and(|note| note.contains("AttributeError")));
        std::fs::remove_file(HOME.join("addin-error.txt")).unwrap();
    }
    Python::attach(|py| modules(py).set_item("_mahito", own).unwrap());
}

/// The rest runs the module as part of this program. This loads the file, or the one that
/// `MAHITO_MODULE` names: CI has the one that is shipped loaded.
#[test]
fn python_loads_the_module() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    LazyLock::force(&HOME);
    let (built, name) = if cfg!(windows) {
        ("mahito_fusion.dll", "_mahito.pyd")
    } else if cfg!(target_os = "macos") {
        ("libmahito_fusion.dylib", "_mahito.abi3.so")
    } else {
        ("libmahito_fusion.so", "_mahito.abi3.so")
    };
    let module = std::env::var_os("MAHITO_MODULE").map_or_else(
        || {
            let module = BUILT.join(name);
            std::fs::copy(BUILT.join(built), &module).expect("run `cargo build --workspace` first");
            module
        },
        PathBuf::from,
    );
    let version: String = Python::attach(|py| {
        let util = py.import("importlib.util")?;
        let spec = util.call_method1("spec_from_file_location", ("_mahito", &module))?;
        let loaded = util.call_method1("module_from_spec", (&spec,))?;
        spec.getattr("loader")?.call_method1("exec_module", (&loaded,))?;
        loaded.getattr("__version__")?.extract()
    })
    .unwrap_or_else(|e: PyErr| panic!("{e}"));
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

// --- pull ------------------------------------------------------------------------------------------

/// Has the design of `plates.py` open.
fn open_plates(bare: bool) {
    let design = Python::attach(|py| {
        let code = c_str(include_str!("plates.py"));
        let made = PyModule::from_code(py, &code, c"plates.py", c"plates").unwrap();
        made.call_method1("design", (bare,)).unwrap().unbind()
    });
    fake::with(|world| world.design = Some(design));
}

/// Also with a material that has no density, and a body that has no material.
#[test]
fn a_run_that_changes_nothing_says_so() {
    let fusion = Fusion::new();
    open_plates(true);
    let done = fusion.ma(&["run", "-e", "return design.materials.count"]);
    assert_eq!((&done["result"], &done["changed"]), (&json!(5), &json!({})), "{done:#}");
}

#[test]
fn a_pull_reads_the_bodies_of_a_hole_and_tells_what_it_leaves_out() {
    let fusion = Fusion::new();
    open_plates(false);
    let pulled = fusion.builtin("pull");
    assert_eq!(pulled["beyond"], json!([]), "{pulled:#}");
    let hole = &pulled["outline"]["timeline"][1];
    assert_eq!(hole["bodies"], json!([{ "component": "root", "centre": [2, 2, 1.5], "volume": 16 }]), "{hole:#}");
    assert_eq!(
        pulled["notes"],
        json!([
            "two plates: new bodies in it were to be of Gel, which has no density above zero",
            "Gel: nothing is made of this material and it has no density, so it was left out",
            "Revolute 1, Slider 2: their limits or rest positions were left out",
        ])
    );
    let of = |list: &str, key: &str| {
        pulled["outline"][list].as_array().unwrap().iter().map(|m| m[key].clone()).collect::<Json>()
    };
    assert_eq!(of("bodies", "material"), json!(["Aluminum AlSi10Mg", "Stahl", "ABS Plastic", "ABS Plastic"]));
    assert_eq!(of("components", "material"), json!([null, "ABS Plastic"]));
    assert_eq!(of("materials", "name"), json!(["Aluminum AlSi10Mg", "Stahl", "ABS Plastic", "Resin"]));
    assert_eq!(of("materials", "density")[3], "1180.5 kg/m^3");
    let told =
        fusion.ma(&["run", "-e", "const t = design.timeline; return [t.timelineGroups.item(0).isCollapsed, t.count]"]);
    assert_eq!(told["result"], json!([true, 4]), "the group is not closed again");
}
