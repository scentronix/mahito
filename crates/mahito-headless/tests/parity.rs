//! The same scripts, run on Mahito's own modeller and once on Fusion, have to come to the same
//! shapes. What Fusion made of them is kept in `parity/golden`.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use mahito_headless::Headless;
use mahito_model::units::Units;
use mahito_model::{Document, Model};
use mahito_script::{Host, Job, Options, builtins, execute};
use serde_json::{Value, json};

/// Fusion measures a body with a free-form edge only this well: the area of `cross_hole` is
/// 35.2082059 by integration, which is what Mahito finds, and 35.2007383 by Fusion.
const FREE_FORM: f64 = 3e-4;

fn compare(path: &str, got: &Value, want: &Value, near: f64, out: &mut String) {
    match (got, want) {
        (Value::Object(a), Value::Object(b)) => {
            // A cone's tip is an edge with no curve in Fusion, and a vertex.
            let tip = !want["edges"]["None"].is_null();
            let known = |v: &serde_json::Map<String, Value>| {
                v.keys().filter(|k| *k != "None" && !(tip && *k == "vertices")).cloned().collect::<Vec<_>>()
            };
            let (mut p, mut q) = (known(a), known(b));
            p.sort();
            q.sort();
            if p != q {
                let _ = writeln!(out, "{path}: has {p:?}, wanted {q:?}");
            }
            for key in q {
                if let (Some(x), Some(y)) = (a.get(&key), b.get(&key)) {
                    compare(&format!("{path}.{key}"), x, y, near, out);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                compare(&format!("{path}[{i}]"), x, y, near, out);
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            let (x, y) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            if (x - y).abs() > near * y.abs().max(1.0) || x.is_nan() {
                let _ = writeln!(out, "{path}: {x}, wanted {y}");
            }
        }
        _ if got == want => {}
        _ => {
            let _ = writeln!(out, "{path}: {got}, wanted {want}");
        }
    }
}

/// Runs every case and hands its name, model and report to `check`, which answers what is wrong.
fn every_case(check: impl Fn(&str, &Headless, &Value) -> String + Sync) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity");
    let shared = std::fs::read_to_string(folder.join("lib.js")).expect("parity/lib.js");
    let mut cases: Vec<_> = std::fs::read_dir(folder.join("cases"))
        .expect("parity/cases")
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "js"))
        .collect();
    assert!(cases.len() >= 40, "only {} cases", cases.len());
    // One of everything there is, in one document.
    cases.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity/everything.js"));
    cases.sort();
    let run = |case: &Path| -> String {
        let name = case.file_stem().and_then(|n| n.to_str()).expect("a case has a name");
        let script = std::fs::read_to_string(case).expect("a case reads");
        let script = if name == "everything" { script } else { format!("{shared}\n{script}") };
        let model = Model::new(Document::new(name, Units::Millimetres)).expect("an empty document evaluates");
        let headless = Arc::new(Headless::new(model, false));
        let host: Arc<dyn Host> = headless.clone();
        let options = Options { project: Some(std::env::temp_dir()), ..Options::default() };
        let report = execute(&host, Job::Script(&script), &options);
        if report["ok"] != true {
            format!("{name}: {}\n", report["error"])
        } else {
            check(name, &headless, &report["result"])
        }
    };
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let running: Vec<_> = cases.iter().map(|case| scope.spawn(|| run(case))).collect();
        running
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|_| "a case panicked\n".into()))
            .filter(|w| !w.is_empty())
            .collect()
    });
    assert!(wrong.is_empty(), "{} of {} cases differ:\n{}", wrong.len(), cases.len(), wrong.concat());
}

#[test]
fn shapes_agree_with_fusions() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity/golden");
    every_case(|name, _, result| {
        let golden = std::fs::read_to_string(golden.join(format!("{name}.json"))).unwrap_or_default();
        let golden: Value = serde_json::from_str(&golden).unwrap_or_default();
        let free = golden.to_string().contains("NurbsCurve3D");
        let mut wrong = String::new();
        compare(name, result, &golden, if free { FREE_FORM } else { 1e-6 }, &mut wrong);
        wrong
    });
}

/// An outline tells everything by where it is and nothing by name, and still means the same.
#[test]
fn documents_come_back_from_their_outlines() {
    every_case(|name, host, _| {
        let model = host.model();
        match Model::from_outline(&model.outline()) {
            Err(e) => format!("{name}: {e}\n"),
            Ok((_, notes)) if !notes.is_empty() => format!("{name}: {notes:?}\n"),
            Ok((back, _)) => first_difference(name, &model.doc.to_json(), &back.doc.to_json()),
        }
    });
}

fn first_difference(name: &str, was: &str, is: &str) -> String {
    let differs = was.lines().zip(is.lines()).enumerate().find(|(_, (a, b))| a != b);
    differs.map_or(String::new(), |(i, (a, b))| format!("{name}: line {}: {} became {}\n", i + 1, a.trim(), b.trim()))
}

/// `ma push` runs the same script in Fusion. Here it rebuilds each document in an empty one of
/// Mahito's own, which then has to come to the same bodies, parameters and timeline.
#[test]
fn documents_can_be_rebuilt_feature_by_feature() {
    every_case(|name, host, _| {
        let (report, there) = pushed(&host.model());
        if report["ok"] != true || report["result"]["notes"] != json!([]) {
            return format!("{name}: {} {}\n", report["error"], report["result"]["notes"]);
        }
        let mut wrong = String::new();
        compare(name, &facts(there), &facts(Headless::new(host.model(), false)), 1e-9, &mut wrong);
        wrong
    });
}

/// Rebuilds a document in an empty one. Returns what the script says, and what came of it.
fn pushed(model: &Model) -> (Value, Headless) {
    let empty = Model::new(Document::new(&model.doc.name, Units::Millimetres)).expect("an empty document evaluates");
    let headless = Arc::new(Headless::new(empty, false));
    let host: Arc<dyn Host> = headless.clone();
    let push = builtins::find("push").expect("push is a built-in script");
    let options = Options { params: json!({ "outline": model.outline() }), ..Options::default() };
    let report = execute(&host, Job::Builtin(push), &options);
    (report, Headless::new(headless.model(), false))
}

fn build(script: &str) -> Model {
    let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
    let headless = Arc::new(Headless::new(empty, false));
    let host: Arc<dyn Host> = headless.clone();
    let shared = include_str!("../../../parity/lib.js");
    let report = execute(&host, Job::Script(&format!("{shared}\n{script}")), &Options::default());
    assert!(report["ok"] == true, "{}", report["error"]);
    headless.model()
}

/// A profile that is several by the time it is pushed goes there as all of them.
#[test]
fn a_divided_profile_is_pushed_whole() {
    let divided = format!(
        "{}\nw.expression = '28 mm'",
        include_str!("../../../parity/cases/profile_divided.js").replace("return seen", "")
    );
    let model = build(&divided);
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let mut wrong = String::new();
    compare("divided", &facts(there), &facts(Headless::new(model.clone(), false)), 1e-9, &mut wrong);
    // Read back it is made of the pieces, which are the circle again once the edge is past it.
    let (back, _) = Model::from_outline(&model.outline()).expect("the outline reads");
    for width in ["28 mm", "40 mm", "31 mm"] {
        let at = |model: &Model| {
            let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
            let script = format!("design.userParameters.itemByName('w').expression = '{width}'; return ma.measure()");
            execute(&host, Job::Script(&script), &Options::default())["result"].take()
        };
        compare(width, &at(&back), &at(&model), 1e-9, &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// A sketch may have the name of the extrusion made from it, if that has it first. So may a joint.
#[test]
fn names_arrive_as_they_are() {
    let names = |model: &Model| model.doc.timeline.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    let mut model = build(
        r#"
        const one = box(0, 0, 1, 1, "5 mm"), two = box(2, 0, 3, 1, "5 mm"), [s, t] = root.sketches.toArray()
        one.name = "x"; s.name = "x"; two.name = "Sketch1"; t.name = "Extrude1"
        const [a, b] = [1, 2].map((i) => {
          const o = root.occurrences.addNewComponent(adsk.core.Matrix3D.create()), c = o.component, s = c.sketches.add(c.xYConstructionPlane)
          rect(s, 0, 0, i, 1); c.features.extrudeFeatures.addSimple(prof(s), value("5 mm"), NEW)
          return F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", true), null, F.JointKeyPointTypes.CenterKeyPoint)
        })
        const input = root.joints.createInput(b, a); input.setAsRigidJointMotion()
        const joint = root.joints.add(input); box(4, 0, 5, 1, "5 mm").name = "hinge"; joint.name = "hinge""#,
    );
    let parts = ["", "Sketch3", "Extrude3", "", "Sketch4", "Extrude4", "hinge", "Sketch5", "hinge"];
    let wanted = [&["x", "x", "Extrude1", "Sketch1"][..], &parts[..]].concat();
    assert_eq!(names(&model), wanted);
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    assert_eq!(names(&there.model()), wanted);

    // As a document from before names were numbered can have it.
    model.doc.feature_mut("f4").expect("the second extrusion").name = "x".into();
    let old = Model::new(Document::from_json(&model.doc.to_json()).expect("it reads")).expect("it evaluates");
    assert_eq!(names(&old), [&["x", "x", "Extrude1", "x"][..], &parts[..]].concat());
    let (report, there) = pushed(&old);
    assert_eq!(report["error"], json!(null));
    assert_eq!(names(&there.model()), [&["x", "x", "Extrude1", "x (1)"][..], &parts[..]].concat());
    assert_eq!(report["result"]["notes"].as_array().map(Vec::len), Some(1), "{report}");
}

/// `ma pull` runs the same script in Fusion. The document it reads back has to come to the same.
#[test]
fn documents_can_be_read_back_feature_by_feature() {
    every_case(|name, host, _| {
        let model = host.model();
        let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
        let pull = builtins::find("pull").expect("pull is a built-in script");
        let report = execute(&host, Job::Builtin(pull), &Options::default());
        let (notes, beyond) = (&report["result"]["notes"], &report["result"]["beyond"]);
        if report["ok"] != true || *notes != json!([]) || *beyond != json!([]) {
            return format!("{name}: {} {notes} {beyond}\n", report["error"]);
        }
        match Model::from_outline(&report["result"]["outline"]) {
            Err(e) => format!("{name}: {e}\n"),
            Ok((_, notes)) if !notes.is_empty() => format!("{name}: {notes:?}\n"),
            Ok((back, _)) => {
                let mut wrong = String::new();
                compare(
                    name,
                    &facts(Headless::new(back, false)),
                    &facts(Headless::new(model, false)),
                    1e-9,
                    &mut wrong,
                );
                wrong
            }
        }
    });
}

/// A design that is read back from a file, or taken over from the session that made it, is the one its
/// text works out to: not nearly, but to the last bit. Also after it was changed.
#[test]
fn kept_designs_are_the_same() {
    every_case(|name, host, _| {
        let mut wrong = String::new();
        // Which steps have their bodies can differ, so all of them get them.
        let bytes_of = |model: &Model| {
            // It tells of the bodies after every feature.
            let _ = model.outline();
            model.packed()
        };
        let mut check = |what: &str, live: &Model| {
            let text = live.doc.to_json();
            let whole = Document::from_json(&text).map_err(|e| e.to_string());
            let fresh = whole.and_then(|doc| Model::new(doc).map_err(|e| e.to_string())).expect("it works out");
            let bytes = fresh.packed().expect("nothing was changed");
            let again = live.afresh().expect("it works out");
            if bytes_of(&again).as_ref() != Some(&bytes) {
                let _ = writeln!(wrong, "{name}, {what}: taken over it is another one");
            }
            let back = Model::unpacked(&text, &bytes).expect("it reads");
            if bytes_of(&back).as_ref() != Some(&bytes) || back.outline() != fresh.outline() {
                let _ = writeln!(wrong, "{name}, {what}: read back it is another one");
            }
            if facts(Headless::new(back.clone(), false)) != facts(Headless::new(fresh, false)) {
                let _ = writeln!(wrong, "{name}, {what}: read back it measures otherwise");
            }
            back
        };
        let back = check("as made", &host.model());
        let change = |at: &str| {
            format!(
                "const all = design.allParameters.toArray(), p = all[{at}]; p.expression = `(${{p.expression}}) * 1.01`"
            )
        };
        let changes = [
            "root.sketches.toArray().forEach((s) => { s.name += ' two' }); root.bRepBodies.toArray().forEach((b) => { b.name = 'x' })".into(),
            // Early, in the middle and late: what is before it has to come back.
            change("0"),
            change("Math.floor(all.length / 2)"),
            change("all.length - 1"),
            "const s = root.sketches.add(root.xYConstructionPlane); s.sketchCurves.sketchCircles.addByCenterRadius(point(50.1, 0.2, 0), 0.7)
            root.features.extrudeFeatures.addSimple(s.profiles.item(0), value('30 mm'), adsk.fusion.FeatureOperations.JoinFeatureOperation)".into(),
        ];
        for script in changes {
            let headless = Arc::new(Headless::new(back.clone(), false));
            let host: Arc<dyn Host> = headless.clone();
            // A case may not allow it, and is as it was then.
            let done = execute(&host, Job::Script(&script), &Options::default());
            assert!(done["ok"] == true || script.contains("1.01"), "{name}: {}", done["error"]);
            check(&script, &headless.model());
        }
        wrong
    });
}

/// What has to be the same in two documents that mean the same.
fn facts(headless: Headless) -> Value {
    let host: Arc<dyn Host> = Arc::new(headless);
    let script = "return { bodies: ma.measure(), rest: ma.inspect('parameters,timeline,threads') }";
    execute(&host, Job::Script(script), &Options::default())["result"].take()
}

/// The axis of a face may point the other way in the other program, whose high end is then the low one.
/// And a thread Mahito does not have is told as something it does not have.
#[test]
fn a_thread_keeps_its_end_and_an_unknown_one_is_told() {
    let mut outline = build(
        r#"const shafts = [0, 3].map((x) => rod(x, 0, 0.5, "30 mm").sideFaces.item(0))
        thread(shafts, screw("M10x1.5", "6g", false), "10 mm", "2 mm")"#,
    )
    .outline();
    let last = outline["timeline"].as_array().map_or(0, Vec::len) - 1;
    let end = |outline: &Value| {
        let (back, notes) = Model::from_outline(outline).expect("the outline reads");
        (back.outline()["timeline"][last]["end"].clone(), notes.len())
    };
    assert_eq!(end(&outline), (json!("high"), 0));
    outline["timeline"][last]["axes"] = json!([[0, 0, -1], [0, 0, -1]]);
    assert_eq!(end(&outline), (json!("low"), 0));
    outline["timeline"][last]["axes"] = json!([[0, 0, -1], [0, 0, 1]]);
    assert_eq!(end(&outline), (json!("low"), 1));

    assert_eq!(mahito_model::exchange::beyond(&outline), [""; 0]);
    outline["timeline"][last]["thread"]["designation"] = json!("M10x1.12");
    let beyond = mahito_model::exchange::beyond(&outline);
    assert!(beyond.len() == 1 && beyond[0].starts_with("Thread1: Mahito has no thread 'M10x1.12'"), "{beyond:?}");
}
