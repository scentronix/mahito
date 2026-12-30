//! `ma` as it is used: the program itself, on documents in a folder of its own, without Fusion.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value as Json, json};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ma-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Folder(mahito_script::policy::canonical(&path).unwrap())
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ma"));
        command.current_dir(&self.0).env("MAHITO_HOME", self.0.join("home")).stdin(Stdio::null());
        for name in ["MAHITO_DOCUMENT", "MAHITO_SESSION", "MAHITO_HOST"] {
            command.env_remove(name);
        }
        command
    }

    /// Runs `ma` and returns its whole answer.
    fn ask(&self, args: &[&str]) -> Json {
        let out = self.command().args(args).arg("--json").output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text} {}", String::from_utf8_lossy(&out.stderr)))
    }

    fn ma(&self, args: &[&str]) -> Json {
        let mut answer = self.ask(args);
        assert_eq!(answer["ok"], true, "{args:?}: {:#}", answer["error"]);
        answer["result"].take()
    }

    fn fails(&self, args: &[&str]) -> Json {
        let mut answer = self.ask(args);
        assert_eq!(answer["ok"], false, "{args:?} should fail: {answer:#}");
        answer["error"].take()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOX: &str = "const s = root.sketches.add(root.xYConstructionPlane)
s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(ma.params.width ?? 4, 2, 0))
const body = root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 0).bodies.item(0)
return Math.round(body.volume * 1e6) / 1e6";

/// `0` is the join operation, which makes a body when there is none to join.
fn make_box(folder: &Folder) -> Json {
    folder.ma(&["run", "-e", BOX])
}

#[test]
fn a_document_is_made_changed_and_taken_back() {
    let here = Folder::new();
    assert_eq!(here.fails(&["inspect"])["code"], "NO_DOCUMENT");
    assert_eq!(here.ma(&["new", "plate"])["document"], "plate.mahito");
    assert_eq!(here.fails(&["new", "plate"])["code"], "BAD_PARAMS");

    let made = make_box(&here);
    assert_eq!((&made["result"], &made["changed"]["bodies"], &made["step"]), (&json!(8), &json!("+1"), &json!(2)));
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);
    assert!((here.ma(&["measure"])["bodies"][0]["volume"].as_f64().unwrap() - 8.0).abs() < 1e-9);

    // Reading changes nothing, and neither does a probe or a script that fails.
    assert!(here.ma(&["run", "-e", "return root.name"]).get("step").is_none());
    let probed = here.ma(&["run", "--probe", "-e", BOX, "--param", "width=6"]);
    assert_eq!((&probed["result"], &probed["would_change"]["timeline"]), (&json!(12), &json!("+2")));
    let failed = here.fails(&["run", "-e", &format!("{}\nthrow new Error('no')", BOX.replace("return ", ""))]);
    assert_eq!((&failed["message"], &failed["details"]["line"]), (&json!("no"), &json!(5)));
    assert_eq!(here.ma(&["history"])["steps"].as_array().unwrap().len(), 2);

    let undone = here.ma(&["undo"]);
    assert_eq!((&undone["steps"], &undone["changed"]["bodies"]), (&json!(1), &json!("-1")));
    assert_eq!(here.ma(&["undo", "--steps", "5"])["steps"], 0);
    assert_eq!(here.ma(&["redo"])["changed"]["bodies"], "+1");
    let thicker = "root.features.extrudeFeatures.item(0).extentOne.distance.expression = '30 mm'";
    assert_eq!(here.ma(&["run", "-e", thicker])["changed"], json!({ "set": { "d1": "10 mm -> 30 mm" } }));

    // A file somebody broke is reported, and is one step back from whole.
    std::fs::write(here.0.join("plate.mahito"), "{}").unwrap();
    assert_eq!(here.fails(&["inspect"])["code"], "BAD_DOCUMENT");
    here.ma(&["history"]); // which notices it
    std::fs::write(here.0.join("plate.mahito"), "[]").unwrap();
    let undone = here.ma(&["undo"]);
    assert_eq!((&undone["steps"], &undone["issues"][0]["state"]), (&json!(1), &json!("error")), "still broken");
    assert_eq!(here.ma(&["undo"])["issues"], json!([]));
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);

    here.ma(&["new", "parts/lid", "--units", "in"]);
    here.ma(&["new", "lid"]);
    assert_eq!(here.fails(&["inspect"])["code"], "NO_DOCUMENT", "there are two now");
    let units = here.ma(&["inspect", "-d", "parts/lid"])["summary"]["display_units"].take();
    assert_eq!(units, "in");
    let status = here.ma(&["status"]);
    assert_eq!(
        (&status["documents"], &status["fusion"]["running"]),
        (&json!(["lid.mahito", "plate.mahito"]), &json!(false))
    );
}

#[test]
fn one_thing_is_shown_alone() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    // Two parts, one of them used twice, and each with a body of the same name.
    let script = "const at = (x) => { const m = adsk.core.Matrix3D.create(); m.translation = adsk.core.Vector3D.create(x, 0, 0); return m }
        const make = (name, x, size) => { const o = root.occurrences.addNewComponent(at(x)), c = o.component; c.name = name
          const s = c.sketches.add(c.xYConstructionPlane)
          s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(size, 2, 0))
          c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3); return o }
        make('base', 0, 4)
        const lid = make('lid', 9, 1); root.occurrences.addExistingComponent(lid.component, at(20))";
    here.ma(&["run", "-e", script]);
    let picture = |more: &[&str]| {
        let out = here.ma(&[&["preview", "--width", "200", "--height", "150"], more].concat());
        std::fs::read(out["path"].as_str().unwrap()).unwrap()
    };
    let (all, base, lid) = (picture(&[]), picture(&["--component", "base"]), picture(&["--component", "lid"]));
    assert!(all != base && base != lid && all != lid);
    assert!(picture(&["--component", "lid", "--body", "Body1"]) == lid);
    assert!(picture(&["--component", "part"]) == all);
    assert!(here.0.join(".mahito/previews/part-lid-body-Body1-iso.png").is_file());
    for (wrong, hint) in [
        (&["--component", "nose"][..], "There are: part, base, lid."),
        (&["--component", "lid", "--body", "nose"], "There are: Body1."),
        (&["--body", "Body1"], "Name one of these as the component: base, lid."),
    ] {
        let error = here.fails(&[&["preview"], wrong].concat());
        assert_eq!((&error["code"], &error["hint"]), (&json!("BAD_PARAMS"), &json!(hint)), "{wrong:?}");
    }

    // All bodies of one name in a component are shown, not only the first.
    let more = "const c = root.occurrences.item(1).component, s = c.sketches.add(c.xYConstructionPlane)
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(3, 0, 0), point(5, 2, 0))
        const b = c.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 3).bodies.item(0); b.name = 'Body1'";
    here.ma(&["run", "-e", more]);
    let both = picture(&["--component", "lid", "--body", "Body1"]);
    assert!(both != lid && both == picture(&["--component", "lid"]));

    // Components of one name cannot be told apart by it.
    here.ma(&["run", "-e", "root.occurrences.item(0).component.name = 'lid'"]);
    let error = here.fails(&["preview", "--component", "lid"]);
    assert_eq!(error["message"], "There are 2 components named 'lid': lid:1, lid:1.");
    assert!(error["hint"].as_str().unwrap().contains("give one another name first"), "{error}");
    let error = here.fails(&["preview", "--body", "Body1"]);
    assert_eq!(error["message"], "There is a body named 'Body1' in each of: lid, lid.");
    assert!(error["hint"].as_str().unwrap().starts_with("Nothing else tells"), "{error}");

    here.ma(&["new", "none"]);
    assert_eq!(here.fails(&["preview", "-d", "none", "--body", "nose"])["hint"], "There are none.");
}

#[test]
fn files_are_written_inside_the_project() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    let starts = |path: &str, with: &[u8]| {
        assert!(std::fs::read(here.0.join(path)).unwrap().starts_with(with), "{path}");
    };
    assert_eq!(here.ma(&["export", "out/part.stp"])["format"], "step");
    starts("out/part.stp", b"ISO-10303-21");
    here.ma(&["export", "part", "--format", "3mf"]);
    starts("part.3mf", b"PK");
    here.ma(&["export", "part.stl"]);
    here.ma(&["preview", "--view", "top", "--width", "64", "--height", "48"]);
    starts(".mahito/previews/part-top.png", b"\x89PNG");
    let picture = here.ma(&["run", "-e", "return 1", "--preview"])["preview"]["path"].take();
    assert!(Path::new(picture.as_str().unwrap()).is_file());

    assert_eq!(here.ma(&["run", "-e", "return 1", "--preview", "--view", "all"])["preview"]["view"], "all");
    assert!(here.0.join(".mahito/previews/part-all.png").is_file());

    for (out, code) in [("../part.step", "OUTSIDE_PROJECT"), ("part.f3d", "NEEDS_FUSION"), ("part.xyz", "BAD_PARAMS")] {
        assert_eq!(here.fails(&["export", out])["code"], code, "{out}");
    }
    let script = "design.exportManager.execute(design.exportManager.createSTEPExportOptions('/tmp/x.step', root))";
    assert_eq!(here.fails(&["run", "-e", script])["code"], "OUTSIDE_PROJECT");
    let elsewhere = Folder::new();
    let out = elsewhere.0.join("part.step");
    here.ma(&["export", out.to_str().unwrap(), "--allow", "fs"]);
    assert!(out.is_file());
}

#[test]
fn mistakes_are_explained() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    for (script, code, says) in [
        ("return root.bodys", "NO_MEMBER", "bRepBodies"),
        ("return root.features.loftFeatures", "NO_MEMBER", "ma fusion run"),
        ("return (1", "SYNTAX_ERROR", "ends before"),
        ("root.sketches.add('XY')", "TYPE_ERROR", "planarEntity"),
        ("for (;;) {}", "LIMIT", ""),
    ] {
        let failed = here.fails(&["run", "-e", script, "--timeout-ms", "300"]);
        assert_eq!(failed["code"], code, "{failed:#}");
        assert!(failed.to_string().contains(says), "{failed:#}");
    }
    assert!(
        here.ma(&["describe", "extrudefeatures"])["methods"].to_string().contains("createInput(profile, operation)")
    );
    let listed = here.ma(&["describe", "adsk.fusion.FeatureOperations"]).to_string();
    assert!(listed.contains("CutFeatureOperation"), "{listed}");
    assert!(here.ma(&["describe", "adsk.core.Point3D.create"])["signature"].as_str().unwrap().starts_with("create(x"));
    assert_eq!(here.fails(&["push"])["code"], "NOT_RUNNING");
    let mistyped = here.fails(&["measure", "plate"]);
    assert_eq!(
        (&mistyped["code"], &mistyped["message"]),
        (&json!("BAD_PARAMS"), &json!("unexpected argument 'plate' found"))
    );
    let shown = here.command().args(["run", "-e", "return nope"]).output().unwrap();
    assert_eq!(shown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&shown.stderr).starts_with("error[SCRIPT_ERROR]: "));
}

/// A change goes through even if a feature loses what it stands on. That is told every time after,
/// and such a document is not pushed.
#[test]
fn a_feature_that_lost_its_ground_is_an_issue() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    make_box(&here);
    here.ma(&[
        "run",
        "-e",
        "const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(point(1, 0.5, 0), 0.2)
        const X = root.features.extrudeFeatures
        X.addSimple(s.profiles.item(0), value('10 mm'), adsk.fusion.FeatureOperations.CutFeatureOperation).name = 'Hole'
        const rim = root.bRepBodies.item(0).edges.toArray().filter((e) => e.geometry.curveType === adsk.core.Curve3DTypes.Circle3DCurveType)
        const input = root.features.chamferFeatures.createInput2()
        input.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(rim), value('0.5 mm'), true)
        root.features.chamferFeatures.add(input)",
    ]);
    let changed = here.ma(&["run", "-e", "root.features.itemByName('Hole').isSuppressed = true"]);
    assert_eq!((&changed["issues"][0]["name"], &changed["issues"][0]["state"]), (&json!("Chamfer1"), &json!("error")));
    assert_eq!(here.ma(&["inspect", "issues"])["issues"]["count"], 1);
    for args in [&["export", "part.step"][..], &["measure"], &["preview"]] {
        assert_eq!(here.ma(args)["issues"], changed["issues"], "{args:?}");
    }
    assert!(here.0.join("part.step").is_file());
    assert_eq!(here.ma(&["undo"])["issues"], json!([]));
    assert_eq!(here.ma(&["redo"])["issues"], changed["issues"]);
    assert_eq!(here.fails(&["push"])["code"], "MODEL_ERROR");
    // With nothing left to write, it still says why.
    here.ma(&["run", "-e", "root.features.extrudeFeatures.item(0).isSuppressed = true"]);
    let nothing = here.fails(&["export", "none.step"]);
    assert_eq!(nothing["code"], "MODEL_ERROR");
    assert!(nothing["hint"].as_str().is_some_and(|says| says.contains("Chamfer1: ")), "{nothing:#}");
    here.ma(&["undo"]);
    let mended = here.ma(&["run", "-e", "root.features.itemByName('Hole').isSuppressed = false"]);
    assert_eq!(mended["issues"], json!([]));
}

/// The guide's recipes, one after another, as somebody following them would.
#[test]
fn the_recipes_work() {
    let here = Folder::new();
    here.ma(&["new", "plate"]);
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/guide/recipes.md")).unwrap();
    let scripts: Vec<&str> = page.split("```js\n").skip(1).map(|part| part.split("```").next().unwrap()).collect();
    let answers: Vec<Json> = scripts.iter().map(|script| here.ma(&["run", "-e", script])).collect();
    assert!(answers.iter().all(|a| a["issues"] == json!([])));
    let results: Vec<&Json> = answers.iter().map(|a| &a["result"]).collect();
    assert_eq!(results[0], &json!({ "constrained": true, "profiles": 1 }));
    assert!((results[1]["volume"].as_f64().unwrap() - 6.0).abs() < 1e-9);
    assert_eq!(results[2]["faces"], 7);
    assert_eq!(results[3]["faces"], 7 + 4 * 3);
    assert_eq!(results[4]["edges"], 4);
    assert!((results[5]["width_mm"].as_f64().unwrap() - 60.0).abs() < 1e-9);
    assert_eq!(results[6]["arm_z"], json!([1, 2]));
    assert_eq!(results[7]["faces"], 5);
}

/// `ma install` gives this manifest to Fusion, so a release has to raise the version in it too.
#[test]
fn the_add_in_has_the_version_of_ma() {
    let manifest: Json = serde_json::from_str(include_str!("../../../addin/Mahito/Mahito.manifest")).unwrap();
    assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
}

/// What the readme shows, with the numbers it gives.
#[test]
fn the_readme_tells_the_truth() {
    let here = Folder::new();
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = std::fs::read_to_string(top.join("README.md")).unwrap();
    here.ma(&["new", "bearing-block"]);
    let made = here.ma(&["run", top.join("examples/bearing-block.js").to_str().unwrap()]);
    for number in [&made["result"]["faces"], &made["changed"]["parameters"], &made["changed"]["timeline"]] {
        assert!(readme.contains(&number.to_string()), "{made:#}");
    }
    assert!((made["result"]["volume"].as_f64().unwrap() - 93.716_330_6).abs() < 1e-6 && readme.contains("93.7163306"));
    here.ma(&["new", "plate"]);
    let script = readme.split("```js\n").nth(1).unwrap().split("```").next().unwrap();
    let volume = here.ma(&["run", "-e", script, "-d", "plate"])["result"].as_f64().unwrap();
    assert!((volume - 19.2).abs() < 1e-9);
}

#[test]
fn a_server_answers_over_standard_input() {
    let here = Folder::new();
    here.ma(&["new", "part"]);
    let tool = |id: u32, name: &str, arguments: Json| json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } });
    let messages = [
        tool(1, "guide", json!({})),
        tool(2, "run", json!({ "code": BOX, "preview": true })),
        tool(3, "call", json!({ "command": "inspect", "params": { "what": "bodies" } })),
        tool(4, "run", json!({ "code": "throw new Error('no')" })),
        tool(5, "call", json!({ "command": "undo" })),
    ];
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    server.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = server.wait_with_output().unwrap().stdout;
    let answers: Vec<Json> =
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let text = |i: usize| answers[i]["result"]["content"][0]["text"].as_str().unwrap().to_owned();
    assert_eq!(answers.len(), 5);
    assert!(text(0).starts_with("# Mahito"));
    assert!(text(1).contains("\"result\": 8"));
    let picture = &answers[1]["result"]["content"][1];
    assert_eq!(picture["mimeType"], "image/png");
    assert!(picture["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    assert!(text(2).contains("\"volume_cm3\": 8"));
    assert_eq!(answers[3]["result"]["isError"], true);
    assert!(text(4).contains("\"bodies\": \"-1\""));
}

/// From the command line and over MCP, a script's imports are taken from the project folder.
#[test]
fn a_script_imports_files_of_the_project() {
    let here = Folder::new();
    here.ma(&["new", "plate"]);
    std::fs::create_dir(here.0.join("parts")).unwrap();
    let shared = "import { d } from './size.js'\nexport const plate = () => {\n  const s = root.sketches.add(root.xYConstructionPlane)\n  \
                  s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(d, 2, 0))\n  \
                  return root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), 0).bodies.item(0)\n}\n\
                  export const typo = () => root.bRepBodys";
    std::fs::write(here.0.join("parts/shared.js"), shared).unwrap();
    std::fs::write(here.0.join("parts/size.js"), "export const d = mm(40)").unwrap();
    let script = "import { plate } from './parts/shared.js'\nreturn Math.round(plate().volume)";
    std::fs::write(here.0.join("parts/plate.js"), script).unwrap();
    assert_eq!(here.ma(&["run", "parts/plate.js"])["result"], 8);

    // An error of the API's in an imported file is at its line there, and changes nothing.
    let error = here.fails(&["run", "-e", "const m = await import('./parts/shared.js')\nm.plate()\nm.typo()"]);
    assert_eq!((&error["code"], &error["details"]["file"]), (&json!("NO_MEMBER"), &json!("parts/shared.js")));
    assert_eq!(error["details"]["line"], 7);
    assert_eq!(here.ma(&["inspect", "bodies"])["bodies"]["count"], 1);
    assert_eq!(here.fails(&["run", "--allow", "fs", "-e", "await import('../x.js')"])["code"], "OUTSIDE_PROJECT");

    let call = json!({ "name": "run", "arguments": { "code": script, "probe": true } });
    let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call });
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    server.stdin.take().unwrap().write_all(format!("{ask}\n").as_bytes()).unwrap();
    let out = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("\\\"result\\\": 8"), "{out}");
}

/// Over MCP a document that is a link to one outside the project is refused, named in full, by its
/// first name, or not at all.
#[cfg(unix)]
#[test]
fn a_server_stays_inside_the_project() {
    let (here, there) = (Folder::new(), Folder::new());
    there.ma(&["new", "secret"]);
    std::os::unix::fs::symlink(there.0.join("secret.mahito"), here.0.join("link.mahito")).unwrap();
    let ask = |document: Json| json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "run", "arguments": { "code": BOX, "document": document } } });
    let mut server = here.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let input: String = [json!("link.mahito"), json!("link"), Json::Null].map(|d| format!("{}\n", ask(d))).concat();
    server.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!((out.lines().count(), out.matches("OUTSIDE_PROJECT").count()), (3, 3), "{out}");
    assert_eq!(there.ma(&["history"])["steps"].as_array().unwrap().len(), 1);
}
