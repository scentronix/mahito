//! The same scripts, run on Mahito's own modeller and once on Fusion, have to come to the same
//! shapes. What Fusion made of them is kept in `parity/golden`.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use mahito_headless::Headless;
use mahito_model::doc::{Extrude, Feature, Motion, Operation, Sweep, Way, What};
use mahito_model::units::Units;
use mahito_model::{Document, Model};
use mahito_script::{Host, Job, Options, builtins, execute};
use serde_json::{Value, json};

/// Fusion measures a body with a free-form edge only this well, also at its best: the area of `cross_hole`
/// is 35.2082059 by integration, which is what Mahito finds, and 35.2083277 by Fusion.
const FREE_FORM: f64 = 3e-5;

fn compare(path: &str, got: &Value, want: &Value, near: f64, out: &mut String) {
    match (got, want) {
        (Value::Object(a), Value::Object(b)) => {
            let near = if want["edges"]["NurbsCurve3D"].is_null() { near } else { FREE_FORM };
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

/// Has each body that `measure` tells of say in which call it did, for `in_order`.
const IN_STEPS: &str = r#"
let _step = 0
const measure = () => { _step += 1; const step = _step; return measured().map((body) => ({ ...body, step })) }
"#;

/// `measure` sorts bodies by volume. Of several with the same volume the last bit would decide, so those are
/// taken in the order in which they lie nearest to the ones wanted. All others stay where they are, and so does
/// a body of another call, or a case could mix up its steps.
fn in_order(got: &Value, want: &Value) -> Value {
    let (Value::Array(got), Value::Array(want)) = (got, want) else { return got.clone() };
    let mut list = got.clone();
    let same = |a: &Value, b: &Value| match (a["volume"].as_f64(), b["volume"].as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => false,
    };
    let apart = |a: &Value, b: &Value| -> f64 {
        let at = |b: &Value, i: usize| b["centre"][i].as_f64().unwrap_or(0.0);
        (0..3).map(|i| (at(a, i) - at(b, i)).powi(2)).sum::<f64>().sqrt()
    };
    for i in 0..if list.len() == want.len() { want.len() } else { 0 } {
        let here = apart(&list[i], &want[i]);
        let together = |k: usize| !list[i]["step"].is_null() && list[k]["step"] == list[i]["step"];
        let run =
            (i + 1..want.len()).take_while(|k| together(*k) && same(&want[*k], &want[i]) && same(&list[*k], &list[i]));
        let nearest = run.min_by(|a, b| apart(&list[*a], &want[i]).total_cmp(&apart(&list[*b], &want[i])));
        if let Some(k) = nearest.filter(|k| apart(&list[*k], &want[i]) < here - 1e-6) {
            list.swap(i, k);
        }
    }
    Value::Array(list)
}

/// A result as the case gives it in Fusion.
fn without_steps(value: &mut Value) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(without_steps),
        Value::Object(map) => {
            map.remove("step");
            map.values_mut().for_each(without_steps);
        }
        _ => {}
    }
}

#[test]
fn only_bodies_of_the_same_volume_change_places() {
    let body = |volume: f64, x: f64, step: u32| json!({ "volume": volume, "centre": [x, 0, 0], "step": step });
    let (one, other) = (body(2.0, 1.0, 1), body(2.0 + 1e-12, 3.0, 1));
    let want = json!([body(5.0, 5.0, 1), one, other, body(1.0, 7.0, 1), body(1.0, 8.0, 2)]);
    let swapped = |i: usize, j: usize| {
        let mut list = want.clone();
        list.as_array_mut().unwrap().swap(i, j);
        list
    };
    assert_eq!(in_order(&swapped(1, 2), &want), want);
    // Of another volume, and in another step.
    for (i, j) in [(0, 1), (0, 3), (2, 3)] {
        assert_eq!(in_order(&swapped(i, j), &want), swapped(i, j), "{i} and {j}");
    }
    let steps = json!([body(1.0, 8.0, 1), body(1.0, 7.0, 2)]);
    assert_eq!(in_order(&steps, &json!([body(1.0, 7.0, 1), body(1.0, 8.0, 2)])), steps);
}

/// Leave to run a case. There are as many as there are cores, for all the tests here together: a script has two
/// minutes, however many others it shares them with.
struct Turn;

static TAKEN: Mutex<usize> = Mutex::new(0);
static GIVEN_BACK: Condvar = Condvar::new();

impl Turn {
    fn wait() -> Turn {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
        *GIVEN_BACK.wait_while(taken, |taken| *taken >= cores).unwrap_or_else(PoisonError::into_inner) += 1;
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *TAKEN.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        GIVEN_BACK.notify_one();
    }
}

/// Runs every case and hands its name, model and report to `check`, which answers what is wrong.
fn every_case(check: impl Fn(&str, &Headless, &Value) -> String + Sync) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity");
    let shared = std::fs::read_to_string(folder.join("lib.js")).expect("parity/lib.js");
    assert_eq!(shared.matches("const measure = ").count(), 1);
    let shared = shared.replace("const measure = ", "const measured = ") + IN_STEPS;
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
        let options = Options { project: Some(folder.join("files")), ..Options::default() };
        let report = execute(&host, Job::Script(&script), &options);
        if report["ok"] != true {
            format!("{name}: {}\n", report["error"])
        } else {
            check(name, &headless, &report["result"])
        }
    };
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let in_turn = |case| {
            let _turn = Turn::wait();
            run(case)
        };
        let running: Vec<_> = cases.iter().map(|case| scope.spawn(move || in_turn(case))).collect();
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
        let mut wrong = String::new();
        let mut result = in_order(result, &golden);
        without_steps(&mut result);
        compare(name, &result, &golden, 1e-6, &mut wrong);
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
        // It has splines that are fixed, which a script can draw in Fusion only.
        if name == "svg_imported" {
            return String::new();
        }
        let model = host.model();
        assert_eq!(model.adrift(&model.outline()), Vec::<&str>::new(), "{name}");
        let (report, there) = pushed(&model);
        // What a push has to say of that one is in `a_push_tells_which_splines_run_otherwise`.
        let mut notes = if name == "splines_drawn" { json!([]) } else { report["result"]["notes"].clone() };
        // Its last chain was driven again once it was pinned, so it starts elsewhere.
        if name == "joints_pinned" {
            let first = notes.as_array_mut().filter(|notes| !notes.is_empty()).map(|notes| notes.remove(0));
            assert!(first.is_some_and(|note| note.as_str().unwrap().starts_with("Component17:1: put where it is now")));
        }
        if report["ok"] != true || notes != json!([]) {
            return format!("{name}: {} {}\n", report["error"], report["result"]["notes"]);
        }
        let mut wrong = String::new();
        compare(name, &facts(there), &facts(Headless::new(host.model(), false)), 1e-9, &mut wrong);
        wrong
    });
}

/// Two components that go by one rule, which goes by a parameter, and a slot that was made while a sheet was flat.
#[test]
fn sheet_metal_is_pushed_and_pulled_with_its_rules_and_folds() {
    let model = build(
        r#"
        design.userParameters.add("wall", value("2 mm"), "mm", "")
        const at = C.Matrix3D.create(), made = () => { const o = root.occurrences.addNewSheetMetalComponent(at); o.activate(); return o.component }
        const one = made(); SM.rule().thickness.expression = "wall"; SM.rule().name = "thin"; SM.rule().kFactor = 0.4
        SM.base([0, 0, 6, 4]); SM.edge([SM.at(6, 2, 0.2), SM.at(0, 2, 0.2)], "wall * 6")
        const sheet = one.bRepBodies.item(0), input = one.features.unfoldFeatures.createInput(sheet.faces.toArray().find((f) => isPlane(f) && Math.abs(f.pointOnFace.z) < 1e-6))
        input.bendFaces = sheet.getBendFaces()[1].slice(0, 1)
        const rolled = one.features.unfoldFeatures.add(input), s = one.sketches.add(one.xYConstructionPlane)
        const right = Math.max(...sheet.vertices.toArray().map((v) => v.geometry.x)); rect(s, ...(right > 7 ? [5.5, 1, 6.8, 1.5] : [-0.8, 1, 0.5, 1.5]))
        const cut = one.features.extrudeFeatures.createInput(prof(s), CUT); cut.setSymmetricExtent(value("40 mm"), true)
        one.features.extrudeFeatures.add(cut); one.features.refoldFeatures.add(one.features.refoldFeatures.createInput(rolled))
        const two = made(); two.activeSheetMetalRule = one.activeSheetMetalRule
        SM.contour(SM.path([[10, 0], [14, 0], [14, 3]]), "wall * 10", (i) => i.setTwoSidesDirection(value("10 mm"), value("15 mm")))
        SM.hem("Open", SM.at(10, 0, 0), "8 mm", "2 mm")
        design.activateRootComponent()"#,
    );
    let (report, there) = pushed(&model);
    let there_model = there.model();
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let mut wrong = String::new();
    let facts_here = facts(Headless::new(model, false));
    compare("pushed", &facts(there), &facts_here, 1e-9, &mut wrong);
    let report = pulled(&there_model);
    assert_eq!((&report["error"], &report["result"]["beyond"]), (&json!(null), &json!([])));
    let (back, notes) = Model::from_outline(&report["result"]["outline"]).expect("it can be read");
    assert_eq!(notes, Vec::<String>::new());
    assert!(back.doc.rules_in_use().eq(there_model.doc.rules_in_use()), "{:?}", back.doc.rules);
    compare("pulled", &facts(Headless::new(back, false)), &facts_here, 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// Two rules can have one name, and two bends one axis.
#[test]
fn a_pull_keeps_rules_of_one_name_and_bends_on_one_axis_apart() {
    let model = build(
        r#"
        const at = C.Matrix3D.create(), made = () => { const o = root.occurrences.addNewSheetMetalComponent(at); o.activate(); return o.component }
        const one = made(), { unfoldFeatures: unfolds, refoldFeatures: refolds } = one.features
        SM.base([[0, 0], [6, 0], [6, 1.5], [5, 1.5], [5, 2.5], [6, 2.5], [6, 4], [0, 4]]); SM.edge([SM.at(6, 1, 0.25), SM.at(6, 3, 0.25)], "15 mm")
        const sheet = one.bRepBodies.item(0), input = unfolds.createInput(sheet.faces.toArray().find((f) => isPlane(f) && Math.abs(f.pointOnFace.z) < 1e-6))
        input.bendFaces = sheet.getBendFaces()[1]; refolds.add(refolds.createInput(unfolds.add(input)))
        const two = made(), rules = design.designSheetMetalRules, other = rules.addByCopy(one.activeSheetMetalRule, "other")
        other.thickness.expression = "1 mm"; two.activeSheetMetalRule = other; other.name = one.activeSheetMetalRule.name
        SM.base([10, 0, 14, 4]); design.activateRootComponent()"#,
    );
    let report = pulled(&model);
    assert_eq!((&report["error"], &report["result"]["beyond"]), (&json!(null), &json!([])));
    let outline = &report["result"]["outline"];
    let unfold = outline["timeline"].as_array().unwrap().iter().find(|f| f["makes"] == "unfold").unwrap();
    assert_eq!(unfold["bends"].as_array().map(Vec::len), Some(2));
    let (back, _) = Model::from_outline(outline).expect("it can be read");
    let told = |model: &Model| model.doc.rules_in_use().map(|r| json!([r.name, r.thickness])).collect::<Vec<_>>();
    assert_eq!((told(&back).len(), told(&back)), (2, told(&model)));
}

/// Two splines of that case have points that moved after their tangents were made. A tangent that is made anew
/// pulls as the curve runs now. All others come out as they are.
#[test]
fn a_push_tells_which_splines_run_otherwise() {
    let model = build(include_str!("../../../parity/cases/splines_drawn.js"));
    let (report, _) = pushed(&model);
    let otherwise = |by: &str| {
        format!(
            "Sketch1: a spline runs up to {by} mm otherwise there, because its tangents pull as if they were made now"
        )
    };
    assert_eq!(report["result"]["notes"], json!([otherwise("19"), otherwise("1.9")]));
}

/// Rebuilds a document in an empty one. Returns what the script says, and what came of it.
fn pushed(model: &Model) -> (Value, Headless) {
    push(&model.outline())
}

/// Reads a document as `ma pull` reads a design in Fusion. Returns what the script says.
fn pulled(model: &Model) -> Value {
    let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
    let pull = builtins::find("pull").expect("pull is a built-in script");
    execute(&host, Job::Builtin(pull), &Options::default())
}

fn push(outline: &Value) -> (Value, Headless) {
    let name = outline["name"].as_str().expect("a name");
    let empty = Model::new(Document::new(name, Units::Millimetres)).expect("an empty document evaluates");
    let headless = Arc::new(Headless::new(empty, false));
    let host: Arc<dyn Host> = headless.clone();
    let push = builtins::find("push").expect("push is a built-in script");
    let options = Options { params: json!({ "outline": outline }), ..Options::default() };
    let report = execute(&host, Job::Builtin(push), &options);
    // At its end a push to Fusion undoes what the joints were driven to, and drives them all with every pin there. What
    // was pinned in between leaves nothing then.
    let mut doc = headless.model().doc.clone();
    for feature in &mut doc.timeline {
        if let What::Occurrence(o) = &mut feature.what {
            o.transform = o.placed.take().unwrap_or(o.transform);
        }
    }
    (report, Headless::new(Model::new(doc).expect("what was pushed evaluates"), false))
}

fn build(script: &str) -> Model {
    run(empty(), script)
}

fn empty() -> Model {
    Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates")
}

/// With the names that the cases of parity use.
fn run(model: Model, script: &str) -> Model {
    made(model, &format!("{}\n{script}", include_str!("../../../parity/lib.js")))
}

fn made(model: Model, script: &str) -> Model {
    let headless = Arc::new(Headless::new(model, false));
    let host: Arc<dyn Host> = headless.clone();
    let report =
        execute(&host, Job::Script(script), &Options { project: Some(std::env::temp_dir()), ..Options::default() });
    assert!(report["ok"] == true, "{}", report["error"]);
    headless.model()
}

/// Every kind of feature is in those documents. With all of them suppressed, none that names another can be
/// made again in an empty design.
#[test]
fn a_push_misses_no_suppressed_feature_that_names_another() {
    for model in [
        made(empty(), include_str!("../../../parity/everything.js")),
        made(empty(), include_str!("../src/sheet/everything.js")),
        build(include_str!("../../../parity/cases/loft_point.js")),
    ] {
        let mut doc = model.doc;
        doc.timeline.iter_mut().for_each(|f| f.suppressed = true);
        let model = Model::new(doc).expect("it evaluates");
        let (outline, timeline) = (model.outline(), &model.doc.timeline);
        let adrift = model.adrift(&outline);
        let names_another = |f: &Feature| {
            let text = serde_json::to_string(&f.what).expect("it is written");
            timeline.iter().any(|g| text.contains(&format!("\"{}\"", g.id)) || text.contains(&format!("\"{}:", g.id)))
        };
        let naming = timeline.iter().filter(|f| names_another(f)).map(|f| model.doc.feature_name(f));
        let missed: Vec<_> = naming.filter(|name| !adrift.contains(&&**name)).collect();
        assert!(adrift.len() > 10 && missed.is_empty(), "{missed:?}");
    }
}

/// A mirror turns the axis of a face over, and not what its ends are called.
#[test]
fn a_thread_on_a_mirrored_rod_keeps_its_end() {
    let model = build(
        r#"
        const list = root.features.mirrorFeatures, screwed = screw("M10x1.5", "6g", false)
        for (const low of [false, true]) {
          const shaft = rod(5, low ? 20 : 0, 0.5, "20 mm").bodies.item(0), image = list.add(list.createInput(collection([shaft]), YZ)).bodies.item(0)
          for (const b of [shaft, image]) thread(barrel(b, 0.5), screwed, "5 mm", "0 mm", low)
        }"#,
    );
    let (_, there) = pushed(&model);
    let ends = |model: &Model| {
        let all =
            model.doc.timeline.iter().filter_map(|f| if let What::Thread(t) = &f.what { Some(t.end) } else { None });
        all.collect::<Vec<_>>()
    };
    assert_eq!(ends(&there.model()), ends(&model));
    let host: Arc<dyn Host> = Arc::new(there);
    let from = execute(&host, Job::Script("return ma.threads().map((t) => t.from[2])"), &Options::default());
    assert_eq!(from["result"], json!([1, 1, -1, -1]));
    let pull = builtins::find("pull").expect("pull is a built-in script");
    let report = execute(&host, Job::Builtin(pull), &Options::default());
    let (back, _) = Model::from_outline(&report["result"]["outline"]).unwrap();
    assert_eq!(ends(&back), ends(&model));
}

/// Fusion turns about a cone the way it was made. A pattern of an older document that does not is pushed with its
/// angle below zero.
#[test]
fn an_older_pattern_about_a_cone_keeps_its_way_when_pushed() {
    let script = r#"
        const s = sketch(); circle(s, 0, 0, 1); const list = root.features.extrudeFeatures, i = list.createInput(prof(s), NEW)
        i.setOneSideExtent(F.DistanceExtentDefinition.create(value("20 mm")), F.ExtentDirections.PositiveExtentDirection, value("-10 deg"))
        const wall = list.add(i).sideFaces.item(0), rings = root.features.circularPatternFeatures
        const turn = rings.createInput(collection([box(4, 0, 5, 1, "3 mm").bodies.item(0)]), wall); turn.quantity = value("3"); turn.totalAngle = value("ANGLE"); rings.add(turn)"#;
    for angle in ["90 deg", "360 deg"] {
        let mut doc = build(&script.replace("ANGLE", angle)).doc;
        for feature in &mut doc.timeline {
            if let What::Circular(p) = &mut feature.what {
                p.forward = false;
            }
        }
        let model = Model::new(doc).unwrap();
        let (report, there) = pushed(&model);
        let told = notes(&report);
        let turned = told.iter().filter(|note| note.contains("Fusion turns the other way")).count();
        // All the way round it comes to the same.
        assert_eq!((told.len(), turned), if angle == "90 deg" { (1, 1) } else { (0, 0) }, "{told:?}");
        let places = |model: &Model| {
            let mut all: Vec<_> = model.bodies().iter().map(|b| b.brep().centre).collect();
            all.sort_by(|a, b| a.y.total_cmp(&b.y));
            all
        };
        let (here, there) = (places(&model), places(&there.model()));
        assert!(here[0].y < -1.0 && here.iter().zip(&there).all(|(a, b)| a.dist(*b) < 1e-9), "{here:?} {there:?}");
    }
}

/// Many edges of an older document run the other way in Fusion. What goes by one still comes to the same place there.
#[test]
fn what_is_on_an_older_edge_comes_to_the_same_place_when_pushed() {
    let mut turned = Document::from_json(include_str!("../src/older/partial_revolve.mahito")).unwrap();
    // Mahito can only play Fusion where it knows the way itself.
    turned.timeline.retain(|f| !matches!(f.what, What::Rectangular(_)));
    // A pattern and joints on a clockwise outline, on holes of a taper and a sweep, and on a circle that crosses a side.
    let edges = r#"
        const at = (x, y) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, y, 0); return m }
        const s = sketch(), p = [[0, 0], [0, 4], [4, 4], [4, 0]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))); p.forEach((a, i) => line(s, a, p[(i + 1) % 4]))
        const b = extrude(prof(s), 1).bodies.item(0), rings = root.features.circularPatternFeatures
        const turn = rings.createInput(collection([box(5, 1, 6, 2, "5 mm").bodies.item(0)]), b.edges.toArray().find((e) => ends(e).every((p) => p.x === 4 && p.z === 0)))
        turn.quantity = value("2"); turn.totalAngle = value("50 deg"); rings.add(turn)
        const pin = (x, y, r, make) => {
          const on = root.occurrences.addNewComponent(at(x, y)), from = root.occurrences.addNewComponent(at(x + 10, y)), own = on.component, peg = from.component, s = own.sketches.add(own.xYConstructionPlane); make(own, s)
          const c = peg.sketches.add(peg.xYConstructionPlane); circle(c, 0.3, 0, 0.2); peg.features.extrudeFeatures.addSimple(c.profiles.item(0), value("4 mm"), NEW)
          const rim = (o, r) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().find((e) => !isLine(e) && Math.abs(e.geometry.radius - r) < 1e-6 && e.pointOnEdge.z < 1e-6), F.JointKeyPointTypes.CenterKeyPoint)
          root.joints.add(root.joints.createInput(rim(from, 0.2), rim(on, r)))
        }
        const most = (s) => s.profiles.toArray().sort((p, q) => area(q) - area(p))[0]
        pin(0, 10, 1, (c, s) => { rect(s, -2, -2, 2, 2); circle(s, 0, 0, 1); const l = c.features.extrudeFeatures, i = l.createInput(most(s), NEW); i.setDistanceExtent(false, value(1)); i.taperAngle = value("5 deg"); l.add(i) })
        pin(0, 20, 0.6, (c, s) => { circle(s, 0, 0, 1); circle(s, 0, 0, 0.6); const up = c.sketches.add(c.xZConstructionPlane), to = up.modelToSketchSpace(point(0, 0, 3)), l = c.features.sweepFeatures
          l.add(l.createInput(s.profiles.toArray().find((p) => p.profileLoops.count === 2), c.features.createPath(line(up, point(0, 0, 0), to), true), NEW)) })
        pin(20, 10, 0.7, (c, s) => { rect(s, -2, -2, 2, 2); circle(s, 2, 0, 0.7); c.features.extrudeFeatures.addSimple(most(s), value(1), NEW) })"#;
    let older = |script: &str| {
        let mut doc = build(script).doc;
        for feature in &mut doc.timeline {
            feature.otherwise = false;
            if let What::Extrude(Extrude { forward, .. }) | What::Sweep(Sweep { forward, .. }) = &mut feature.what {
                *forward = false;
            }
        }
        doc
    };
    let mut docs = vec![(turned, vec![]), (older(edges), vec!["C-Pattern1", "Rigid 1", "Rigid 2", "Rigid 3"])];
    // The near rim of one cone on the far or the near rim of another, and one part on such a rim of the first.
    for (motion, value) in [
        ("setAsRigidJointMotion()", ""),
        ("setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection)", "rotationValue"),
        ("setAsRevoluteJointMotion(F.JointDirections.XAxisJointDirection)", "rotationValue"),
        ("setAsSliderJointMotion(F.JointDirections.YAxisJointDirection)", "slideValue"),
        ("setAsSliderJointMotion(F.JointDirections.XAxisJointDirection)", "slideValue"),
    ] {
        let script = format!(
            r#"
            const place = (n) => {{ const m = C.Matrix3D.create(); m.setToRotation(0.3 * n, C.Vector3D.create(1, 2, 3), point(0, 0, 0)); m.translation = C.Vector3D.create(10 * n, n, 0); return m }}
            const cone = (n, plane) => {{ const o = root.occurrences.addNewComponent(place(n)), own = o.component, s = own.sketches.add(own[plane]); circle(s, 0.5, 0, 1)
              const list = own.features.extrudeFeatures, i = list.createInput(s.profiles.item(0), NEW); i.setOneSideExtent(F.DistanceExtentDefinition.create(value("-20 mm")), F.ExtentDirections.PositiveExtentDirection, value("-10 deg")); list.add(i)
              rect(s, 3, 0, 4, 2); own.features.extrudeFeatures.addSimple(s.profiles.toArray().find((p) => Math.abs(area(p) - 2) < 1e-6), value("3 mm"), NEW); return o }}
            const rim = (o, near) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().find((e) => Math.abs(e.geometry.radius - 1) < 1e-6 === near), F.JointKeyPointTypes.CenterKeyPoint)
            const join = (a, b, angle, offset) => {{ const i = root.joints.createInput(a, b); i.angle = value(angle); i.offset = value(offset); i.{motion}; const made = root.joints.add(i); if ("{value}") made.jointMotion["{value}"] = 0.4 }}
            const [a, b, c, d] = [cone(0, "xYConstructionPlane"), cone(1, "xYConstructionPlane"), cone(2, "yZConstructionPlane"), cone(3, "xZConstructionPlane")]
            join(rim(b, true), rim(a, false), "20 deg", "4 mm"); join(rim(c, false), rim(b, true), "35 deg", "0 mm"); join(rim(d, true), rim(c, true), "0 deg", "2 mm")"#
        );
        let mut told = Vec::new();
        if !value.is_empty() && !motion.contains("XAxis") {
            told = vec!["its motion is turned round there", "a motion, an offset or an angle of 0"];
        }
        docs.push((older(&script), told));
    }
    for (n, (doc, wanted)) in docs.into_iter().enumerate() {
        assert_eq!(doc.to_json().lines().nth(1), Some("  \"mahito\": 1,"));
        let here = Model::new(doc).unwrap();
        let (report, there) = pushed(&here);
        let told = notes(&report);
        assert!(told.iter().any(|note| note.contains("runs the other way in Fusion")), "{told:?}");
        for one in wanted {
            assert!(told.iter().any(|note| note.contains(one)), "{one}: {told:?}");
        }
        let there = there.model();
        let centres = |model: &Model| model.bodies().iter().map(|b| b.brep().centre).collect::<Vec<_>>();
        let (ours, theirs) = (centres(&here), centres(&there));
        assert!(ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(a, b)| a.dist(*b) < 1e-9), "{n}");
        let given = here.doc.timeline.iter().zip(&there.doc.timeline);
        for (f, g) in given.filter(|(f, _)| matches!(f.what, What::Occurrence(_))) {
            assert!(here.place(&f.id).near(&there.place(&g.id), 1e-9), "{n}: {}", f.id);
        }
    }
}

/// A document with a sweep as Mahito had it up to 0.1.4.
fn with_old_sweeps(model: &Model, set: impl Fn(&mut Feature)) -> Model {
    let mut doc = model.doc.clone();
    for feature in &mut doc.timeline {
        (feature.elsewhere, feature.otherwise) = (false, false);
        match &mut feature.what {
            What::Sweep(sweep) => (sweep.onward, sweep.forward) = (false, false),
            What::Extrude(extrude) => extrude.forward = false,
            _ => {}
        }
        set(feature);
    }
    Model::new(doc).unwrap()
}

fn unsuppressed(model: &Model) -> Headless {
    let mut doc = model.doc.clone();
    doc.timeline.iter_mut().for_each(|feature| feature.suppressed = false);
    Headless::new(Model::new(doc).unwrap(), false)
}

/// Up to 0.1.4 a part of a closed path went the way the profile looks. Where Fusion goes the other way, such a sweep
/// still comes to the same there, and a new one needs the fifth format.
#[test]
fn a_sweep_round_a_closed_path_of_an_older_document_is_pushed_as_it_is() {
    let round = |x: f64, one: &str, two: &str| {
        let second = if two.is_empty() { String::new() } else { format!("i.distanceTwo = value(\"{two}\")") };
        format!(
            r#"const s = sketch(), P = [[-3, 0], [3, 0], [3, 4], [-3, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))), sides = P.map((p, i) => line(s, p, P[(i + 1) % 4]))
            const i = root.constructionPlanes.createInput(); i.setByOffset(XZ, value(2)); const t = root.sketches.add(root.constructionPlanes.add(i)), m = t.modelToSketchSpace(point({x}, 2, 0)); circle(t, m.x, m.y, 0.3)
            const f = sweep(prof(t), sides[0], NEW, (i) => {{ i.distanceOne = value("{one}"); {second} }}); f.distanceOne.name = "long""#
        )
    };
    for (x, one, two, format, was) in [
        (3.0, "0.2", "0", 1, 3.0),
        (-3.0, "0.2", "0", 5, 3.0),
        (-3.0, "0.3", "0.1", 5, 2.7),
        (-3.0, "0.3", "", 5, 3.6),
        (-3.0, "0.7", "0.6", 5, 2.3),
    ] {
        let new = build(&round(x, one, two));
        assert_eq!(new.doc.to_json().lines().nth(1), Some(&*format!("  \"mahito\": {format},")), "{x} {one} {two}");
        let older = with_old_sweeps(&new, |_| ());
        assert_eq!(older.doc.to_json().lines().nth(1), Some("  \"mahito\": 1,"));
        let middle = |model: &Model| model.bodies()[0].brep().centre;
        assert!(middle(&older).y > was, "{:?}", middle(&older));
        assert_eq!(middle(&older).dist(middle(&new)) < 1e-9, format == 1);
        let (report, there) = pushed(&older);
        assert!(there.model().doc.to_json().contains("\"long\""));
        assert_eq!(differs(there, &older), "", "{x} {one} {two}");
        // Its second distance did not count, and is not there any more.
        assert_eq!(notes(&report).len(), usize::from(format == 5 && matches!(two, "" | "0.6")), "{report:#}");
        // While it is suppressed too.
        let asleep = with_old_sweeps(&new, |f| f.suppressed = matches!(f.what, What::Sweep(_)));
        assert_eq!(differs(unsuppressed(&pushed(&asleep).1.model()), &older), "", "{x} {one} {two}");
    }

    // With its path suppressed as well nobody can tell.
    let older = with_old_sweeps(&build(&round(-3.0, "0.2", "0")), |f| f.suppressed = matches!(f.what, What::Sweep(_)));
    let (mut outline, mut doc) = (older.outline(), older.doc);
    doc.timeline[0].suppressed = true;
    let told = Model::new(doc).unwrap().outline()["timeline"][3]["course"].take();
    assert_eq!(told, json!({ "against": null }));
    outline["timeline"][3]["course"] = told;
    let (report, _) = push(&outline);
    assert!(notes(&report)[0].contains("nobody looked which way Fusion goes round"), "{report:#}");
}

/// The second distance that does not count is 0 there, and what goes by it stays.
#[test]
fn what_goes_by_a_distance_that_is_left_out_stays_when_pushed() {
    let new = build(
        r#"const sides = rect(sketch(), -3, 0, 3, 4).toArray(), i = root.constructionPlanes.createInput(); i.setByOffset(XZ, value(2))
        const s = root.sketches.add(root.constructionPlanes.add(i)), draw = (x) => { const m = s.modelToSketchSpace(point(x, 2, 0)); circle(s, m.x, m.y, 0.3) }; draw(-3); draw(3)
        for (const p of s.profiles.toArray()) sweep(p, sides[0], NEW, (i) => { i.distanceOne = value("0.7"); i.distanceTwo = value("0.6") }).distanceTwo.name = p.areaProperties().centroid.x < 0 ? "left" : "right"
        design.userParameters.add("more", value("left + right"), "", "")"#,
    );
    let older = with_old_sweeps(&new, |_| ());
    let (report, there) = pushed(&older);
    assert_eq!(there.model().value("more").map(|(value, _)| value), Some(1.2), "{report:#}");
    assert_eq!(notes(&report).iter().filter(|note| note.contains("is a parameter there")).count(), 1, "{report:#}");
}

/// A push looks at the edges there, which in an older document can run the other way.
#[test]
fn a_sweep_round_the_edges_of_an_older_document_is_pushed_as_it_is() {
    let mut turned = 0;
    for first in 0..4 {
        for z in [0, 1] {
            let new = build(&format!(
                r#"const s = sketch(), P = [[-3, 0], [3, 0], [3, 4], [-3, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
                P.forEach((p, i) => line(s, P[(i + 1) % 4], p)); extrude(prof(s), 1)
                const on = (e) => {{ const a = Math.atan2(e.pointOnEdge.y - 2, e.pointOnEdge.x); return (Math.round(a / (Math.PI / 2)) + 4) % 4 }}
                const rim = body().edges.toArray().filter((e) => ends(e).every((p) => Math.abs(p.z - {z}) < 1e-6)).sort((a, b) => (on(a) - on(b)))
                const way = collection([...rim.slice({first}), ...rim.slice(0, {first})]), list = root.features.sweepFeatures
                const i = list.createInput(prof(facing((s, at) => circle(s, ...at(4, {z}), 0.2))), root.features.createPath(way, false), NEW)
                i.distanceOne = value("0.2"); i.distanceTwo = value("0"); list.add(i)"#
            ));
            let older = with_old_sweeps(&new, |_| ());
            assert!(older.bodies()[1].brep().centre.x > 1.0);
            turned += usize::from(new.bodies()[1].brep().centre.x < 0.0);
            assert_eq!(differs(pushed(&older).1, &older), "", "{first} {z}");
        }
    }
    assert!(turned > 0);
}

/// No rule says which way Fusion turns about a chamfer of a rod that goes both ways, so what it says itself counts.
#[test]
fn a_part_of_a_turn_about_a_chamfer_goes_only_as_it_was_read() {
    let ring = |angle: &str| {
        format!(
            r#"
            const s = sketch(); circle(s, 0, 0, 1); const both = root.features.extrudeFeatures.createInput(prof(s), NEW); both.setSymmetricExtent(value("20 mm"), true)
            const b = root.features.extrudeFeatures.add(both).bodies.item(0), list = root.features.chamferFeatures, i = list.createInput2()
            i.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection([b.edges.toArray().find((e) => e.pointOnEdge.z > 0)]), value("3 mm"), false); list.add(i)
            const rim = b.faces.toArray().find((f) => f.geometry.surfaceType === C.SurfaceTypes.ConeSurfaceType), rings = root.features.circularPatternFeatures
            const turn = rings.createInput(collection([box(4, 0, 5, 1, "3 mm").bodies.item(0)]), rim); turn.quantity = value("3"); turn.totalAngle = value("{angle}")
            try {{ rings.add(turn) }} catch (e) {{ if (e.code !== "NEEDS_FUSION") throw e }}"#
        )
    };
    assert_eq!(build(&ring("90 deg")).bodies().len(), 2);
    let whole = build(&ring("360 deg"));
    assert_eq!(whole.bodies().len(), 4);
    let mut doc = whole.doc;
    let last = doc.timeline.len() - 1;
    let What::Circular(p) = &mut doc.timeline[last].what else { panic!("no pattern") };
    p.angle.expression = "90 deg".into();
    assert_eq!(Model::new(doc.clone()).unwrap().first_issue().map(|why| why.code), Some("NEEDS_FUSION"));
    let What::Circular(p) = &mut doc.timeline[last].what else { panic!("no pattern") };
    p.forward = false;
    let mut outline = Model::new(doc).unwrap().outline();
    // Mahito can only play Fusion where it knows the way itself.
    let mut known = build(
        r#"
        const rings = root.features.circularPatternFeatures, wall = rod(0, 0, 1, "20 mm").sideFaces.item(0)
        const turn = rings.createInput(collection([box(4, 0, 5, 1, "3 mm").bodies.item(0)]), wall); turn.totalAngle = value("90 deg"); rings.add(turn)"#,
    )
    .outline();
    let last_known = known["timeline"].as_array().unwrap().len() - 1;
    known["timeline"][last_known]["course"] = outline["timeline"][last]["course"].clone();
    let told = notes(&push(&known).0);
    assert!(
        told.len() == 1 && told[0].contains("Mahito does not know which way Fusion turns about its face"),
        "{told:?}"
    );

    outline["timeline"][last]["way"] = json!([0, 0, -1]);
    let (back, _) = Model::from_outline(&outline).unwrap();
    assert!(back.bodies()[2].brep().centre.y < -1.0);
    outline["timeline"][last]["way"] = json!([0, 0, 1]);
    assert_eq!(Model::from_outline(&outline).err().map(|why| why.code), Some("NEEDS_FUSION"));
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

/// The curves of an imported file say less than drawn ones: no control points, no axes, and arcs that run to
/// the right.
#[test]
fn what_came_from_a_file_is_pulled_as_it_is() {
    let file = std::env::temp_dir().join(format!("mahito-pull-{}.svg", std::process::id()));
    let svg = r#"<svg><path d="M0 0H96C99 9 99 30 96 48Q48 96 0 48Z"/><path d="M288 0A96 96 0 0 1 192 96"/><circle r="9"/>
        <ellipse cx="48" cy="24" rx="24" ry="12"/><path d="M300 0A96 48 0 0 1 396 48A96 48 0 0 0 300 96"/>
        <ellipse cy="96" rx="24" ry="12" transform="scale(1 -1)"/></svg>"#;
    std::fs::write(&file, svg).expect("the file is written");
    let host = Arc::new(Headless::new(build(""), false));
    let dynamic: Arc<dyn Host> = host.clone();
    let options = Options { project: Some(std::env::temp_dir()), ..Options::default() };
    let name = file.file_name().and_then(|n| n.to_str()).expect("a name");
    let import = format!("return root.sketches.add(root.xYConstructionPlane).importSVG('{name}', 1, 2, 1.5)");
    let report = execute(&dynamic, Job::Script(&import), &options);
    std::fs::remove_file(&file).expect("the file is there");
    assert!(report["ok"] == true, "{}", report["error"]);

    let pull = builtins::find("pull").expect("pull is a built-in script");
    let mut read = execute(&dynamic, Job::Builtin(pull), &Options::default())["result"].take();
    assert_eq!((&read["beyond"], &read["notes"]), (&json!([]), &json!([])));
    let (back, notes) = Model::from_outline(&read["outline"].take()).expect("the outline reads");
    assert!(notes.is_empty(), "{notes:?}");
    let curves = |model: Model| {
        let host: Arc<dyn Host> = Arc::new(Headless::new(model, false));
        let script = "const s = root.sketches.item(0), P = (p) => [p.geometry.x, p.geometry.y]
            return { full: s.isFullyConstrained, points: s.sketchPoints.count, areas: s.profiles.toArray().map((p) => p.areaProperties().area),
              curves: s.sketchCurves.toArray().map((c) => [c.objectType, c.isFixed, c.length, /Arc|Ellipse/.test(c.objectType) ? c.geometry.normal.z : 0, ...(/Circle|Ellipse$/.test(c.objectType) ? [] : [P(c.startSketchPoint), P(c.endSketchPoint)])]) }";
        let mut report = execute(&host, Job::Script(script), &Options::default());
        assert!(report["ok"] == true, "{}", report["error"]);
        report["result"].take()
    };
    let (is, was) = (curves(back), curves(host.model()));
    assert_eq!((was["curves"].as_array().map(Vec::len), &was["full"]), (Some(10), &json!(true)), "{was}");
    let mut wrong = String::new();
    compare("pulled", &is, &was, 1e-9, &mut wrong);
    assert!(wrong.is_empty(), "{wrong}");
}

/// Fusion takes no empty list of bodies from a script, and none with a body that is suppressed. The shape is
/// the same there, and what else is not is told.
#[test]
fn a_push_tells_what_a_list_of_bodies_loses() {
    let volumes = |model: &Model| model.bodies().iter().map(|b| b.brep().volume).collect::<Vec<_>>();
    let list = |model: &Model| model.doc.timeline.last().and_then(|f| f.what.participants().map(Vec::len));
    let pin = r#"
        const low = box(0, 0, 4, 4, "10 mm"), level = root.constructionPlanes.createInput()
        level.setByOffset(XY, value("30 mm"))
        const s = sketch(root.constructionPlanes.add(level)); circle(s, 2, 2, 1)
        const pin = extrude(prof(s), "-10 mm", JOIN)"#;
    let longer = format!("{pin}; pin.extentOne.distance.expression = '-25 mm'");
    let cut = r#"
        const low = box(0, 0, 4, 4, "10 mm"); box(6, 0, 10, 4, "10 mm")
        const s = sketch(); rect(s, 1, 1, 9, 2)
        extrude(prof(s), "10 mm", CUT).isSuppressed = true; low.isSuppressed = true"#;
    // What is on the list there, and what the note says.
    for (script, listed, note) in [
        (pin, Some(0), None),
        (&longer, None, Some("Extrude2: it is joined to nothing, also where it touches something, so")),
        (cut, Some(1), Some("Extrude3: it keeps to Body1, which Fusion was not told")),
    ] {
        let model = build(script);
        let (report, there) = pushed(&model);
        let notes: Vec<&str> = report["result"]["notes"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(notes.len(), usize::from(note.is_some()), "{notes:?}");
        assert!(note.is_none_or(|note| notes[0].starts_with(note)), "{notes:?}");
        assert_eq!((volumes(&there.model()), list(&there.model())), (volumes(&model), listed));
        // A pull afterwards has the same shape as well.
        let host: Arc<dyn Host> = Arc::new(there);
        let pull = builtins::find("pull").expect("pull is a built-in script");
        let mut report = execute(&host, Job::Builtin(pull), &Options::default());
        let (back, _) = Model::from_outline(&report["result"]["outline"].take()).expect("the outline reads");
        assert_eq!((volumes(&back), report["result"]["notes"].take()), (volumes(&model), json!([])));
    }
}

/// The design as Fusion has it, for `pull` to read, where a feature is suppressed along with what it needs. That
/// brings its needs back when it is turned on, and leaves them on when it is turned off by hand. It comes on with
/// them if it went off with them. `needs` has them by where they are in the timeline.
const AS_FUSION: &str = r#"
    const asFusion = (needs) => {
      const real = design.timeline, along = new Set(), on = (i) => !real.item(i).isSuppressed
      const needing = (i) => Object.keys(needs).map(Number).filter((k) => needs[k].includes(i))
      const suppress = (i, off) => {
        if (off) for (const k of needing(i).filter(on)) { suppress(k, true); along.add(k) }
        else for (const k of needs[i] ?? []) if (!on(k)) suppress(k, false)
        real.item(i).isSuppressed = off
        along.delete(i)
        if (!off) for (const k of needing(i)) if (along.has(k) && needs[k].every(on)) suppress(k, false)
      }
      const items = Array.from({ length: real.count }, (_, i) => ({
        get entity() { return real.item(i).entity }, get name() { return real.item(i).name },
        get isSuppressed() { return !on(i) }, set isSuppressed(off) { suppress(i, off) },
        rollTo: (before) => real.item(i).rollTo(before),
      }))
      const timeline = {
        count: real.count, item: (i) => items[i],
        get markerPosition() { return real.markerPosition }, set markerPosition(at) { real.markerPosition = at },
      }
      const { designType, userParameters, allComponents, fusionUnitsManager } = design
      return { designType, userParameters, allComponents, fusionUnitsManager, timeline }
    }"#;

/// What is suppressed along with something else can need what is not there now. It says so and stops no pull, and
/// what comes after it is read without what was turned on for it.
#[test]
fn a_pull_reads_what_is_suppressed_along_with_something_else() {
    let pull = builtins::find("pull").expect("pull is a built-in script").source;
    let pulled = |script: &str, needs: &str, suppress: &str| {
        let host: Arc<dyn Host> = Arc::new(Headless::new(build(script), false));
        let code = format!(
            "{AS_FUSION}
            const fusion = asFusion({needs}), states = () => Array.from({{ length: fusion.timeline.count }}, (_, i) => fusion.timeline.item(i).isSuppressed)
            for (const i of {suppress}) fusion.timeline.item(i).isSuppressed = true
            const was = states(), read = ((design) => ({pull})())(fusion)
            return {{ ...read, was, is: states() }}"
        );
        let mut report = execute(&host, Job::Script(&code), &Options::default());
        let mut read = report["result"].take();
        assert_eq!((&read["beyond"], &read["notes"]), (&json!([]), &json!([])), "{report:#}");
        assert_eq!(read["was"], read["is"]);
        let bodies: Vec<f64> =
            read["outline"]["bodies"].as_array().unwrap().iter().map(|b| b["volume"].as_f64().unwrap()).collect();
        (Model::from_outline(&read["outline"].take()), bodies)
    };
    let plates = r#"const low = box(0, 0, 4, 4, "10 mm"); box(6, 0, 10, 4, "10 mm")"#;
    let slot = r#"
        const s = sketch(); rect(s, 1, 1, 9, 2)
        const input = root.features.extrudeFeatures.createInput(prof(s), OPERATION)
        input.setDistanceExtent(false, value("10 mm")); input.participantBodies = [low.bodies.item(0)]
        root.features.extrudeFeatures.add(input)
        box(12, 0, 14, 2, "10 mm")"#;
    let no_list = "Extrude3: it is suppressed, and Fusion does not tell now which bodies it keeps to, so in the document it takes all it meets once it is not";
    let slots =
        ["CUT", "JOIN", "INTERSECT"].map(|operation| format!("{plates}{}", slot.replace("OPERATION", operation)));
    let slots = slots.iter().flat_map(|slot| {
        [
            // `low`; then the slot by hand and `low`; and the slot alone, which has its list.
            (slot.clone(), "{ 5: [1] }", "[1]", vec![16.0, 4.0], vec![no_list], 8),
            (slot.clone(), "{ 5: [1] }", "[5, 1]", vec![16.0, 4.0], vec![no_list], 8),
            (slot.clone(), "{ 5: [1] }", "[5]", vec![16.0, 16.0, 4.0], vec![], 8),
        ]
    });
    // A fillet, one after it whose edge is there without it as well, and a sketch on `low` with the cut from it.
    let corner = |x: u32| {
        format!(
            "fillet([low.bodies.item(0).edges.toArray().find((e) => along('z')(e) && Math.abs(e.pointOnEdge.x - {x}) < 1e-6 && Math.abs(e.pointOnEdge.y) < 1e-6)], '5 mm')"
        )
    };
    let rounded = format!("{plates}; {}; {}; rod(8, 2, 0.5, '10 mm', CUT)", corner(0), corner(4));
    let drawn = format!(
        "{plates}; const s = sketch(flat(low.bodies.item(0), 'z', true)); circle(s, 2, 2, 1); extrude(prof(s, 1), '-5 mm', CUT); box(12, 0, 14, 2, '10 mm')"
    );
    let rod = 16.0 - std::f64::consts::PI / 4.0;
    let others = [
        (
            rounded.clone(),
            "{ 4: [1], 5: [1, 4] }",
            "[1]",
            vec![rod],
            vec!["Fillet1, Fillet2: left out, as there is nothing to make that on while Extrude1 is suppressed"],
            6,
        ),
        (rounded.clone(), "{ 4: [1], 5: [1, 4] }", "[4]", vec![16.0, rod], vec![], 8),
        (
            drawn,
            "{ 4: [1], 5: [1, 4] }",
            "[1]",
            vec![16.0, 4.0],
            vec!["Sketch3, Extrude3: left out, as there is nothing to make that on while Extrude1 is suppressed"],
            6,
        ),
    ];
    for (script, needs, suppress, volumes, said, features) in slots.chain(others) {
        let (back, bodies) = pulled(&script, needs, suppress);
        let (back, notes) = back.unwrap_or_else(|e| panic!("{script} {suppress}: {e}"));
        let near =
            |all: &[f64]| all.len() == volumes.len() && all.iter().zip(&volumes).all(|(a, b)| (a - b).abs() < 1e-6);
        let ours: Vec<f64> = back.bodies().iter().map(|b| b.brep().volume).collect();
        assert!(near(&bodies) && near(&ours), "{script} {suppress}: {bodies:?} {ours:?}");
        assert_eq!(
            (&notes, back.doc.timeline.len()),
            (&said.iter().map(|s| s.to_string()).collect(), features),
            "{script}"
        );
        assert!(Model::new(Document::from_json(&back.doc.to_json()).unwrap()).unwrap().first_issue().is_none());
        if suppress == "[5]" {
            let slot = back.doc.feature("f6").unwrap();
            assert_eq!((slot.suppressed, slot.what.participants().map(Vec::len)), (true, Some(1)));
        }
    }
    // A pin that comes after what is left out comes after what was before that, and so does letting go.
    let part = "const o = root.occurrences.addNewComponent(C.Matrix3D.create()), own = o.component, s = own.sketches.add(own.xYConstructionPlane); rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)";
    for (steps, wanted) in [
        ("{}; o.isGrounded = true", vec![("f7", true)]),
        ("o.isGrounded = true; {}; o.isGrounded = false", vec![]),
        (
            "{}; o.isGrounded = true; box(12, 0, 14, 2, '10 mm'); o.isGrounded = false",
            vec![("f7", true), ("f10", false)],
        ),
    ] {
        let script = format!("{plates}; {part}; {}", steps.replace("{}", &corner(0)));
        let (back, notes) = pulled(&script, "{ 7: [1] }", "[1]").0.expect("it is pulled");
        assert_eq!(notes.len(), 1, "{notes:?}");
        let What::Occurrence(o) = &back.doc.feature("f5").unwrap().what else { panic!("the part") };
        let pins: Vec<_> = o.pins.iter().map(|pin| (&*pin.after, pin.on)).collect();
        assert_eq!(pins, wanted, "{steps}");
    }
    // What stays cannot use a size of what is left out.
    for (more, who) in [
        ("box(12, 0, 14, 2, '2 * ' + size)", "Extrude4"),
        ("design.userParameters.add('w', value('2 * ' + size), 'mm', '')", "w"),
    ] {
        let script = format!(
            "{rounded}; const size = root.features.filletFeatures.item(0).edgeSets.item(0).radius.name; {more}"
        );
        let e = pulled(&script, "{ 4: [1], 5: [1, 4] }", "[1]").0.expect_err("it is refused");
        let why = "It uses Fillet1, and there is nothing to make that on while Extrude1 is suppressed.";
        assert_eq!((e.code, e.feature.as_deref(), &*e.message), ("NEEDS_FUSION", Some(who), why));
    }
}

/// A sketch on a face that was changed in Fusion lies there in a way that nothing else tells.
#[test]
fn a_pulled_sketch_has_the_axes_it_had_there() {
    let model = build(
        r#"const s = root.sketches.addWithoutEdges(flat(box(0, 0, 3, 2, "10 mm").bodies.item(0), "x", true))
        circle(s, 0.3, 0.7, 0.1)"#,
    );
    let mut outline = model.outline();
    let theirs = json!({ "o": [3.0, 1.0, 0.5], "x": [0.0, 0.0, 1.0], "y": [0.0, -1.0, 0.0] });
    outline["timeline"][2]["frame"] = theirs.clone();
    let (back, notes) = Model::from_outline(&outline).expect("the outline reads");
    assert_eq!((&back.outline()["timeline"][2]["frame"], notes.len()), (&theirs, 0));
    let host: Arc<dyn Host> = Arc::new(Headless::new(back, false));
    let script = "const c = root.sketches.item(1).sketchCurves.sketchCircles.item(0).worldGeometry.center; return [c.x, c.y, c.z]";
    let there = execute(&host, Job::Script(script), &Options::default())["result"].take();
    let mut wrong = String::new();
    compare("circle", &there, &json!([3.0, 0.3, 0.8]), 1e-9, &mut wrong);
    assert!(wrong.is_empty(), "{wrong}");
}

/// A new sketch there has other axes than one that turned along with its face.
#[test]
fn a_push_says_why_it_leaves_constraints_out() {
    let model = build(
        r#"const list = root.features.circularPatternFeatures, input = list.createInput(collection([box(5, 0, 7, 1, "10 mm").bodies.item(0)]), root.zConstructionAxis)
        input.quantity = value("3"); const copies = list.add(input), s = root.sketches.addWithoutEdges(flat(root.bRepBodies.item(1), "z", true))
        const l = line(s, point(1, 1, 0), point(2, 2, 0)), O = F.DimensionOrientations
        for (const way of [O.HorizontalDimensionOrientation, O.VerticalDimensionOrientation]) s.sketchDimensions.addDistanceDimension(l.startSketchPoint, l.endSketchPoint, way, point(3, 1, 0))
        copies.quantity.expression = "5""#,
    );
    let (report, _) = pushed(&model);
    let said = "Sketch2: 2 horizontal or vertical constraints and dimensions were left out, because the axes of a new sketch there slant to those it has here.";
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([said])));
}

/// What hangs on the points of an outline: there and back, and when the face looks the other way after that.
#[test]
fn outlines_go_there_and_back() {
    let model = build(
        r#"
        const s = sketch(); rect(s, 0, 0, 4, 3); circle(s, 1, 1, 0.4); const block = extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), "5 mm").bodies.item(0)
        const half = sketch(), bow = turning(half, point(16, 0, 0), point(16, 1.5, 0), Math.PI); line(half, bow.endSketchPoint, bow.startSketchPoint)
        const other = extrude(prof(half), "5 mm").bodies.item(0), above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm"))
        const high = root.constructionPlanes.add(above), O = F.DimensionOrientations
        const hang = (on) => {
          const l = on.sketchCurves.sketchLines.item(0), from = l.startSketchPoint, m = on.modelToSketchSpace(point(2, 2, 0.2)), n = line(on, from, point(m.x, m.y, 0))
          const { x, y } = from.geometry
          on.sketchDimensions.addDistanceDimension(from, n.endSketchPoint, O.HorizontalDimensionOrientation, point(x, y + 1, 0))
          on.sketchDimensions.addDistanceDimension(from, n.endSketchPoint, O.VerticalDimensionOrientation, point(x + 1, y, 0))
          const spot = on.sketchPoints.add(point(m.x, m.y + 0.1, 0)); on.geometricConstraints.addMidPoint(spot, l)
        }
        for (const f of [...block.faces.toArray().filter(isPlane), ...other.faces.toArray().filter(isPlane)]) hang(sketch(f))
        for (const b of [block, other]) for (const last of [true, false]) { const on = sketch(high); on.project(flat(b, "z", last)); hang(on) }
        // Its arcs are nearer to one another than they are long.
        const oval = sketch(), low = line(oval, point(24, -1, 0), point(25, -1, 0)), right = turning(oval, point(25, 0, 0), low.endSketchPoint, Math.PI), up = line(oval, right.endSketchPoint, point(24, 1, 0))
        const left = turning(oval, point(24, 0, 0), up.endSketchPoint, Math.PI); if (!left.endSketchPoint.equals(low.startSketchPoint)) left.endSketchPoint.merge(low.startSketchPoint)
        const loop = extrude(prof(oval), "5 mm").bodies.item(0), over = sketch(high); over.project(flat(loop, "z", true))
        const single = sketch(high); flat(block, "z", true).edges.toArray().forEach((e) => single.project(e)); hang(single)"#,
    );
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let (report, behind) = push(&from_behind(&model.outline()));
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])), "from behind");
    let (back, notes) = there_and_back(&model, "");
    assert_eq!(notes, json!([]));
    let (back, behind) = (Model::new(back).unwrap(), behind.model());
    let with_face = |model: &Model| {
        let sketches =
            model.doc.timeline.iter().filter_map(|f| if let What::Sketch(s) = &f.what { Some(s) } else { None });
        sketches.map(|s| s.curves.iter().filter(|c| c.face.is_some()).count()).collect::<Vec<_>>()
    };
    let there = there.model();
    assert_eq!((with_face(&there), with_face(&back)), (with_face(&model), with_face(&model)));
    // Every line from its start to its end, and where each point is that something was drawn from or measured to.
    let lies = |model: &Model, to: &str| {
        let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
        let script = format!(
            "for (const f of root.features.extrudeFeatures.toArray()) f.extentOne.distance.expression = '{to}'
            const at = (p) => {{ const {{ x, y, z }} = p.worldGeometry; return [x, y, z] }}, key = (list) => JSON.stringify(list.map((p) => p.map((v) => Math.round(v * 1e4) + 0)))
            return [ma.issues().length, root.sketches.toArray().map((s) => [s.profiles.count, s.sketchCurves.sketchLines.toArray().map((l) => [at(l.startSketchPoint), at(l.endSketchPoint)]).sort((a, b) => (key(a) < key(b) ? -1 : 1)),
              s.sketchDimensions.toArray().map((d) => [at(d.entityOne), at(d.entityTwo), d.parameter.value])])]"
        );
        let mut all = execute(&host, Job::Script(&script), &Options::default());
        assert_eq!((&all["error"], &all["result"][0]), (&Value::Null, &json!(0)));
        all["result"].take()
    };
    let mut wrong = String::new();
    for to in ["5 mm", "-5 mm"] {
        let own = lies(&model, to);
        compare(&format!("there, {to}"), &lies(&there, to), &own, 1e-7, &mut wrong);
        compare(&format!("back, {to}"), &lies(&back, to), &own, 1e-7, &mut wrong);
        compare(&format!("from behind, {to}"), &lies(&behind, to), &own, 1e-7, &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Outlines that are not all of a face: with a line deleted, with some of them there twice, of a face that is gone while
/// its edge is not, and of one that a groove divided. Each curve is the same there, and comes with a face if that has it.
#[test]
fn parts_of_an_outline_go_there_and_back() {
    let block = r#"const block = box(0, 0, 4, 3, "5 mm"), top = () => flat(block.bodies.item(0), "z", true), above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm"))
        const high = root.constructionPlanes.add(above), lines = (on) => on.sketchCurves.sketchLines, spoke = (on) => { const p = on.modelToSketchSpace(point(1, 1.2, 0.5)); line(on, lines(on).item(0).startSketchPoint, point(p.x, p.y, 0)) }"#;
    let cases = [
        ("short", "const on = sketch(top()); lines(on).item(2).deleteMe(); spoke(on)", 3),
        (
            "twice",
            "const on = sketch(high); on.project(top()); lines(on).item(2).deleteMe(); on.project(top()); spoke(on)",
            7,
        ),
        (
            "gone",
            r#"const w = sketch(XZ), c = (x, z) => w.modelToSketchSpace(point(x, 0, z)), first = line(w, c(0, 0.5), c(4, 0.2)), b = line(w, first.endSketchPoint, c(4, 1)), d = line(w, b.endSketchPoint, c(0, 1)); line(w, d.endSketchPoint, first.startSketchPoint)
            const i = root.features.extrudeFeatures.createInput(prof(w), CUT); i.setSymmetricExtent(value("200 mm"), true); const slant = root.features.extrudeFeatures.add(i); slant.isSuppressed = true
            const on = sketch(high); on.project(top()); const at = (l) => l.startSketchPoint.worldGeometry.x + l.endSketchPoint.worldGeometry.x
            for (const l of lines(on).toArray()) if (at(l) > 1e-6) l.deleteMe(); slant.isSuppressed = false"#,
            0,
        ),
        (
            "divided",
            r#"const groove = box(1.5, -1, 2, 5, "20 mm", CUT); groove.isSuppressed = true; const on = sketch(top()); spoke(on); groove.isSuppressed = false"#,
            4,
        ),
    ];
    for (name, script, with) in cases {
        let model = build(&format!("{block}\n{script}"));
        let told = |model: &Model| {
            let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
            let script = "const r = (v) => Math.round(v * 1e6) / 1e6 + 0, at = (p) => { const { x, y, z } = p.worldGeometry; return [r(x), r(y), r(z)] }, s = root.sketches.item(root.sketches.count - 1)
                // One that came with an edge runs as that does when it is pushed. Its points are what counts.
                const ends = (l, of) => { const two = [at(l.startSketchPoint), at(l.endSketchPoint)]; return of?.endsWith('BRepEdge') ? two.sort() : two }
                return s.sketchCurves.sketchLines.toArray().map((l) => [l, l.referencedEntity?.objectType]).map(([l, of]) => JSON.stringify([ends(l, of), of ?? null])).sort()";
            let mut all = execute(&host, Job::Script(script), &Options::default());
            assert_eq!(all["error"], Value::Null, "{name}");
            all["result"].take()
        };
        let own = told(&model);
        let faces = own.as_array().unwrap().iter().filter(|l| l.as_str().unwrap().contains("BRepFace")).count();
        assert_eq!(faces, with, "{name}: {own:#}");
        let (report, there) = pushed(&model);
        assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])), "{name}");
        assert_eq!(told(&there.model()), own, "{name}, there");
        let (back, notes) = there_and_back(&model, "");
        assert_eq!((told(&Model::new(back).unwrap()), notes), (own, json!([])), "{name}, back");
    }
}

/// Construction in a part, with joints on its points: there and back.
#[test]
fn constructions_go_there_and_back() {
    let model = build(
        r#"
        design.userParameters.add("lean", value("30 deg"), "deg", "")
        const part = (x) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, 0, 0); const o = root.occurrences.addNewComponent(m), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          rect(s, 0, 0, 2, 1); own.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW); return o }
        const [one, two] = [part(5), part(9)], own = two.component, b = own.bRepBodies.item(0)
        const make = (kind, way, ...from) => { const input = own[kind].createInput(); input[`setBy${way}`](...from); return own[kind].add(input) }
        const corner = (o, x, y, z) => o.bRepBodies.item(0).vertices.toArray().find((v) => v.geometry.isEqualToByTolerance(point(x, y, z), 1e-6))
        const spot = make("constructionPoints", "Point", corner(own, 2, 0, 1)), up = make("constructionAxes", "PerpendicularAtPoint", flat(b, "z", true), corner(own, 2, 1, 1))
        const above = own.sketches.add(make("constructionPlanes", "Offset", own.xYConstructionPlane, value("30 mm")))
        make("constructionAxes", "PerpendicularAtPoint", flat(b, "z", true), above.sketchPoints.add(point(0.5, 0.5, 0)))
        make("constructionPlanes", "Angle", b.edges.toArray().filter(along("x"))[0], value("lean"), own.xYConstructionPlane)
        const s = own.sketches.add(own.xYConstructionPlane); circle(s, 5, 0, 0.5)
        const wall = own.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW).sideFaces.item(0), bend = turning(own.sketches.add(own.xYConstructionPlane), point(8, 0, 0), point(9, 0, 0), 2)
        make("constructionPlanes", "Tangent", wall, value("2 * lean"), own.xZConstructionPlane).name = "slope"
        make("constructionPlanes", "AngleOnCurvedFace", wall, value("lean"), own.xZConstructionPlane)
        make("constructionPlanes", "DistanceOnPath", bend, value("lean / 1 rad")); make("constructionPoints", "DistanceOnPath", bend, value(0.25))
        const row = own.features.rectangularPatternFeatures; row.add(row.createInput(collection([b]), up, value("2"), value("30 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        const input = root.joints.createInput(F.JointGeometry.createByPoint(spot.createForAssemblyContext(two)), F.JointGeometry.createByPoint(corner(one, 7, 1, 1)))
        input.setAsRigidJointMotion(); root.joints.add(input)
        const third = part(30), origin = third.component.originConstructionPoint.createForAssemblyContext(third)
        const onto = root.joints.createInput(F.JointGeometry.createByPoint(origin), F.JointGeometry.createByPoint(spot.createForAssemblyContext(two))); onto.setAsRigidJointMotion(); root.joints.add(onto)"#,
    );
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let mut wrong = String::new();
    let lies = |headless: Headless| {
        let host: Arc<dyn Host> = Arc::new(headless);
        let mut all = execute(&host, Job::Script("return ma.construction()"), &Options::default());
        all["result"].take()
    };
    let there = there.model();
    let mut agree = |what: &str, other: &Model, model: &Model| {
        let both = |model: &Model| {
            json!([lies(Headless::new(model.clone(), false)), facts(Headless::new(model.clone(), false))])
        };
        compare(what, &both(other), &both(model), 1e-9, &mut wrong);
    };
    agree("push", &there, &model);

    let pull = builtins::find("pull").expect("pull is a built-in script");
    let host: Arc<dyn Host> = Arc::new(Headless::new(there.clone(), false));
    let mut report = execute(&host, Job::Builtin(pull), &Options::default());
    let said = &report["result"];
    assert_eq!((&report["error"], &said["beyond"], &said["notes"]), (&json!(null), &json!([]), &json!([])));
    let (back, notes) = Model::from_outline(&report["result"]["outline"].take()).expect("the outline reads");
    assert_eq!(notes, Vec::<String>::new());
    agree("pull", &back, &there);

    // Each component counts its own.
    let host: Arc<dyn Host> = Arc::new(Headless::new(back, false));
    let script = "return [root, root.occurrences.item(1).component].map((own) => { const i = own.constructionPoints.createInput()
        i.setByPoint(own.sketches.add(own.xYConstructionPlane).originPoint); return own.constructionPoints.add(i).name })";
    let mut report =
        execute(&host, Job::Script(script), &Options { project: Some(std::env::temp_dir()), ..Options::default() });
    assert_eq!(report["result"].take(), json!(["Point1", "Point3"]), "{report}");
    assert!(wrong.is_empty(), "{wrong}");
}

/// The origin of a sketch goes to the middle of a face that turns. A new sketch has it elsewhere, so what is
/// drawn from the old one needs a point that stays there.
#[test]
fn a_sketch_with_its_origin_elsewhere_is_pushed_with_it() {
    let model = build(
        r#"const s = sketch(); rect(s, 1, 1, 4, 3)
        const input = root.features.extrudeFeatures.createInput(prof(s), NEW), D = F.ExtentDirections.PositiveExtentDirection
        input.setOneSideExtent(F.DistanceExtentDefinition.create(value("20 mm")), D, value("0 deg"))
        const e = root.features.extrudeFeatures.add(input), t = root.sketches.addWithoutEdges(flat(e.bodies.item(0), "x", true))
        t.sketchCurves.sketchCircles.addByCenterRadius(t.originPoint, 0.1)
        e.taperAngleOne.expression = "10 deg"; extrude(prof(t), "2 mm")"#,
    );
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let seen = |headless: Headless| {
        let host: Arc<dyn Host> = Arc::new(headless);
        let script =
            "const p = root.sketches.item(1).sketchCurves.sketchCircles.item(0).centerSketchPoint, c = p.worldGeometry
            return [[c.x, c.y, c.z], p.isFixed || p.equals(root.sketches.item(1).originPoint)]";
        execute(&host, Job::Script(script), &Options::default())["result"].take()
    };
    let mut wrong = String::new();
    compare("centre", &seen(there), &seen(Headless::new(model, false)), 1e-9, &mut wrong);
    assert!(wrong.is_empty(), "{wrong}");
}

/// A row of two, for the tests of which way it goes.
const ROW: &str = r#"
    const rows = root.features.rectangularPatternFeatures, X = root.xConstructionAxis, Y = root.yConstructionAxis
    const row = (b, along, distance, second) => {
        const input = rows.createInput(collection([b]), along, value("2"), value(distance), F.PatternDistanceType.SpacingPatternDistanceType)
        if (second) input.setDirectionTwo(second, value("2"), value("70 mm"))
        return rows.add(input)
    }
    const edge = (b, x, y, z) => b.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
"#;

fn ways(doc: &Document) -> Vec<Way> {
    let patterns = doc.timeline.iter().filter_map(|f| if let What::Rectangular(p) = &f.what { Some(p) } else { None });
    patterns.flat_map(|p| std::iter::once(&p.one).chain(&p.two)).map(|row| row.way.clone()).collect()
}

/// The design as one from before would have it: its rows go as their lines and edges are drawn.
fn older(model: &Model) -> Model {
    let mut doc = model.doc.clone();
    for feature in &mut doc.timeline {
        if let What::Rectangular(p) = &mut feature.what {
            p.one.way = Way::Drawn;
            p.two.iter_mut().for_each(|row| row.way = Way::Drawn);
        }
    }
    Model::new(doc).unwrap()
}

fn differs(there: Headless, here: &Model) -> String {
    let mut wrong = String::new();
    let here = facts(Headless::new(Model::new(here.doc.clone()).unwrap(), false));
    compare("bodies", &facts(there)["bodies"], &here["bodies"], 1e-9, &mut wrong);
    wrong
}

fn notes(report: &Value) -> Vec<String> {
    let notes = report["result"]["notes"].as_array().unwrap_or_else(|| panic!("{report:#}"));
    notes.iter().map(|note| note.as_str().unwrap_or_default().to_owned()).collect()
}

/// A pattern of an older document can go the other way in Fusion, and still comes to the same bodies there.
#[test]
fn a_pattern_goes_the_same_way_in_the_other_program() {
    let model = build(&format!(
        r#"{ROW}
        const b = box(0, 0, 1, 1, "10 mm").bodies.item(0), s = sketch(), l = line(s, point(8, 5, 0), point(5, 5, 0))
        row(b, edge(b, 0.5, 1, 1), "20 mm"); row(b, l, "30 mm", Y)"#
    ));
    assert_eq!(ways(&model.doc), [Way::Fusion, Way::Fusion, Way::Drawn]);
    let older = older(&model);
    let (report, there) = pushed(&older);
    assert_eq!(differs(there, &older), "");
    let told = notes(&report);
    assert!(
        told.len() == 2 && told[0].starts_with("R-Pattern1: along the same line or edge Fusion goes the other way")
    );
}

/// One that is suppressed is looked at as well, for when it no longer is.
#[test]
fn a_suppressed_pattern_goes_the_same_way_in_the_other_program() {
    let model = build(&format!(
        r#"{ROW}
        const first = box(0, 0, 1, 1, "10 mm"), b = first.bodies.item(0), s = sketch(), l = line(s, point(8, 5, 0), point(5, 5, 0))
        row(b, l, "30 mm", Y).isSuppressed = true"#
    ));
    let here = older(&model);
    let (report, there) = pushed(&here);
    assert!(notes(&report)[0].contains("Fusion goes the other way"), "{report:#}");
    let wake = |doc: &Document| {
        let mut doc = doc.clone();
        doc.timeline.iter_mut().for_each(|f| f.suppressed = false);
        Model::new(doc).unwrap()
    };
    let there = Headless::new(wake(&there.model().doc), false);
    assert_eq!(differs(there, &wake(&here.doc)), "");

    // The sketch with that line as well: nobody can tell.
    let mut outline = here.outline();
    let mut doc = here.doc;
    doc.timeline[2].suppressed = true;
    let told = Model::new(doc).unwrap().outline()["timeline"][3]["one"]["course"].take();
    assert_eq!(told, json!({ "unseen": true }));
    outline["timeline"][3]["one"]["course"] = told;
    let (report, _) = push(&outline);
    assert!(notes(&report)[0].contains("nobody looked which way Fusion goes"), "{report:#}");
}

/// A name keeps its meaning for all that is made with it when the distance that has it is turned round.
#[test]
fn a_distance_that_is_turned_round_leaves_what_uses_its_name() {
    let script = |name: &str, used: &str| {
        format!(
            r#"{ROW}
            const b = box(0, 0, 1, 1, "10 mm").bodies.item(0), s = sketch(), l = line(s, point(8, 5, 0), point(5, 5, 0))
            design.userParameters.add("wide", value("15 mm"), "mm", "")
            const made = row(b, l, "wide * 2", Y); made.distanceOne.name = "{name}"
            box(20, 20, 21, 21, "{used}")"#
        )
    };
    // Fusion gives its own names like `d12`, and a parameter may have one as well.
    for name in ["gap", "d12"] {
        let here = older(&build(&script(name, &format!("{name} / 2"))));
        let (report, there) = pushed(&here);
        assert!(notes(&report)[0].contains(&format!("'{name}' is a parameter there")), "{report:#}");
        let doc = there.model().doc;
        let gap = doc.parameters.iter().find(|p| p.name == name).unwrap();
        assert_eq!(gap.expression, "wide * 2");
        assert_eq!(differs(there, &here), "");
        let mut wider = doc;
        wider.parameters[0].expression = "20 mm".into();
        let mut same = here.doc.clone();
        same.parameters[0].expression = "20 mm".into();
        assert_eq!(differs(Headless::new(Model::new(wider).unwrap(), false), &Model::new(same).unwrap()), "");
    }

    let (report, there) = pushed(&older(&build(&script("gap", "10 mm"))));
    assert!(!notes(&report)[0].contains("is a parameter there"), "{report:#}");
    assert_eq!(there.model().doc.parameters.len(), 1);
}

/// An edge that is no longer there is told by where it was, with the pattern that goes along it.
#[test]
fn a_push_tells_which_edge_of_a_suppressed_pattern_is_gone() {
    let model = build(&format!(
        r#"{ROW}
        const b = box(0, 0, 1, 1, "10 mm").bodies.item(0), other = box(0, 5, 2, 7, "10 mm")
        row(b, edge(other.bodies.item(0), 1, 7, 1), "20 mm").isSuppressed = true"#
    ));
    let mut doc = model.doc.clone();
    doc.timeline[3].suppressed = true;
    let (report, _) = push(&Model::new(doc).unwrap().outline());
    let why = report["error"]["message"].as_str().unwrap_or_else(|| panic!("{report:#}"));
    assert!(why.contains("R-Pattern1") && why.contains("there is no edge at (10.000,70.000,10.000) mm"), "{why}");
}

/// Of two rows it can be known of one which way it goes in Fusion, and of the other not.
#[test]
fn a_push_tells_which_row_nobody_knows_the_way_of() {
    let model = build(&format!(
        r#"{ROW}
        const b = box(-2, 1, 2, 2, "10 mm").bodies.item(0), s = sketch(), l = line(s, point(0, 9, 0), point(0, 5, 0))
        row(b, X, "50 mm", l)"#
    ));
    let mut doc = model.doc.clone();
    let What::Rectangular(p) = &mut doc.timeline[3].what else { panic!("no pattern") };
    p.one.way = Way::Fusion;
    p.one.axis =
        serde_json::from_value(json!({ "edge": { "between": ["f2:side:f1.c3", "f2:end"], "at": [0, 2, 1] } })).unwrap();
    // As a new one it is left out, and its row along the line is no help.
    let halfway = Model::new(doc).unwrap();
    assert_eq!(halfway.first_issue().map(|why| why.code), Some("NEEDS_FUSION"));
    let outline = older(&halfway).outline();
    let against = ["one", "two"].map(|row| outline["timeline"][3][row]["course"]["against"].clone());
    assert_eq!(against, [Value::Null, json!(true)]);
    // Mahito can only play Fusion where it knows the way itself.
    let mut known = older(&model).outline();
    known["timeline"][3]["one"]["course"] = outline["timeline"][3]["one"]["course"].clone();
    let told = notes(&push(&known).0);
    assert!(told.len() == 2 && told[0].contains("Fusion goes the other way"), "{told:?}");
    assert!(told[1].contains("Mahito does not know which way Fusion goes along its edge"), "{told:?}");
}

/// What a pull reads of a design whose last pattern goes along the edge at `at`, with these ways of its rows.
fn read_along(script: &str, at: [f64; 3], reads: &[Value]) -> Value {
    let mut outline = build(&format!("{ROW}{script}")).outline();
    let last = outline["timeline"].as_array().unwrap().len() - 1;
    for (row, way) in ["one", "two"].iter().zip(reads) {
        outline["timeline"][last][row]["way"] = way.clone();
    }
    outline["timeline"][last]["one"]["axis"] = json!({ "edge": { "between": ["", ""], "at": at } });
    outline
}

/// What Fusion says of an edge counts, whether Mahito has a rule for it or not.
#[test]
fn a_pull_keeps_to_the_way_that_it_read() {
    let outline = read_along;
    let along = |v: [f64; 3]| json!({ "read": v });
    let is_read = |doc: &Document| ways(doc).iter().all(|way| matches!(way, Way::Read(_)));
    // One of a hole.
    let hole = r#"box(0, 0, 4, 4, "10 mm"); box(1, 1, 2, 2, "10 mm", CUT); row(root.bRepBodies.item(0), root.zConstructionAxis, "20 mm")"#;
    for z in [1.0, -1.0] {
        let way = [0.0, 0.0, z];
        let (back, notes) = Model::from_outline(&outline(hole, [1.0, 1.0, 0.5], &[along(way)])).unwrap();
        assert!(notes.is_empty() && is_read(&back.doc), "{notes:?}");
        assert!((back.bodies()[1].brep().centre.z - (0.5 + 2.0 * z)).abs() < 1e-9);
    }
    assert!(
        Model::from_outline(&outline(hole, [1.0, 1.0, 0.5], &[json!("fusion")]))
            .is_err_and(|why| why.message.contains("along an axis or a line of a sketch"))
    );
    // One that there is a rule for: it goes on from there only if it says the same.
    let plain = r#"row(box(0, 0, 4, 4, "10 mm").bodies.item(0), X, "50 mm")"#;
    let (back, notes) = Model::from_outline(&outline(plain, [2.0, 4.0, 1.0], &[along([1.0, 0.0, 0.0])])).unwrap();
    assert_eq!((notes, ways(&back.doc)), (vec![], vec![Way::Fusion]));
    let (back, notes) = Model::from_outline(&outline(plain, [2.0, 4.0, 1.0], &[along([-1.0, 0.0, 0.0])])).unwrap();
    assert!(is_read(&back.doc));
    assert!(notes.len() == 1 && notes[0].contains("Fusion goes the other way than Mahito would"), "{notes:?}");
    for model in [Model::new(back.doc.clone()).unwrap(), back] {
        assert!((model.bodies()[1].brep().centre.x + 3.0).abs() < 1e-9);
    }
    // Two rows that never cross each go as was read of their own.
    let side = r#"box(0, 0, 4, 4, "10 mm"); box(1, 1, 2, 2, "10 mm", CUT); row(root.bRepBodies.item(0), root.zConstructionAxis, "20 mm", root.zConstructionAxis)"#;
    let mut both = outline(side, [1.0, 1.0, 0.5], &[along([0.0, 0.0, -1.0]), along([0.0, 0.0, 1.0])]);
    let edge = both["timeline"][4]["one"]["axis"].clone();
    both["timeline"][4]["two"]["axis"] = edge;
    both["timeline"][4]["two"]["axis"]["edge"]["at"] = json!([2, 2, 0.5]);
    let (back, notes) = Model::from_outline(&both).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    assert!(is_read(&back.doc));
    let mut high: Vec<f64> = back.bodies().iter().map(|b| b.brep().centre.z.round()).collect();
    high.sort_by(f64::total_cmp);
    assert_eq!(high.len(), 4);
}

/// Makes three changes one after the other in every order, and shows the model after each, once going on with it and
/// once with what it is when closed and opened. Then it undoes and redoes them all, which opens what was kept.
fn in_every_order(model: &Model, changes: [&str; 3], look: &mut dyn FnMut(&Model, &[usize])) {
    let open = |text: &str| Model::new(Document::from_json(text).unwrap()).unwrap();
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        let (mut on, mut steps) = (model.clone(), vec![model.doc.to_json()]);
        for (i, change) in order.iter().enumerate() {
            on = run(on, changes[*change]);
            let opened = run(open(&steps[i]), changes[*change]);
            look(&on, &order[..=i]);
            look(&opened, &order[..=i]);
            steps.push(opened.doc.to_json());
        }
        for i in [2, 1, 0, 1, 2, 3] {
            look(&open(&steps[i]), &order[..i]);
        }
    }
}

const SET: &str = "const set = (name, to) => { design.userParameters.itemByName(name).expression = to };";

/// A way that a pull has read turns along with its body, however far that turns at once.
#[test]
fn a_way_that_was_read_turns_with_its_edge() {
    let turned = r#"
        const user = design.userParameters, all = (s) => [s.sketchCurves.sketchLines, s.geometricConstraints, s.sketchDimensions]
        for (const [name, to, unit] of [["a", "20 deg", "deg"], ["t", "5 deg", "deg"], ["h", "10 mm", "mm"]]) user.add(name, value(to), unit, "")
        const s = sketch(), [L, G, D] = all(s), c = Math.cos(Math.PI / 9), q = Math.sin(Math.PI / 9)
        const at = (u, v) => point(u * c - v * q, u * q + v * c, 0), long = F.DimensionOrientations.AlignedDimensionOrientation
        const one = L.addByTwoPoints(at(0, 0), at(4, 0)), two = L.addByTwoPoints(one.endSketchPoint, at(4, 2))
        const three = L.addByTwoPoints(two.endSketchPoint, at(0, 2)), four = L.addByTwoPoints(three.endSketchPoint, one.startSketchPoint)
        G.addCoincident(one.startSketchPoint, s.originPoint); G.addPerpendicular(one, two); G.addPerpendicular(two, three); G.addPerpendicular(three, four)
        const base = L.addByTwoPoints(s.originPoint, point(6, 0, 0)); base.isConstruction = true; G.addHorizontal(base)
        D.addDistanceDimension(one.startSketchPoint, one.endSketchPoint, long, point(1, -1, 0)).parameter.expression = "40 mm"
        D.addDistanceDimension(two.startSketchPoint, two.endSketchPoint, long, point(5, 1, 0)).parameter.expression = "20 mm"
        D.addAngularDimension(base, one, point(3, 0.5, 0)).parameter.expression = "a"
        const input = root.features.extrudeFeatures.createInput(prof(s), NEW)
        input.setDistanceExtent(false, value("h")); input.taperAngle = value("t"); root.features.extrudeFeatures.add(input)
        row(box(50, 10, 51, 11, "10 mm").bodies.item(0), X, "30 mm")"#;
    let (s, c) = 20f64.to_radians().sin_cos();
    for sign in [1.0, -1.0] {
        let way = json!({ "read": [4.0 * c * sign, 4.0 * s * sign, 0.0] });
        let outline = read_along(turned, [2.0 * c - 2.0 * s, 2.0 * s + 2.0 * c, 0.0], &[way]);
        let (model, notes) = Model::from_outline(&outline).unwrap();
        assert_eq!(notes, Vec::<String>::new());
        let copy = |model: &Model| {
            assert_eq!(model.first_issue(), None);
            let at = model.bodies()[2].brep().centre;
            [at.x - 50.5, at.y - 10.5]
        };
        let angles = [90.0, 160.0, 175.0];
        let turns = angles.map(|a| format!("{SET} set('a', '{a} deg')"));
        in_every_order(&model, turns.each_ref().map(|s| &**s), &mut |model, done| {
            let (s, c) = done.last().map_or(20f64, |i| angles[*i]).to_radians().sin_cos();
            let [x, y] = copy(model);
            assert!((x - 3.0 * c * sign).abs() < 1e-6 && (y - 3.0 * s * sign).abs() < 1e-6, "{done:?}: {x} {y}");
        });
        // And with changes that turn the faces at the edge over.
        let mut seen: [Option<[f64; 2]>; 8] = [None; 8];
        let others = ["set('a', '160 deg')", "set('t', '-5 deg')", "set('h', '-10 mm')"].map(|s| format!("{SET} {s}"));
        in_every_order(&model, others.each_ref().map(|s| &**s), &mut |model, done| {
            let [x, y] = copy(model);
            let [p, q] = *seen[done.iter().map(|i| 1 << i).sum::<usize>()].get_or_insert([x, y]);
            assert!((x - p).abs() < 1e-6 && (y - q).abs() < 1e-6, "{done:?}: {x} {y}, not {p} {q}");
        });
    }
}

/// While another direction crosses its edge the rule is not asked, so what a pull has read still counts afterwards.
#[test]
fn a_way_that_was_read_is_kept_while_another_crosses_it() {
    let crossed = r#"
        box(0, 0, 4, 4, "10 mm"); box(1, 1, 2, 2, "10 mm", CUT)
        const s = sketch(), l = line(s, point(-3, 20, 0), point(1, 25, 0))
        design.userParameters.add("high", value("10 mm"), "mm", "")
        row(box(50, 10, 51, 11, "high").bodies.item(0), X, "30 mm", l)"#;
    let to = |y: f64| {
        format!(
            "const p = root.sketches.item(2).sketchCurves.sketchLines.item(0).endSketchPoint; \
             p.move(C.Vector3D.create(0, {y} - p.geometry.y, 0))"
        )
    };
    let [level, other, high] = [to(20.0), to(22.0), format!("{SET} set('high', '20 mm')")];
    // On the first the rule goes to the right, and of the second it knows nothing.
    for (at, ways) in [([2.0, 4.0, 1.0], &[-1.0][..]), ([1.5, 1.0, 0.0], &[1.0, -1.0])] {
        for &x in ways {
            let outline = read_along(crossed, at, &[json!({ "read": [x, 0.0, 0.0] }), json!("fusion")]);
            let (model, notes) = Model::from_outline(&outline).unwrap();
            assert_eq!(notes, Vec::<String>::new());
            in_every_order(&model, [&level, &other, &high], &mut |model, done| {
                assert_eq!(model.first_issue(), None, "{at:?} {done:?}");
                let moved = model.bodies()[2].brep().centre.x - 50.5;
                // The line lies to the left of the middle of the edge, so crossed it goes to the right.
                let wanted = if done.iter().rfind(|i| **i < 2) == Some(&0) { 3.0 * x } else { 3.0 };
                assert!((moved - wanted).abs() < 1e-9, "{at:?} {x} {done:?}: {moved}");
            });
        }
    }
}

/// In Fusion an original can be let go after its copies were made, and they stay as they were.
#[test]
fn a_pull_takes_no_copies_that_are_grounded_otherwise() {
    let pull = builtins::find("pull").expect("pull is a built-in script").source;
    let host: Arc<dyn Host> = Arc::new(Headless::new(
        build(
            r#"const part = root.occurrences.addNewComponent(C.Matrix3D.create()), own = part.component, s = own.sketches.add(own.xYConstructionPlane)
            rect(s, 0, 0, 1, 1); own.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW)
            const all = root.features.circularPatternFeatures; all.add(all.createInput(collection([part]), root.zConstructionAxis))"#,
        ),
        false,
    ));
    let same = "e.isGroundToParent === o.isGroundToParent";
    assert_eq!(pull.matches(same).count(), 1);
    for (source, beyond) in [
        (pull.to_owned(), json!([])),
        (
            pull.replace(same, "e.isGroundToParent !== o.isGroundToParent"),
            json!(["C-Pattern1: copies that are not grounded to their parent as their original is"]),
        ),
    ] {
        let code = format!("{AS_FUSION}\n return ((design) => ({source})())(asFusion({{}}))");
        let report = execute(&host, Job::Script(&code), &Options::default());
        assert_eq!(report["result"]["beyond"], beyond, "{report:#}");
    }
}

/// Which copies are left out is told to the pattern once it is there, and the timeline goes on after that.
#[test]
fn a_pattern_leaves_out_the_same_copies_in_the_other_program() {
    let model = build(
        r#"
        const rows = root.features.rectangularPatternFeatures, spacing = F.PatternDistanceType.SpacingPatternDistanceType
        const row = (x, set) => { const i = rows.createInput(collection([box(x, 0, x + 1, 1, "10 mm").bodies.item(0)]), root.xConstructionAxis, value("4"), value("20 mm"), spacing); set(i); return rows.add(i) }
        const f = row(0, (i) => i.setDirectionTwo(root.yConstructionAxis, value("2"), value("30 mm")))
        f.timelineObject.rollTo(true); f.suppressedElementsIds = [1, 6, 7]; design.timeline.moveToEnd()
        row(40, (i) => { i.setDirectionTwo(root.yConstructionAxis, value("2"), value("30 mm")); i.isSymmetricInDirectionOne = i.isSymmetricInDirectionTwo = true })
        f.quantityOne.expression = "3"
        const without = (made, ids) => { made.timelineObject.rollTo(true); made.suppressedElementsIds = ids; design.timeline.moveToEnd() }
        without(rows.item(1), [0, 7])
        const all = root.features.circularPatternFeatures, turn = (x, both) => { const i = all.createInput(collection([box(x, 0, x + 1, 1, "10 mm").bodies.item(0)]), root.zConstructionAxis); i.quantity = value("6"); i.isSymmetric = both; return all.add(i) }
        without(turn(100, false), [1, 4]); without(turn(120, true), [0, 5])"#,
    );
    let (report, there) = pushed(&model);
    let there = there.model();
    let patterns = |doc: &Document| -> Vec<Value> {
        let all = doc.timeline.iter().filter(|f| matches!(f.what, What::Rectangular(_) | What::Circular(_)));
        all.map(|f| serde_json::to_value(&f.what).unwrap()).collect()
    };
    let mut kept = patterns(&model.doc);
    assert_eq!(kept[0]["without"], json!([[1, 0], [2, 1], [3, 1]]));
    assert_eq!(kept[1]["two"]["symmetric"], json!(true));
    let left_out = [1, 2, 3].map(|i| kept[i]["without"].clone());
    assert_eq!(left_out, [json!([[-1, 0], [2, 1]]), json!([1, 4]), json!([-3, 2])]);
    // The one that is not there now cannot be told.
    kept[0]["without"] = json!([[1, 0], [2, 1]]);
    let notes = report["result"]["notes"].as_array().unwrap();
    assert!(notes.len() == 1 && notes[0].as_str().unwrap().contains("copies that it does not have now"), "{notes:?}");
    assert_eq!(patterns(&there.doc), kept);
    let mut wrong = String::new();
    let seen = |model: Model| facts(Headless::new(model, false))["bodies"].take();
    compare("bodies", &seen(there), &seen(model), 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// Fusion can also move what the original made, which differs wherever the material does.
#[test]
fn a_pull_takes_no_copies_that_are_not_made_anew() {
    let pull = builtins::find("pull").expect("pull is a built-in script").source;
    let how = r#"read(feature, "patternComputeOption")"#;
    assert_eq!(pull.matches(how).count(), 1);
    let host: Arc<dyn Host> = Arc::new(Headless::new(
        build(
            r#"
            const f = box(0, 0, 1, 1, "10 mm"), all = root.features.mirrorFeatures
            for (const what of [f, f.bodies.item(0)]) all.add(all.createInput(collection([what]), root.yZConstructionPlane))"#,
        ),
        false,
    ));
    for (option, beyond) in [
        ("Optimized", json!(["Mirror1: a mirror feature computed as optimized"])),
        ("Identical", json!(["Mirror1: a mirror feature computed as identical"])),
        ("Adjust", json!([])),
    ] {
        let source = pull.replace(how, &format!("F.PatternComputeOptions.{option}PatternCompute"));
        let code = format!("{AS_FUSION}\n return ((design) => ({source})())(asFusion({{}}))");
        let report = execute(&host, Job::Script(&code), &Options::default());
        assert_eq!(report["result"]["beyond"], beyond, "{report:#}");
    }
}

/// Whatever a pattern or a mirror repeats, and wherever it puts it, comes back as it was.
#[test]
fn patterns_and_mirrors_go_there_and_back() {
    let model = build(
        r#"
        const { pathPatternFeatures: paths, rectangularPatternFeatures: rows, mirrorFeatures: mirrors } = root.features
        const { SpacingPatternDistanceType: STEP, ExtentPatternDistanceType: WHOLE } = F.PatternDistanceType
        const cube = (x, y) => box(x, y, x + 1, y + 1, "10 mm")
        const follow = (what, curve, distance, type, set) => { const i = paths.createInput(collection([what]), root.features.createPath(curve, true), value("4"), value(distance), type); set(i); return paths.add(i) }
        const s = sketch(), first = line(s, point(0, 0, 0), point(4, 0, 0)); line(s, first.endSketchPoint, point(4, 3, 0))
        follow(cube(0, 0).bodies.item(0), first, "20 mm", STEP, (i) => { i.isOrientationAlongPath = true })
        follow(cube(0, 20).bodies.item(0), turning(sketch(), point(-5, 20.5, 0), point(0.5, 20.5, 0), 1), "50 mm", WHOLE, (i) => { i.isSymmetric = true })
        const bar = box(20, 0, 40, 1, "10 mm").bodies.item(0), boss = box(21, 0, 22, 1, "20 mm", JOIN)
        const round = fillet([bar.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(21, 0, 1.5)) < 1e-6)], "2 mm")
        const i = rows.createInput(collection([boss, round]), root.xConstructionAxis, value("3"), value("40 mm"), STEP); i.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); rows.add(i)
        follow(cube(39, 5).bodies.item(0), bar.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(30, 1, 0)) < 1e-6), "30 mm", STEP, () => {})
        const o = root.occurrences.addNewComponent(C.Matrix3D.create()), own = o.component.sketches.add(o.component.xYConstructionPlane)
        own.sketchCurves.sketchCircles.addByCenterRadius(point(0, 40, 0), 1); o.component.features.extrudeFeatures.addSimple(own.profiles.item(0), value("10 mm"), NEW)
        const parts = rows.createInput(collection([o]), root.xConstructionAxis, value("2"), value("40 mm"), STEP); parts.setDirectionTwo(root.yConstructionAxis, value("1"), value("0 mm")); rows.add(parts)
        const half = mirrors.createInput(collection([box(50, 0, 52, 1, "10 mm").bodies.item(0)]), flat(root.bRepBodies.item(root.bRepBodies.count - 1), "x", true)); half.isCombine = true; mirrors.add(half)"#,
    );
    let repeats = |doc: &Document| -> Vec<Value> {
        let mut all: Vec<Value> = doc.timeline.iter().map(|f| serde_json::to_value(&f.what).unwrap()).collect();
        all.retain(|what| what["what"].is_object());
        // A pull numbers the curves of a sketch anew.
        let curves = all.iter_mut().filter_map(|what| what.get_mut("path")?.as_array_mut()).flatten();
        curves.filter_map(|r| r.get_mut("curve")).for_each(|curve| curve[1] = Value::Null);
        all
    };
    let (back, notes) = there_and_back(&model, "");
    assert_eq!(notes, json!([]));
    let (was, is) = (repeats(&model.doc), repeats(&back));
    assert_eq!(was.len(), 6);
    assert_eq!(is, was);
    assert_eq!(differs(Headless::new(Model::new(back).unwrap(), false), &model), "");
}

/// Fusion makes no pattern along a path of one, but one can become that.
#[test]
fn a_pattern_of_one_along_a_path_goes_there_and_back() {
    let model = build(
        r#"
        const all = root.features.pathPatternFeatures, path = root.features.createPath(line(sketch(), point(0, 0, 0), point(9, 0, 0)), true)
        const input = all.createInput(collection([box(0, 0, 1, 1, "10 mm").bodies.item(0)]), path, value("3"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
        all.add(input).quantity.expression = "1""#,
    );
    assert_eq!(model.bodies().len(), 1);
    let (back, notes) = there_and_back(&model, "");
    assert_eq!(notes, json!([]));
    assert_eq!(differs(Headless::new(Model::new(back).unwrap(), false), &model), "");
}

/// Where a closed path begins Fusion works out, and it can be told to go on from there. Only the copies tell.
#[test]
fn a_pattern_that_begins_elsewhere_on_a_closed_path_is_not_pulled() {
    let model = build(
        r#"
        const all = root.features.pathPatternFeatures, path = root.features.createPath(circle(sketch(), 0, 0, 3), true)
        all.add(all.createInput(collection([box(-0.5, 2.5, 0.5, 3.5, "10 mm").bodies.item(0)]), path, value("3"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType))"#,
    );
    let (pull, begins) =
        (builtins::find("pull").expect("pull is a built-in script").source, r#"read(f, "startPoint") ?? 0"#);
    assert_eq!(pull.matches(begins).count(), 1);
    let code = format!("{AS_FUSION}\n return ((design) => ({})())(asFusion({{}}))", pull.replace(begins, "0.25"));
    let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
    let mut outline = execute(&host, Job::Script(&code), &Options::default())["result"]["outline"].take();
    let (back, _) = Model::from_outline(&outline).unwrap();
    assert_eq!(differs(Headless::new(back, false), &model), "");

    let along = outline["timeline"].as_array_mut().unwrap().last_mut().unwrap();
    along["copies"][1]["centre"][0] = json!(1.14489);
    let why = Model::from_outline(&outline).unwrap_err();
    assert!(why.code == "NEEDS_FUSION" && why.message.contains("begins elsewhere on a closed path"), "{why:?}");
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

/// Between the joints, which go by whether a part is pinned at that moment.
#[test]
fn pins_are_pushed_to_where_they_changed() {
    let model = build(
        r#"const part = (x) => {
          const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0)
          const o = root.occurrences.addNewComponent(m), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return o }
        const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
        const join = (one, two) => { const i = root.joints.createInput(side(one, false), side(two, true)); i.setAsRigidJointMotion(); root.joints.add(i) }
        const [, a, b, c, d] = [-5, 0, 5, 10, 15].map(part)
        b.isGrounded = true; join(a, b); b.isGrounded = false; join(b, c); b.isGrounded = c.isGrounded = true; join(d, c); c.isGrounded = false
        // The only joint there was when it was pinned goes, and the one left is from before the part.
        const e = part(20); join(e, d); e.isGrounded = true; root.joints.item(3).deleteMe()"#,
    );
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let there = there.model();
    let (back, _) = Model::from_outline(&model.outline()).expect("the outline reads");
    let pins = |model: &Model| -> Vec<Vec<bool>> {
        let doc = &model.doc;
        let counts =
            |id: &str| (doc.position(id).unwrap() + 1..=doc.timeline.len()).map(|n| doc.pinned(id, n)).collect();
        let parts = doc.timeline.iter().filter(|f| matches!(f.what, What::Occurrence(_)));
        parts.map(|f| counts(&f.id)).collect()
    };
    assert_eq!((pins(&there), pins(&back)), (pins(&model), pins(&model)));
    let mut wrong = String::new();
    compare("pins", &facts(Headless::new(there, false)), &facts(Headless::new(model, false)), 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// Fusion adds no joint whose first part is pinned. It has one when the part is pinned before it afterwards.
#[test]
fn a_joint_with_its_first_part_pinned_is_pushed_and_pulled() {
    for (let_go, more) in [("", 1), ("b.isGrounded = false;", 0)] {
        let model = build(&format!(
            r#"const shift = (x) => {{ const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }}
            const part = (x) => {{
              const o = root.occurrences.addNewComponent(shift(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
              rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return o }}
            const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
            const join = (one, two) => {{
              const input = root.joints.createInput(side(one, false), side(two, true))
              input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); return root.joints.add(input) }}
            const [, a, b, c, d] = [-5, 0, 5, 10, 15].map(part)
            join(d, c).jointMotion.rotationValue = 0.5
            const j = join(b, a); j.jointMotion.rotationValue = 0.3; j.timelineObject.rollTo(true); b.isGrounded = true; design.timeline.moveToEnd(); {let_go}"#
        ));
        let pinned = |model: &Model| {
            let parts = model.doc.timeline.iter().filter(|f| matches!(f.what, What::Occurrence(_)));
            let joints = || model.doc.timeline.iter().enumerate().filter(|(_, f)| matches!(f.what, What::Joint(_)));
            let ends = || joints().map(|(i, _)| i).chain([model.doc.timeline.len()]);
            parts.map(|f| ends().map(|i| model.doc.pinned(&f.id, i)).collect()).collect::<Vec<Vec<bool>>>()
        };
        assert_eq!(pinned(&model)[2], [false, true, more == 1]);
        let (report, there) = pushed(&model);
        assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
        let host: Arc<dyn Host> = Arc::new(Headless::new(there.model(), false));
        let pull = builtins::find("pull").expect("pull is a built-in script");
        let report = execute(&host, Job::Builtin(pull), &Options::default());
        let (back, _) = Model::from_outline(&report["result"]["outline"]).expect("it is pulled");
        assert_eq!((pinned(&there.model()), pinned(&back)), (pinned(&model), pinned(&model)));
        for other in [there.model(), back] {
            let mut wrong = String::new();
            compare(
                "joint",
                &facts(Headless::new(other, false)),
                &facts(Headless::new(model.clone(), false)),
                1e-9,
                &mut wrong,
            );
            assert_eq!(wrong, "");
        }
    }
}

/// The parts of an older document stay where they were, though Fusion moves more of a chain that nothing holds when its
/// joints are driven. A push has them start elsewhere, to come to the same place.
#[test]
fn a_loose_chain_of_an_older_document_stays_where_it_is() {
    let new = build(include_str!("../../../parity/cases/joints_loose.js"));
    let mut doc = new.doc.clone();
    for feature in &mut doc.timeline {
        feature.otherwise = false;
        if let What::Joint(j) = &mut feature.what {
            assert!(std::mem::take(&mut j.carries));
        }
    }
    let old = Model::new(doc).unwrap();
    assert_eq!((format_of(&new), format_of(&old)), ("\"mahito\": 5,".into(), "\"mahito\": 1,".into()));
    let places = |model: &Model| -> Vec<_> {
        let parts = model.doc.timeline.iter().filter(|f| matches!(f.what, What::Occurrence(_)));
        parts.map(|f| model.place(&f.id)).collect()
    };
    let (new, here) = (places(&new), places(&old));
    // The first rod, three chains of four, and of the fourth its third rod, which 0.1.4 left in its place.
    assert!((here[15].o.y, new[15].o.y) == (120.0, 120.4), "{:?} {:?}", here[15], new[15]);
    let same = |there: &[mahito_kernel::Frame]| {
        here.len() == there.len() && here.iter().zip(there).all(|(a, b)| a.near(b, 1e-9))
    };
    assert!(!same(&new));
    let (report, there) = pushed(&old);
    let told = notes(&report);
    assert!(told.len() == 1 && told[0].contains("put somewhere else at first"), "{told:?}");
    let (back, _) = Model::from_outline(&old.outline()).expect("the outline reads");
    assert!(same(&places(&there.model())) && same(&places(&back)));
}

/// Rods in a row behind a part that is grounded, and a slider along Y between two of them.
const RODS: &str = r#"
    const at = (n) => root.occurrences.item(n), joint = (n) => root.joints.item(n), ys = () => root.occurrences.toArray().slice(1).map((o) => Math.round(o.transform2.translation.y * 1e6) / 1e6 + 0)
    const part = () => { const m = C.Matrix3D.create(), n = root.occurrences.count; m.translation = vector(10 * n, 0, 0); const o = root.occurrences.addNewComponent(m), s = o.component.sketches.add(o.component.xYConstructionPlane); circle(s, 0, 0, 1); o.component.features.extrudeFeatures.addSimple(s.profiles.item(0), value("20 mm"), NEW); return o }
    const rim = (o, high) => F.JointGeometry.createByCurve(o.component.bRepBodies.item(0).edges.toArray().find((e) => e.pointOnEdge.z > 1 === high).createForAssemblyContext(o), F.JointKeyPointTypes.CenterKeyPoint)
    const join = (one, two, to = 0, angle = "20 deg", turns = false) => { const i = root.joints.createInput(rim(at(one), false), rim(at(two), turns)); i.angle = value(angle); if (turns) i.setAsRevoluteJointMotion(F.JointDirections.XAxisJointDirection); else { i.setAsSliderJointMotion(F.JointDirections.YAxisJointDirection); i.jointMotion.slideValue = to } return root.joints.add(i) }
    const drive = (...to) => to.forEach((v, n) => { const m = joint(n).jointMotion; m[m.objectType.includes("Slider") ? "slideValue" : "rotationValue"] = v })
    const rods = (n) => { root.occurrences.addNewComponent(C.Matrix3D.create()); for (let i = 0; i < n; i += 1) part() }"#;

/// How far the rods are along Y, once a script has run in a document.
fn rods(model: Model, script: &str) -> (Model, Value) {
    let model = run(model, &format!("{RODS}\n{script}"));
    let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
    let report = execute(
        &host,
        Job::Script(&format!("{}\n{RODS}\nreturn ys()", include_str!("../../../parity/lib.js"))),
        &Options::default(),
    );
    (model, report["result"].clone())
}

/// As Mahito 0.1.4 left it.
fn older_rods(script: &str) -> Model {
    let mut doc = build(&format!("{RODS}\n{script}")).doc;
    for feature in &mut doc.timeline {
        feature.otherwise = false;
        if let What::Joint(j) = &mut feature.what {
            j.carries = false;
        }
    }
    Model::new(doc).unwrap()
}

fn format_of(model: &Model) -> String {
    model.doc.to_json().lines().nth(1).unwrap().trim().to_owned()
}

/// A part that is pinned or moved, a joint that is added to an older chain or one that is driven moves what it does in
/// Fusion and nothing else, and a push brings all to the same places.
#[test]
fn a_loose_chain_goes_where_fusion_has_it_whatever_is_done_to_it() {
    let chain = "rods(3); join(2, 1); join(2, 3); drive(0.4, 0.3)";
    let free = "rods(4); join(2, 1); join(2, 3)";
    for (name, model, script, want) in [
        ("as it was", older_rods(chain), "", json!([-0.1, 0.3, 0])),
        ("pinned since", older_rods(chain), "part(); at(1).isGrounded = true", json!([-0.1, 0.3, 0, 0])),
        (
            "another joined to a pin",
            older_rods(chain),
            "part(); at(3).isGrounded = true; join(4, 3)",
            json!([-0.1, 0.3, 0, 0]),
        ),
        (
            "pinned before it is driven",
            older_rods("rods(3); join(2, 1); join(2, 3); at(1).isGrounded = true; drive(0.4, 0.3)"),
            "",
            json!([-0.1, 0.3, 0]),
        ),
        ("new", empty(), chain, json!([0.3, 0.7, 0.4])),
        ("new and pinned", empty(), &format!("{chain}; at(1).isGrounded = true"), json!([0.3, 0.7, 0.4])),
        (
            "let go",
            empty(),
            &format!("{chain}; at(1).isGrounded = true; at(1).isGrounded = false"),
            json!([0.3, 0.7, 0.4]),
        ),
        ("pinned later on", empty(), &format!("{chain}; part(); at(1).isGrounded = true"), json!([0.3, 0.7, 0.4, 0])),
        ("put where it is", empty(), &format!("{chain}; at(3).transform2 = at(3).transform2"), json!([0.3, 0.7, 0.4])),
        (
            "moved",
            empty(),
            &format!("{chain}; const m = at(3).transform2; m.translation = vector(30, 2, 0); at(3).transform2 = m"),
            json!([1.9, 2.3, 2]),
        ),
        ("mixed", older_rods(free), "part(); join(3, 4, 0.2); join(3, 5)", json!([0.2, 0.2, 0.2, 0, 0.2])),
        (
            "mixed, the older one driven",
            older_rods(free),
            "part(); join(3, 4, 0.2); join(3, 5); drive(0.5)",
            json!([-0.269846, 0.2, 0.2, 0, 0.2]),
        ),
        (
            "mixed, and back",
            older_rods(free),
            "part(); join(3, 4, 0.2); join(3, 5); drive(0.5); drive(0)",
            json!([0.2, 0.2, 0.2, 0, 0.2]),
        ),
        (
            "joined to an older one",
            older_rods("rods(4); join(4, 3)"),
            "join(2, 1); join(2, 3); drive(0.1, 0.5)",
            json!([0, 0.5, 0.5, 0.6]),
        ),
    ] {
        let (here, ys) = rods(model, script);
        assert_eq!(ys, want, "{name}");
        let (report, there) = pushed(&here);
        assert!(
            notes(&report)
                .iter()
                .all(|note| note.contains("somewhere else at first") || note.contains("where it is now")),
            "{name}: {report}"
        );
        assert_eq!(rods(there.model(), "").1, want, "{name}, pushed");
    }
    // Where it goes as it is given: it is as if nothing was done.
    let (model, _) = rods(empty(), chain);
    assert_eq!(rods(model.clone(), "at(3).transform2 = at(3).transform2").0.doc.to_json(), model.doc.to_json());
}

/// Where Fusion has rods that slide along Y when a push is done, by nothing but what it was asked: the first of a joint
/// goes to the second, unless it is pinned by then. Once all are joined the joints are driven in their order, with every
/// pin there is. Each moves the side of its first part, or that of the second if only the first is held.
fn pushed_rods(outline: &Value) -> Vec<f64> {
    let timeline = outline["timeline"].as_array().unwrap();
    let parts: Vec<&Value> = timeline.iter().filter(|f| f["type"] == "occurrence").skip(1).collect();
    let start = |f: &&Value| f.get("start").unwrap_or(&f["transform"])[7].as_f64().unwrap();
    let mut ys: Vec<f64> = parts.iter().map(start).collect();
    let after = |id: &Value| timeline.iter().position(|f| f["id"] == *id).unwrap();
    let pinned = |p: usize, count: usize| {
        let mut pins = parts[p]["pins"].as_array().into_iter().flatten();
        pins.rfind(|pin| after(&pin["after"]) < count).is_some_and(|pin| pin["on"] == true)
    };
    // All that the joints tie to a part, without one of them.
    let side = |joints: &[[usize; 2]], without: usize, p: usize| {
        let mut out = vec![p];
        for at in 0.. {
            let Some(&p) = out.get(at) else { break };
            for (_, ends) in joints.iter().enumerate().filter(|(n, ends)| *n != without && ends.contains(&p)) {
                out.extend(ends.iter().filter(|q| !out.contains(q)).copied().collect::<Vec<_>>());
            }
        }
        out
    };
    let (mut joints, mut driven) = (Vec::new(), Vec::new());
    for (i, f) in timeline.iter().enumerate().filter(|(_, f)| f["type"] == "joint") {
        let ends = ["one", "two"].map(|end| parts.iter().position(|p| p["id"] == f[end]["occurrence"]).unwrap());
        let [one, two] = ends.map(|p| side(&joints, usize::MAX, p));
        let held = |side: &[usize]| side.iter().any(|p| pinned(*p, i));
        let by = ys[ends[1]] - ys[ends[0]];
        let (goes, by) = if held(&one) && !held(&two) { (&two, -by) } else { (&one, by) };
        goes.iter().for_each(|p| ys[*p] += by);
        joints.push(ends);
        driven.push(f["motion"]["value"].as_f64().unwrap());
    }
    for (n, by) in driven.into_iter().enumerate().filter(|(_, by)| *by != 0.0) {
        let [one, two] = joints[n].map(|p| side(&joints, n, p));
        let held = |side: &[usize]| side.iter().any(|p| pinned(*p, usize::MAX));
        assert!(!held(&one) || !held(&two), "a joint is driven between two pins");
        let (goes, by) = if held(&one) { (&two, -by) } else { (&one, by) };
        goes.iter().for_each(|p| ys[*p] += by);
    }
    ys.into_iter().map(|y| (y * 1e6).round() / 1e6 + 0.0).collect()
}

/// A joint that is made later can bring a pin into a chain, and one of an older document heeds pins as well.
#[test]
fn a_push_brings_driven_rods_to_where_they_are() {
    let chain = "rods(4); join(2, 1, 0, '0 deg'); join(2, 3, 0, '0 deg'); join(4, 3, 0, '0 deg')";
    let straight = "rods(3); join(2, 1, 0, '0 deg'); join(2, 3, 0, '0 deg')";
    for (name, model, script, want) in [
        ("driven", empty(), format!("{chain}; drive(0.4, 0.3)"), vec![0.3, 0.7, 0.4, 0.4]),
        (
            "the last is pinned",
            empty(),
            format!("{chain}; drive(0, 0.4); at(4).isGrounded = true"),
            vec![0.4, 0.4, 0.0, 0.0],
        ),
        (
            "the last is pinned, and the root moves",
            empty(),
            format!("{chain}; drive(0.4); at(4).isGrounded = true"),
            vec![0.0, 0.4, 0.4, 0.4],
        ),
        (
            "the last was pinned",
            empty(),
            format!("{chain}; at(4).isGrounded = true; drive(0.4)"),
            vec![-0.4, 0.0, 0.0, 0.0],
        ),
        (
            "pinned in between",
            empty(),
            format!("{straight}; drive(0.4); at(2).isGrounded = true; part(); join(4, 3, 0.2, '0 deg')"),
            vec![0.0, 0.4, 0.4, 0.6],
        ),
        (
            "an older one",
            older_rods("rods(2); join(2, 1, 0, '0 deg')"),
            "at(2).isGrounded = true; drive(0.4)".to_owned(),
            vec![-0.4, 0.0],
        ),
        (
            "an older one without a pin",
            older_rods("rods(2); join(2, 1, 0, '0 deg')"),
            "drive(0.4)".to_owned(),
            vec![0.0, 0.4],
        ),
        (
            "an older chain",
            older_rods(chain),
            "drive(0.4, 0.3); at(1).isGrounded = true".to_owned(),
            vec![-0.1, 0.3, 0.0, 0.0],
        ),
        (
            "rolled back to before the pins",
            empty(),
            format!(
                "{straight}; part(); at(1).isGrounded = true; at(2).isGrounded = true; at(4).timelineObject.rollTo(true); drive(0.4); design.timeline.moveToEnd(); at(1).isGrounded = false"
            ),
            vec![0.0, 0.4, 0.4, 0.0],
        ),
    ] {
        let (here, ys) = rods(model, &script);
        let ys: Vec<f64> = ys.as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        assert_eq!(ys, want, "{name}");
        assert_eq!(pushed_rods(&here.outline()), want, "{name}, pushed");
    }
}

/// What Fusion has measured for rods that are pinned before or after they are joined, and driven once all that is done.
/// Any pin that is on holds its side then, and one that is set later moves nothing. What is driven back and what is pinned
/// last follow from that.
#[test]
fn a_joint_that_is_driven_heeds_every_pin_that_is_on() {
    let held = "nothing moves, and the value stays";
    for (name, script, ys, values, told) in [
        (
            "the side of the first is held",
            "rods(3); join(2, 1); join(2, 3); at(1).isGrounded = true; drive(0.4, 0.3)",
            json!([0, 0.4, 0.1]),
            json!([0.4, 0.3]),
            false,
        ),
        (
            held,
            "rods(4); join(2, 1, 0, '35 deg'); at(1).isGrounded = true; join(3, 2, 0, '35 deg'); at(3).isGrounded = true
             join(4, 3, 0, '35 deg'); drive(-0.5, -0.6, -0.2)",
            json!([0, 0, 0, -0.068404]),
            json!([0, 0, -0.2]),
            false,
        ),
        (
            "driven, pinned, and driven back",
            "rods(3); join(2, 1, 0, '0 deg'); drive(0.4); at(2).isGrounded = true; drive(0)",
            json!([0.4, 0.4, 0]),
            json!([0]),
            false,
        ),
        (
            "nothing moves either where a joint has a warning",
            "rods(5); at(3).isGrounded = true; join(4, 1, 0, '35 deg'); at(4).isGrounded = true; join(1, 3, 0, '0 deg')
             join(2, 1, 0, '35 deg'); at(2).isGrounded = true; join(5, 2, 0, '35 deg'); drive(-0.9, -0.7, -0.8, -1)",
            json!([0, 0, 0, 0, -0.819152]),
            json!([0, 0, 0, -1]),
            false,
        ),
        (
            "one with a warning is on a part that moves, which Fusion was not asked",
            "rods(3); join(2, 1, 0, '0 deg'); at(1).isGrounded = true; at(3).isGrounded = true; join(2, 3, 0, '0 deg')
             at(1).isGrounded = false; drive(0.4)",
            json!([0, 0.4, 0]),
            json!([0.4, 0]),
            true,
        ),
        (
            "what gave way is back where it was, and is not driven",
            "rods(3); join(2, 1, 0, '0 deg'); join(2, 3, 0, '0 deg'); at(1).isGrounded = true; at(3).isGrounded = true
             for (const to of [0.4, 0.1, 0]) drive(to)",
            json!([0, 0, 0]),
            json!([0, 0]),
            false,
        ),
        (
            "pinned once it was driven, and driven again",
            "rods(3); join(3, 1); join(3, 2); drive(0.8, -0.8); at(2).isGrounded = true; drive(-0.4)",
            json!([0.4, 0.8, 0]),
            json!([-0.4, -0.8]),
            false,
        ),
        (
            "one that turns gives way, and tells that from 0 to a whole turn",
            "rods(3); join(2, 1, 0, '35 deg', true); join(3, 1, 0, '0 deg', true); at(3).isGrounded = true
             at(2).isGrounded = true; drive(-0.9)",
            json!([1.567387, 0, 0]),
            json!([-0.90059, 5.382595]),
            false,
        ),
        (
            "driven before both its sides were pinned, which a push cannot do again",
            "rods(3); join(2, 1, 0, '35 deg'); join(3, 2); drive(0.4); at(1).isGrounded = true; at(2).isGrounded = true",
            json!([0, 0.4, 0.4]),
            json!([0.4, 0]),
            true,
        ),
        (
            "what is between two pins moves along, and the other joint gives way",
            "rods(5); join(5, 1, 0, '35 deg'); join(3, 1, 0, '0 deg'); join(2, 3); at(5).isGrounded = true
             join(4, 1, 0, '0 deg'); at(4).isGrounded = true; drive(0.9, 0.5, 0, 0.2)",
            json!([-0.2, 0.3, 0.3, 0, 0]),
            json!([0.2, 0.5, 0, 0.2]),
            false,
        ),
    ] {
        let (model, here) = rods(empty(), script);
        assert_eq!(here, ys, "{name}");
        let driven = model.doc.timeline.iter().filter_map(|f| match &f.what {
            What::Joint(j) => j.motion.value().map(|v| (v * 1e6).round() / 1e6 + 0.0),
            _ => None,
        });
        let wanted: Vec<f64> = values.as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        assert_eq!(driven.collect::<Vec<_>>(), wanted, "{name}");
        for on in ["true", "false"] {
            let (_, there) = rods(model.clone(), &format!("for (const n of [1, 2, 3]) at(n).isGrounded = {on}"));
            assert_eq!(there, ys, "{name}, pinned or let go: {on}");
        }
        let back = Model::from_outline(&pulled(&model)["result"]["outline"]).expect("it reads back").0;
        assert_eq!(rods(back, "").1, ys, "{name}, pulled");
        let (report, there) = pushed(&model);
        assert_eq!(rods(there.model(), "").1, ys, "{name}, pushed");
        let said = notes(&report).iter().any(|note| note.contains("does not know where Fusion puts them"));
        assert_eq!(said, told, "{name}: {report}");
    }
}

/// Of three joints in line between two pins, two can give way when the third is driven. In Fusion a part that hangs on
/// what moves came along or stayed.
#[test]
fn a_joint_is_not_driven_where_more_than_one_other_can_give_way() {
    for (chain, pins) in [
        ("rods(4); join(2, 1, 0, '0 deg'); join(3, 2, 0, '0 deg'); join(4, 3, 0, '0 deg')", [1, 4]),
        (
            "rods(5); join(1, 4, 0, '0 deg'); join(1, 3, 0, '0 deg', true); join(3, 2, 0, '0 deg')
             join(3, 5, 0, '0 deg')",
            [4, 5],
        ),
    ] {
        let pins = pins.map(|n| format!("; at({n}).isGrounded = true")).concat();
        let model = run(empty(), &format!("{RODS}\n{chain}{pins}"));
        let host: Arc<dyn Host> = Arc::new(Headless::new(model, false));
        let report = execute(&host, Job::Script(&format!("{RODS}\ndrive(0.1)")), &Options::default());
        assert_eq!(report["error"]["code"], "NEEDS_FUSION", "{chain}: {report}");
    }
}

/// What Fusion does with a loop when its joints are driven one after the other nobody has looked at. Of those parts it
/// says nothing else, also where they start elsewhere.
#[test]
fn a_push_tells_of_a_loose_loop_that_is_driven() {
    let ring = "rods(3); join(2, 1, 0.4, '0 deg'); join(2, 3, 0.4, '0 deg'); join(3, 1, 0, '0 deg')";
    for (name, model, script, told) in [
        ("older", older_rods(ring), "", true),
        ("new", empty(), ring, true),
        ("at rest", empty(), "rods(3); join(2, 1); join(2, 3); join(3, 1, 0, '0 deg')", false),
        ("grounded", empty(), &ring.replace("rods(3)", "rods(3); at(1).isGroundToParent = true"), false),
    ] {
        let (model, here) = rods(model, script);
        let (report, there) = pushed(&model);
        let said = notes(&report);
        assert_eq!(said.len(), usize::from(told), "{name}: {report}");
        assert!(said.iter().all(|note| note.contains("does not know where Fusion puts them")), "{name}: {report}");
        assert!(said.iter().all(|note| note.contains("close a loop")), "{name}: {report}");
        assert_eq!(rods(there.model(), "").1, here, "{name}");
    }
}

/// A loop further on in the chain changes nothing for a joint that is not in it.
#[test]
fn a_pin_holds_its_side_of_a_joint_also_where_a_loop_hangs_on_it() {
    let chain = "rods(4); at(1).isGroundToParent = true; join(2, 1, 0, '0 deg'); join(3, 2, 0, '0 deg')
                 join(4, 3, 0, '0 deg')";
    for closes in ["", "; join(4, 2, 0, '0 deg')"] {
        let (model, ys) = rods(empty(), &format!("{chain}{closes}; at(2).isGrounded = true; drive(0.5)"));
        assert_eq!(ys, json!([0, 0, 0, 0]), "{closes}");
        assert_eq!(notes(&pushed(&model).0), Vec::<String>::new(), "{closes}");
        let (model, ys) = rods(empty(), &format!("{chain}{closes}; drive(0.5); at(2).isGrounded = true"));
        assert_eq!(ys, json!([0, 0.5, 0.5, 0.5]), "{closes}");
        let said = notes(&pushed(&model).0);
        assert!(said.len() == 1 && said[0].contains("before the parts on both its sides were held"), "{said:?}");
        let (_, ys) = rods(empty(), &format!("{chain}{closes}; drive(0.5)"));
        assert_eq!(ys, json!([0, 0.5, 0.5, 0.5]), "{closes}");
    }
}

/// A pull reads where a part stands, also one that was only moved, and says so where the document cannot have it there.
#[test]
fn a_pull_has_the_parts_where_they_stand_or_says_so() {
    let moved = "const m = at(1).transform2; m.translation = vector(10, 3, 0); at(1).transform2 = m";
    let (model, ys) = rods(empty(), &format!("rods(2); {moved}"));
    let read = pulled(&model)["result"]["outline"].clone();
    let (back, said) = Model::from_outline(&read).unwrap();
    assert_eq!((rods(back, "").1, said), (ys, Vec::new()));
    let (model, _) = rods(empty(), "rods(2); at(1).isGroundToParent = true");
    let mut read = pulled(&model)["result"]["outline"].clone();
    let part =
        read["timeline"].as_array_mut().unwrap().iter_mut().filter(|f| f["type"] == "occurrence").nth(1).unwrap();
    part["stands"][7] = json!(3);
    let (_, said) = Model::from_outline(&read).unwrap();
    assert!(said.len() == 1 && said[0].starts_with("Component2:1: not where it is in Fusion"), "{said:?}");
}

/// Also where that shows only once what is suppressed is there again.
#[test]
fn a_loose_chain_that_0_1_4_would_put_elsewhere_needs_the_fifth_format() {
    let chain = "rods(4); join(2, 1); join(2, 3); join(4, 3)";
    for (format, script) in [
        (1, chain.to_owned()),
        (5, format!("{chain}; drive(0.4, 0.3, 0.2)")),
        (5, format!("{chain}; drive(0.4, 0.3, 0.2); joint(0).timelineObject.isSuppressed = true")),
        (5, format!("{chain}; drive(0.4, 0.3, 0.2); joint(1).timelineObject.isSuppressed = true")),
        (5, format!("{chain}; drive(0.4); joint(0).timelineObject.isSuppressed = true")),
        (1, format!("{chain}; joint(0).timelineObject.isSuppressed = true")),
        (1, "rods(4); join(2, 1); join(3, 2); join(4, 3); drive(0.4, 0.3, 0.2)".to_owned()),
        (1, "rods(4); join(2, 1, 0.4); join(4, 3); joint(1).timelineObject.isSuppressed = true".to_owned()),
        (1, "rods(4); at(1).isGroundToParent = true; join(2, 1, 0.4); join(2, 3)".to_owned()),
    ] {
        let (model, _) = rods(empty(), &script);
        assert_eq!(format_of(&model), format!("\"mahito\": {format},"), "{script}");
    }
}

/// Fusion puts a copy that is to be in the origin where the first one is.
#[test]
fn a_copy_in_the_origin_is_pushed_there() {
    let model = build(
        r#"const shift = (x) => { const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0); return m }
        const part = (x) => {
          const o = root.occurrences.addNewComponent(shift(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return o }
        const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
        const input = root.joints.createInput(side(part(9), false), side(part(5), true))
        input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection)
        root.joints.add(input).jointMotion.rotationValue = 0.5
        const copy = root.occurrences.addExistingComponent(root.occurrences.item(1).component, shift(20)); copy.transform2 = shift(0)"#,
    );
    let (report, there) = pushed(&model);
    let note = "Component2:2: put where it is now. Where it was before that was left out, so grounding does not bring it back there";
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([note])));
    let mut wrong = String::new();
    compare("copy", &facts(there), &facts(Headless::new(model, false)), 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// Fusion puts a copy in a turned component somewhere else than its matrix says.
#[test]
fn copies_in_turned_components_are_pushed_to_where_they_are() {
    let model = build(
        r#"const deg = Math.PI / 180
        const at = (x, y, z, angle = 0, axis = vector(0, 0, 1)) => { const m = C.Matrix3D.create(); m.setToRotation(angle * deg, axis, point(0, 0, 0)); m.translation = vector(x, y, z); return m }
        const part = (place, to) => {
          const o = to.occurrences.addNewComponent(place), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return own }
        const nest = (place, to = root) => to.occurrences.addNewComponent(place).component, SLANTED = vector(1, 2, 3)
        const one = nest(at(0, -20, 0, 90)), two = nest(at(30, 3, 1, 25, SLANTED), one)
        const inRoot = part(at(1, 2, 3, 40, SLANTED), root), inOne = part(at(4, 5, 6, 70), one)
        root.occurrences.addExistingComponent(one, at(0, 50, 0, 35)) // from here on both are there twice
        const inTwo = part(at(7, 8, 9, -50), two), copies = []
        for (const to of [root, one, two]) for (const own of [inRoot, inOne, inTwo])
          for (const place of [at(5, 6, 7, 10), at(9, 9, 9)]) copies.push(to.occurrences.addExistingComponent(own, place))
        // Every second one is in the origin of its component.
        copies.filter((_, i) => i % 2 === 1).forEach((o) => { o.isGroundToParent = false; o.transform2 = at(0, 0, 0) })"#,
    );
    let (report, there) = pushed(&model);
    // The parts that were moved are told in one.
    let notes = report["result"]["notes"].as_array().map(Vec::len);
    assert_eq!((&report["error"], notes), (&json!(null), Some(1)));
    let mut wrong = String::new();
    compare("copies", &facts(there), &facts(Headless::new(model, false)), 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// An older document can have a joint that is turned by any angle. It keeps that, and Fusion rounds it.
#[test]
fn a_push_tells_that_a_joint_is_turned_otherwise() {
    let mut model = build(
        r#"const part = (x) => {
          const m = C.Matrix3D.create(); m.translation = vector(x, 0, 0)
          const o = root.occurrences.addNewComponent(m), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
          rect(s, 0, 0, 3, 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return o }
        const side = (o, high) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", high), null, F.JointKeyPointTypes.CenterKeyPoint)
        const post = part(0); for (const angle of [90, 28.6]) {
          const input = root.joints.createInput(side(part(5), false), side(post, true))
          input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); root.joints.add(input).jointMotion.rotationValue = angle * Math.PI / 180 }"#,
    );
    let values = |model: &Model| -> Vec<f64> {
        let joints =
            model.doc.timeline.iter().filter_map(|f| if let What::Joint(j) = &f.what { Some(j.motion) } else { None });
        joints
            .map(|motion| if let Motion::Revolute { value, .. } = motion { value.to_degrees() } else { 0.0 })
            .collect()
    };
    let last =
        model.doc.timeline.iter_mut().rev().find_map(|f| if let What::Joint(j) = &mut f.what { Some(j) } else { None });
    if let Some(Motion::Revolute { value, .. }) = last.map(|j| &mut j.motion) {
        *value = 0.5;
    }
    let old = Model::new(Document::from_json(&model.doc.to_json()).expect("it reads")).expect("it evaluates");
    let near =
        |model: &Model, wanted: f64| (values(model)[0] - 90.0).abs() < 1e-9 && (values(model)[1] - wanted).abs() < 1e-9;
    assert!(near(&old, 0.5_f64.to_degrees()), "{:?}", values(&old));
    let (report, there) = pushed(&old);
    let note = "Revolute 2: turned a little otherwise there, as Fusion rounds the angle a joint is driven to";
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([note])));
    assert!(near(&there.model(), 28.6), "{:?}", values(&there.model()));
}

/// What Fusion is not given it is not to lose without a word.
#[test]
fn a_push_tells_that_a_part_was_moved() {
    let model = build(
        "const [, o] = [0, 1].map(() => root.occurrences.addNewComponent(C.Matrix3D.create())), m = C.Matrix3D.create()
         m.translation = vector(4, 0, 0); o.transform2 = m",
    );
    let note = "Component2:1: put where it is now. Where it was before that was left out, so grounding does not bring it back there";
    assert_eq!(pushed(&model).0["result"]["notes"], json!([note]));
}

/// `ma pull` runs the same script in Fusion. The document it reads back has to come to the same.
#[test]
fn documents_can_be_read_back_feature_by_feature() {
    every_case(|name, host, _| {
        let model = host.model();
        let report = pulled(&model);
        let (notes, beyond) = (&report["result"]["notes"], &report["result"]["beyond"]);
        if report["ok"] != true || *notes != json!([]) || *beyond != json!([]) {
            return format!("{name}: {} {notes} {beyond}\n", report["error"]);
        }
        let beyond = mahito_model::exchange::beyond(&report["result"]["outline"]);
        if !beyond.is_empty() {
            return format!("{name}: {beyond:?}\n");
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

/// So is one of a document from before lists of bodies and copies that touch, which is changed when it is read:
/// also if its patterns are suppressed, and when they are not any more.
#[test]
fn kept_older_designs_are_the_same() {
    let bytes_of = |model: &Model| {
        let _ = model.outline();
        (model.packed(), model.doc.to_json())
    };
    let read = |text: &str| Model::new(Document::from_json(text).expect("it reads")).expect("it works out");
    let older = |name: &str, model: &Model| {
        let mut wrong = String::new();
        for (listed, suppressed) in [(true, false), (false, false), (true, true), (false, true)] {
            let mut doc = model.doc.clone();
            doc.touching.clear();
            let mut patterns = Vec::new();
            for (i, feature) in doc.timeline.iter_mut().enumerate() {
                if let Some(bodies) = feature.what.participants_mut().filter(|_| !listed) {
                    *bodies = None;
                }
                if suppressed && ["R-Pattern", "C-Pattern", "Mirror"].contains(&feature.what.word()) {
                    feature.suppressed = true;
                    patterns.push(i);
                }
            }
            if suppressed && patterns.is_empty() {
                continue;
            }
            let text = doc.to_json();
            let text = ["2,", "3,"]
                .iter()
                .fold(text, |text, n| text.replacen(&format!("\"mahito\": {n}"), "\"mahito\": 1,", 1));
            let fresh = read(&text);
            let back = Model::unpacked(&text, &fresh.packed().expect("nothing was changed")).expect("it reads");
            if bytes_of(&back) != bytes_of(&fresh) || back.outline() != fresh.outline() {
                let _ = writeln!(wrong, "{name}, {listed} {suppressed}: read back it is another one");
            }
            // Whichever one goes on from, the next command has the same.
            for mut live in [back, fresh] {
                let at = patterns.first().copied().unwrap_or_default();
                let wake = |doc: &mut Document| {
                    patterns.iter().for_each(|i| doc.timeline[*i].suppressed = false);
                    Ok(())
                };
                live.change(at, wake).expect("it works out");
                let next = read(&live.doc.to_json());
                if bytes_of(&live.afresh().expect("it works out")) != bytes_of(&next) {
                    let _ = writeln!(wrong, "{name}, {listed} {suppressed}: taken over it is another one");
                }
                if live.first_issue() != next.first_issue() {
                    let _ = writeln!(wrong, "{name}, {listed} {suppressed}: the next one says otherwise");
                }
            }
        }
        wrong
    };
    every_case(|name, host, _| older(name, &host.model()));

    // What names a body that several copies were is lost, also for the features in the middle of the timeline.
    let row = r#"
        const rows = root.features.rectangularPatternFeatures, all = root.features.combineFeatures
        const row = (distance) => rows.add(rows.createInput(collection([box(0, 0, 2, 2, "10 mm")]), root.xConstructionAxis, value("3"), value(distance), F.PatternDistanceType.SpacingPatternDistanceType))
        const at = (x) => root.bRepBodies.toArray().find((b) => Math.abs(b.boundingBox.minPoint.x - x) < 1e-6)
        const join = (x) => all.add(all.createInput(at(0), collection([at(x)])))"#;
    let named = build(&format!(
        "{row}\nrow('20 mm'); join(2); for (let i = 1; i < 8; i += 1) box(0.2 * i, 0.5, 0.2 * i + 0.1, 1, '10 mm', CUT)"
    ));
    // Nobody has seen yet that these copies touch.
    let asleep = build(&format!(
        "{row}\nconst it = row('60 mm'); join(6); it.isSuppressed = true; it.distanceOne.expression = '20 mm'"
    ));
    let wrong = [("named", &named), ("asleep", &asleep)].map(|(name, model)| older(name, model)).concat();
    assert!(wrong.is_empty(), "{wrong}");
    assert!(asleep.doc.touching.is_empty());
    assert_eq!(bytes_of(&asleep.afresh().expect("it works out")), bytes_of(&read(&asleep.doc.to_json())));
}

/// What has to be the same in two documents that mean the same.
fn facts(headless: Headless) -> Value {
    let host: Arc<dyn Host> = Arc::new(headless);
    let script = "return { bodies: ma.measure(), rest: ma.inspect('parameters,timeline,threads') }";
    execute(&host, Job::Script(script), &Options::default())["result"].take()
}

/// Fusion puts a joint in the middle that it gives a face, and an older document can have it beside that.
#[test]
fn a_push_tells_of_older_joints_beside_the_middle() {
    let part = |draw: &str| {
        let model = build(&format!(
            "const part = (draw, h) => {{ const o = root.occurrences.addNewComponent(C.Matrix3D.create()), c = o.component, s = c.sketches.add(c.xYConstructionPlane)
               draw(s); c.features.extrudeFeatures.addSimple(prof(s), value(h), NEW); return o }}
             const on = part((s) => {{ {draw} }}, '9 mm'), lid = part((s) => rect(s, -1, -1, 1, 1), '5 mm'), side = (o, last) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), 'z', last), null, F.JointKeyPointTypes.CenterKeyPoint)
             const input = root.joints.createInput(side(lid, false), side(on, true)); input.setAsRigidJointMotion(); root.joints.add(input)"
        ));
        let mut doc = model.doc.clone();
        let What::Joint(joint) = &mut doc.timeline.last_mut().unwrap().what else { panic!("the joint is last") };
        (joint.one.centred, joint.two.centred) = (false, false);
        [model, Model::new(doc).unwrap()].map(|model| pushed(&model).0["result"]["notes"].clone())
    };
    let sector = "const arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(point(0, 0, 0), point(3, 0, 0), 2.2), side = line(s, arc.endSketchPoint, point(0, 0, 0)); line(s, side.endSketchPoint, arc.startSketchPoint)";
    let note = "Rigid 1: in the middle that Fusion gives the face there, and a little beside that here, as Mahito had it up to 0.1.4";
    assert_eq!(part(sector), [json!([]), json!([note])]);
    assert_eq!(part("rect(s, 0, 0, 3, 2)"), [json!([]), json!([])]);
}

/// Fusion has no edge between the pieces of one side, so what an older document has there is not found, and it is said why.
#[test]
fn a_push_tells_of_older_sides_in_pieces() {
    let mut model = build(
        "const s = sketch(), at = [[0, 0], [2, 0], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
        at.forEach((p, i) => line(s, p, at[(i + 1) % 5])); extrude(prof(s), 1)",
    );
    assert_eq!(pushed(&model).0["result"]["notes"], json!([]));
    let older = |model: &Model, on: &str| {
        let mut old: Value = serde_json::from_str(&model.doc.to_json()).unwrap();
        old["mahito"] = json!(3);
        for feature in old["timeline"].as_array_mut().unwrap() {
            feature.as_object_mut().unwrap().remove("joined");
        }
        let doc = Document::from_json(&old.to_string()).unwrap();
        let host = Arc::new(Headless::new(Model::new(doc).unwrap(), false));
        let report = execute(&(host.clone() as Arc<dyn Host>), Job::Script(on), &Options::default());
        assert_eq!(report["error"], Value::Null);
        host.model()
    };
    let why = "it has a side face in pieces here, as Mahito made them up to 0.1.4, and Fusion makes one face of those";
    let (report, _) = pushed(&older(&model, ""));
    assert_eq!(report["result"]["notes"], json!([format!("Extrude1: {why}. Made anew it has one here too")]));
    model =
        older(&model, "root.sketches.add(root.bRepBodies.item(0).faces.toArray().find((f) => f.centroid.y < 1e-6))");
    let error = pushed(&model).0["error"]["message"].as_str().unwrap().to_owned();
    assert!(error.contains("Sketch2 could not be rebuilt: there is no edge at"), "{error}");
    assert!(error.ends_with(&format!("(Extrude1 can be why: {why})")), "{error}");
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

/// Ellipses and splines, with what holds them, and a body beside them.
const CURVES: &str = r#"
    const s = sketch(XZ), c = s.sketchCurves, k = s.geometricConstraints, d = s.sketchDimensions, p = (x, y) => point(x, y, 0)
    const e = c.sketchEllipses.add(p(2, 3), p(5, 4), p(1.8, 4.5)), turned = c.sketchEllipses.add(p(-4, 3), p(-4, 5), p(-4.5, 3))
    d.addEllipseMajorRadiusDimension(e, p(3, 6)); d.addEllipseMinorRadiusDimension(e, p(3, 7)).parameter.name = "narrow"
    k.addTangent(line(s, p(-4.5, 0), p(-4.5, 6)), turned); k.addVertical(turned.majorAxisLine); k.addCoincident(s.sketchPoints.add(p(2, 5)), e)
    c.sketchEllipticalArcs.addByAngle(p(9, 0), vector(3, 1, 0), vector(-0.5, 1.5, 0), 0.5, 1.2)
    const back = c.sketchEllipticalArcs.addByAngle(p(9, 5), vector(3, 0, 0), vector(0, -1, 0), 0.5, 4)
    line(s, back.startSketchPoint, back.endSketchPoint)
    const f = c.sketchFittedSplines.add(collection([p(0, -5), p(1, -3), p(4, -4), p(6, -2)]))
    k.addTangent(line(s, f.endSketchPoint, p(8, -1.5)), f)
    k.addTangent(f, c.sketchArcs.addByCenterStartSweep(p(-1, -5), f.startSketchPoint, -1))
    c.sketchFittedSplines.add(collection([p(0, -9), p(2, -8), p(3, -10)])).isClosed = true
    const g = c.sketchFittedSplines.add(collection([p(5, -9), p(6, -8), p(8, -9)])), h = g.activateTangentHandle(g.startSketchPoint)
    h.endSketchPoint.move(vector(0.3, 0.2, 0)); g.activateTangentHandle(g.endSketchPoint); k.addHorizontal(h)
    const steered = c.sketchControlPointSplines.add([p(0, -14), p(1, -12), p(3, -14), p(4, -12), p(4, -10)], F.SplineDegrees.SplineDegreeThree)
    d.addDistanceDimension(steered.controlPoints[0], steered.controlPoints[2], F.DimensionOrientations.HorizontalDimensionOrientation, p(1, -15))
    c.sketchControlPointSplines.add([p(0, -20), p(1, -18), p(3, -20), p(4, -18), p(4, -16), p(6, -17), p(7, -19)], F.SplineDegrees.SplineDegreeFive)
    circle(s, -9, 0, 1); const at = (x, y) => s.profiles.toArray().find((q) => { const c = q.areaProperties().centroid; return Math.hypot(c.x - x, c.y - y) < 0.7 })
    extrude(at(-9, 0), "5 mm"); extrude(at(2, 3), "4 mm"); extrude(at(1.7, -9), "3 mm")
"#;

/// A pull is refused with a list of what the document cannot hold: here a spline that something else bends.
#[test]
fn a_pull_lists_the_splines_it_cannot_hold() {
    let mut outline = build(CURVES).outline();
    assert_eq!(mahito_model::exchange::beyond(&outline), [""; 0]);
    let curves = outline["timeline"][0]["curves"].as_array_mut().expect("curves");
    let control = curves.iter_mut().find_map(|c| c.get_mut("control")).expect("a spline");
    control[2][0] = json!(control[2][0].as_f64().expect("a number") + 0.01);
    let bent = ["Sketch1: a spline that is drawn by more than its points and the tangents at its ends"];
    assert_eq!(mahito_model::exchange::beyond(&outline), bent);
}

/// Where the curves of the first sketch run, and what of it is held.
fn run_of_curves(model: Model) -> Value {
    let script = r#"
        const s = design.rootComponent.sketches.item(0), P = (p) => [p.x, p.y, p.z], W = (p) => P(p.worldGeometry), near = (a) => a.map((n) => Math.round(n * 1e6) + 0).join()
        const sorted = (list) => list.sort((a, b) => near(a.flat()).localeCompare(near(b.flat())))
        const c = s.sketchCurves, ends = (e) => sorted([W(e.startSketchPoint), W(e.endSketchPoint)])
        const oval = (e) => [W(e.centerSketchPoint), P(e.worldGeometry.majorAxis), [e.majorAxisRadius, e.minorAxisRadius, e.length]]
        return {
          lines: sorted(c.sketchLines.toArray().map(ends)), ellipses: sorted(c.sketchEllipses.toArray().map(oval)),
          arcs: sorted(c.sketchEllipticalArcs.toArray().map((e) => [...oval(e), ...ends(e)])),
          splines: sorted([...c.sketchFittedSplines.toArray(), ...c.sketchControlPointSplines.toArray()].map((e) => e.worldGeometry.controlPoints.map(P))),
          handles: c.sketchFittedSplines.toArray().map((e) => e.isClosed ? [] : [e.startSketchPoint, e.endSketchPoint].map((p) => e.getTangentHandle(p)).map((h) => h && [ends(h), h.isConstruction])),
          kinds: s.geometricConstraints.toArray().map((k) => k.objectType).sort(), points: s.sketchPoints.count,
          dimensions: s.sketchDimensions.toArray().map((d) => [d.objectType, d.parameter.name, d.parameter.value]), curves: c.count, profiles: s.profiles.count,
        }"#;
    let host: Arc<dyn Host> = Arc::new(Headless::new(model, false));
    let report =
        execute(&host, Job::Script(script), &Options { project: Some(std::env::temp_dir()), ..Options::default() });
    assert!(report["ok"] == true, "{}", report["error"]);
    report["result"].clone()
}

/// An outline as a program tells it that looks at the sketches from the other side.
fn from_behind(outline: &Value) -> Value {
    let mut outline = outline.clone();
    let less = |v: &mut Value| *v = json!(-v.as_f64().expect("a number"));
    for sketch in outline["timeline"].as_array_mut().expect("a timeline").iter_mut().filter(|f| f["type"] == "sketch") {
        sketch["frame"]["y"].as_array_mut().expect("a way").iter_mut().for_each(less);
        for (list, key) in [("points", "at"), ("dimensions", "text"), ("curves", "major")] {
            // Without any it has no list.
            let of = sketch.get_mut(list).and_then(Value::as_array_mut);
            of.into_iter().flatten().filter(|it| it.get(key).is_some()).for_each(|it| less(&mut it[key][1]));
        }
        for curve in sketch["curves"].as_array_mut().expect("curves") {
            for p in curve.get_mut("control").and_then(Value::as_array_mut).into_iter().flatten() {
                less(&mut p[1]);
            }
            match curve["shape"].as_str() {
                Some("ellipse") => curve["ends"].as_array_mut().expect("ends").swap(2, 3),
                Some("ellipsearc") => less(&mut curve["minor"]),
                Some("arc") => {
                    let (start, end) = (curve["start"].take(), curve["end"].take());
                    (curve["start"], curve["end"]) = (end, start);
                }
                _ => {}
            }
        }
    }
    outline
}

/// The point is put on the spline as it runs with its tangent, whichever of the two was drawn first.
#[test]
fn a_point_on_a_spline_stays_there_when_it_is_pushed() {
    let model = build(
        "const s = sketch(), c = s.sketchCurves, k = s.geometricConstraints, p = (x, y) => point(x, y, 0)
        const f = c.sketchFittedSplines.add(collection([p(0, -5), p(1, -3), p(4, -4), p(6, -2), p(7, -6)])); f.isConstruction = true
        const q = s.sketchPoints.add(p(3, -3)); k.addCoincident(q, f); k.addTangent(line(s, p(9, -6), f.endSketchPoint), f)
        c.sketchCircles.addByCenterRadius(q, 0.2); extrude(s.profiles.item(0), '5 mm')",
    );
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    let mut wrong = String::new();
    compare("push", &facts(there), &facts(Headless::new(model, false)), 1e-9, &mut wrong);
    assert!(wrong.is_empty(), "{wrong}");
}

/// The strengths of tangents are not in a design of Fusion, but its curves tell them.
#[test]
fn ellipses_and_splines_go_there_and_back() {
    let model = build(CURVES);
    let (mut wrong, wanted) = (String::new(), run_of_curves(model.clone()));
    assert_eq!(wanted["splines"].as_array().map(Vec::len), Some(5));
    let (outline, behind) = (model.outline(), from_behind(&model.outline()));
    let (back, notes) = Model::from_outline(&outline).expect("the outline reads");
    assert_eq!(notes, [""; 0]);
    wrong += &first_difference("outline", &model.doc.to_json(), &back.doc.to_json());
    let (back, notes) = Model::from_outline(&behind).expect("the outline reads from behind");
    assert_eq!(notes, [""; 0]);
    compare("behind", &run_of_curves(back), &wanted, 1e-9, &mut wrong);

    for (name, outline) in [("push", &outline), ("push from behind", &behind)] {
        let there = push(outline);
        assert_eq!((&there.0["error"], &there.0["result"]["notes"]), (&json!(null), &json!([])), "{name}");
        compare(name, &run_of_curves(there.1.model()), &wanted, 1e-9, &mut wrong);
        compare(name, &facts(there.1), &facts(Headless::new(model.clone(), false)), 1e-9, &mut wrong);
    }

    let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
    let report = execute(&host, Job::Builtin(builtins::find("pull").expect("pull")), &Options::default());
    assert_eq!((&report["error"], &report["result"]["notes"]), (&json!(null), &json!([])));
    assert_eq!(report["result"]["beyond"], json!([]));
    let (back, notes) = Model::from_outline(&report["result"]["outline"]).expect("what is pulled reads");
    assert_eq!(notes, [""; 0]);
    compare("pull", &run_of_curves(back.clone()), &wanted, 1e-9, &mut wrong);
    let bodies = |model: &Model| facts(Headless::new(model.clone(), false));
    compare("pull", &bodies(&back), &bodies(&model), 1e-9, &mut wrong);
    // And they go on in the same way.
    let changed = |model: &Model| {
        let headless = Arc::new(Headless::new(model.clone(), false));
        let host: Arc<dyn Host> = headless.clone();
        let script = "design.allParameters.itemByName('narrow').value = 1.2; const c = design.rootComponent.sketches.item(0).sketchCurves
            c.sketchFittedSplines.item(0).fitPoints.item(1).move(vector(0.4, 0.3, 0)); c.sketchFittedSplines.item(2).fitPoints.item(1).move(vector(0.4, 0.3, 0))";
        let report =
            execute(&host, Job::Script(script), &Options { project: Some(std::env::temp_dir()), ..Options::default() });
        assert!(report["ok"] == true, "{}", report["error"]);
        headless.model()
    };
    compare("changed", &run_of_curves(changed(&back)), &run_of_curves(changed(&model)), 1e-7, &mut wrong);
    assert!(wrong.is_empty(), "{wrong}");

    // A curve that something else has shaped is not taken for one of these.
    let mut other = outline.clone();
    let curves = other["timeline"][0]["curves"].as_array_mut().expect("curves");
    curves.iter_mut().find(|c| c["shape"] == "spline").expect("a spline")["control"][7][0] = json!(1.0);
    assert_eq!(Model::from_outline(&other).err().map(|e| e.code), Some("NEEDS_FUSION"));
}

/// Every body arrives with its material, in Fusion and back, whatever the person has there by themselves.
#[test]
fn materials_go_there_and_back() {
    let model = build(
        r#"const listed = (name) => app.materialLibraries.itemByName("Mahito").materials.itemByName(name)
        const part = (into) => into.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component
        const cube = (c, x = 0) => { const s = c.sketches.add(c.xYConstructionPlane); rect(s, x, 0, x + 1, 1); return c.features.extrudeFeatures.addSimple(prof(s), value("1 cm"), NEW).bodies.item(0) }
        const outer = part(root), inner = part(outer), resin = design.materials.addByCopy(listed("PLA"), "Resin")
        resin.materialProperties.itemById("structural_Density").value = 1180.25
        outer.material = listed("PLA"); inner.material = resin
        cube(root); cube(outer); cube(inner); cube(inner, 2).material = listed("Steel"); cube(outer, 2).material = listed("Oak")"#,
    );
    let was = facts(Headless::new(model.clone(), false));
    let materials = |of: &Value| {
        let bodies = of["bodies"].as_array().into_iter().flatten();
        bodies.map(|b| b["material"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(materials(&was), ["Steel", "PLA", "Oak", "Resin", "Steel"]);
    let run = |there: &Arc<Headless>, job: Job| {
        let report = execute(&(there.clone() as Arc<dyn Host>), job, &Options::default());
        assert_eq!(report["ok"], true, "{report}");
        report["result"].clone()
    };
    // A person whose bodies are made of something else, and who has another 'PLA'.
    let mut theirs = Document::new("Untitled", Units::Millimetres);
    theirs.add_material("PLA", 999.0).unwrap();
    theirs.add_material("Resin", 1180.25).unwrap();
    theirs.make_in("root", "PLA");
    let there = Arc::new(Headless::new(Model::new(theirs).unwrap(), false));
    let options = Options { params: json!({ "outline": model.outline() }), ..Options::default() };
    let push = Job::Builtin(builtins::find("push").expect("push is a built-in script"));
    let pushed = execute(&(there.clone() as Arc<dyn Host>), push, &options);
    let note = "PLA: the material is called PLA (1) there, because there is another PLA";
    assert_eq!((&pushed["error"], &pushed["result"]["notes"]), (&Value::Null, &json!([note])));
    // One that has the name and the density is taken as it is.
    let names = run(&there, Job::Script("return design.materials.toArray().map((m) => m.name)"));
    assert_eq!(names, json!(["Steel", "PLA", "Resin", "PLA (1)", "Oak"]));
    let now = facts(Headless::new(there.model(), false));
    assert_eq!(materials(&now), ["Steel", "PLA (1)", "Oak", "Resin", "Steel"]);
    // What comes next in a component is made of what it was given, there as here.
    assert_eq!(
        there.model().doc.components.iter().map(|c| c.material.clone()).collect::<Vec<_>>(),
        [None, Some("PLA (1)".to_owned()), Some("Resin".to_owned())]
    );
    let pulled = run(&there, Job::Builtin(builtins::find("pull").expect("pull is a built-in script")));
    assert_eq!((&pulled["notes"], &pulled["beyond"]), (&json!([]), &json!([])));
    let (back, _) = Model::from_outline(&pulled["outline"]).expect("the outline reads");
    let mut wrong = String::new();
    compare("back", &facts(Headless::new(back, false)), &now, 1e-9, &mut wrong);
    let masses = |of: &Value| of["bodies"].as_array().unwrap().iter().map(|b| b["mass"].clone()).collect::<Value>();
    compare("mass", &masses(&now), &masses(&was), 1e-9, &mut wrong);
    assert_eq!(wrong, "");
}

/// A body that is joined into another or cut away whole is of what it was once that is suppressed, on either side.
#[test]
fn a_body_that_ends_in_another_comes_back_as_it_was() {
    let model = build(
        r#"const listed = (name) => app.materialLibraries.itemByName("Mahito").materials.itemByName(name)
        const block = (c, x, w, op = NEW, y = 0) => {
          const s = c.sketches.add(c.xYConstructionPlane); rect(s, x, y, x + w, y + 1)
          return c.features.extrudeFeatures.addSimple(prof(s), value("1 cm"), op)
        }
        const cube = (c, x, material, w = 1) => { const f = block(c, x, w); if (material) f.bodies.item(0).material = listed(material); return f }
        const combine = (c, one, two) => {
          const list = c.features.combineFeatures, input = list.createInput(one.bodies.item(0), collection([two.bodies.item(0)]))
          input.operation = JOIN; list.add(input)
        }
        // In the root nothing is given, so new bodies are of steel there, and in the part of PLA.
        const lid = root.occurrences.addNewComponent(C.Matrix3D.create()).component; lid.material = listed("PLA")
        for (const [c, materials] of [[root, ["Oak", "Copper", "Brass", null, "Lead"]], [lid, [null, null, "Oak", "Steel", null]]]) {
          cube(c, 0, materials[0]); cube(c, 2, materials[1]); block(c, 0.5, 2, JOIN)
          const target = cube(c, 5, materials[2]), tool = cube(c, 5.5, materials[3])
          combine(c, target, tool)
          cube(c, 9, materials[4]); block(c, 8.5, 2, CUT)
        }
        // A tie on a post may take the rail too, which only its copies reach. There the copy of the post ends at once.
        const rail = block(root, 23, 7, NEW, 2), post = cube(root, 20, "Oak"); rail.bodies.item(0).material = listed("Copper")
        const s = sketch(); rect(s, 20.2, 0.5, 20.8, 2.5)
        const input = root.features.extrudeFeatures.createInput(prof(s), JOIN); input.setDistanceExtent(false, value("1 cm"))
        input.participantBodies = [post, rail].map((f) => f.bodies.item(0)); const tie = root.features.extrudeFeatures.add(input)
        const rows = root.features.rectangularPatternFeatures, spacing = F.PatternDistanceType.SpacingPatternDistanceType
        rows.add(rows.createInput(collection([post, tie]), root.xConstructionAxis, value("3"), value("3 cm"), spacing))"#,
    );
    let suppressed = |mut model: Model| {
        let ends = |f: &str| f.starts_with("Combine") || f.starts_with("Extrude");
        let all: Vec<String> = model.doc.timeline.iter().filter(|f| ends(&f.name)).map(|f| f.id.clone()).collect();
        for id in all {
            let joins = |doc: &Document| match &doc.feature(&id).unwrap().what {
                What::Extrude(e) => e.operation != Operation::New,
                _ => true,
            };
            if joins(&model.doc) {
                let off = |doc: &mut Document| {
                    doc.feature_mut(&id).unwrap().suppressed = true;
                    Ok(())
                };
                model.change(0, off).unwrap();
            }
        }
        let all = facts(Headless::new(model, false))["bodies"].take();
        all.as_array().unwrap().iter().map(|b| b["material"].clone()).collect::<Value>()
    };
    let was = suppressed(model.clone());
    let wanted = ["Oak", "Copper", "Brass", "Steel", "Lead", "Copper", "Oak", "PLA", "PLA", "Oak", "Steel", "PLA"];
    assert_eq!(was, json!(wanted));

    let (read, notes) = Model::from_outline(&model.outline()).expect("the outline reads");
    assert_eq!((&read.doc.made_of, &notes[..]), (&model.doc.made_of, &[][..]));
    let (report, there) = pushed(&model);
    assert_eq!((&report["error"], &report["result"]["notes"]), (&Value::Null, &json!([])));
    assert_eq!(there.model().doc.made_of, model.doc.made_of);
    assert_eq!(suppressed(there.model()), was);
    let (back, notes) = there_and_back(&model, "");
    assert_eq!((&back.made_of, notes), (&model.doc.made_of, json!([])));
    assert_eq!(suppressed(Model::new(back).unwrap()), was);
}

/// Pushes a model, changes it there with a script, and pulls it: the document, and what the pull notes.
fn there_and_back(model: &Model, change: &str) -> (Document, Value) {
    // Attributes as Fusion has them on the design and on every component.
    let script = {
        let [push, pull] = ["push", "pull"].map(|name| builtins::find(name).unwrap().source.trim_end());
        format!(
            r#"const kept = new Map(), key = (of, ...rest) => [of.equals(design) ? "design" : of.id, ...rest].join()
            const own = (of) => ({{
              add: (group, name, value) => kept.set(key(of, group, name), {{ value }}),
              itemByName: (group, name) => kept.get(key(of, group, name)) ?? null,
            }})
            for (const of of [design, root]) Object.defineProperty(Object.getPrototypeOf(of), "attributes", {{ get() {{ return own(this) }} }});
            ({push})(ma.params); {change}
            return ({pull})()"#
        )
    };
    let options = Options {
        params: json!({ "outline": model.outline(), "stamp": { "document": "it", "content": "1" } }),
        ..Options::default()
    };
    let host: Arc<dyn Host> =
        Arc::new(Headless::new(Model::new(Document::new("Untitled", Units::Millimetres)).unwrap(), false));
    let mut report = execute(&host, Job::Script(&script), &options);
    assert_eq!((&report["error"], &report["result"]["beyond"]), (&Value::Null, &json!([])), "{report:#}");
    let (back, _) = Model::from_outline(&report["result"]["outline"].take()).expect("the outline reads");
    (back.doc, report["result"]["notes"].take())
}

/// New bodies in it are of the steel it had here, also where Fusion has another.
#[test]
fn a_steel_of_another_density_comes_back() {
    let model = build("design.materials.item(0).materialProperties.itemById('structural_Density').value = 7800");
    let (back, notes) = there_and_back(&model, "");
    let steel = back.material_in("root");
    assert_eq!((back.density(steel), notes), (Some(7800.0), json!([])), "{steel}");
}

/// What Fusion does not tell by itself, or what no body shows, comes back too: a push notes it there.
#[test]
fn materials_without_a_body_come_back() {
    let model = build(
        r#"const listed = app.materialLibraries.itemByName("Mahito").materials
        const own = (name, density) => { const m = design.materials.addByCopy(listed.item(0), name); m.materialProperties.itemById("structural_Density").value = density; return m }
        const part = () => root.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component
        const a = part(), empty = part(); own("Unused", 1500); own("PLA", 1240)
        a.material = listed.itemByName("PLA"); empty.material = own("Resin", 1180)"#,
    );
    let pulled = |change: &str| there_and_back(&model, change);
    let given = |doc: &Document| doc.components.iter().map(|c| c.material.clone()).collect::<Vec<_>>();
    let sorted = |doc: &Document| {
        let mut all: Vec<_> = doc.all_materials().into_iter().map(|m| (m.name, m.density.to_string())).collect();
        all.sort();
        all
    };
    let (back, notes) = pulled("");
    assert_eq!((given(&back), sorted(&back), notes), (given(&model.doc), sorted(&model.doc), json!([])));
    // What is suppressed there is on no list of bodies.
    let (_, notes) = pulled(
        r#"const cube = (x) => {
          const s = root.sketches.add(root.xYConstructionPlane)
          s.sketchCurves.sketchCircles.addByCenterRadius(adsk.core.Point3D.create(x, 0, 0), 1)
          return root.features.extrudeFeatures.addSimple(s.profiles.item(0), adsk.core.ValueInput.createByString("1 cm"), 3)
        }
        const [one, two, three] = [0, 3, 6].map(cube)
        for (const f of [one, two]) f.bodies.item(0).material = design.materials.itemByName("PLA")
        const all = adsk.core.ObjectCollection.create(); all.add(one)
        const mirrors = root.features.mirrorFeatures, mirror = mirrors.add(mirrors.createInput(all, root.yZConstructionPlane))
        for (const f of [two, three, mirror]) f.isSuppressed = true"#,
    );
    assert_eq!(notes, json!(["Body2: it is suppressed, and that it is made of PLA was left out"]));
    // Somebody gave it another there.
    let (back, notes) = pulled(
        r#"const lid = root.occurrences.item(0).component, s = lid.sketches.add(lid.xYConstructionPlane)
        s.sketchCurves.sketchCircles.addByCenterRadius(adsk.core.Point3D.create(0, 0, 0), 1)
        lid.features.extrudeFeatures.addSimple(s.profiles.item(0), adsk.core.ValueInput.createByString("1 cm"), 3)
        lid.material = app.materialLibraries.itemByName("Mahito").materials.itemByName("Oak")"#,
    );
    assert_eq!(given(&back), given(&model.doc));
    assert_eq!(notes, json!(["Component1: none of its bodies is of PLA, but new ones will be, as when it was pushed"]));
    // Somebody took it away there.
    let (back, notes) = pulled(
        "root.occurrences.item(1).component.material = design.materials.item(0); design.materials.itemByName('Resin').deleteMe()",
    );
    assert_eq!(given(&back), [None, Some("PLA".to_owned()), None]);
    assert_eq!(notes, json!(["Component2: new bodies in it were to be of Resin, which is not in the design any more"]));
}

/// Fusion has no rule for a component of the usual kind before its first flange.
#[test]
fn a_rule_without_a_flange_comes_back() {
    let model = build(
        r#"design.userParameters.add("wall", value("3 mm"), "mm", ""); box(0, 0, 3, 2, "10 mm"); SM.base([10, 0, 14, 4])
        SM.rule().thickness.expression = "wall"; SM.rule().kFactor = 0.33; design.timeline.item(design.timeline.count - 1).entity.deleteMe()"#,
    );
    let rules = |doc: &Document| doc.rules_in_use().map(|r| json!([r.name, r.thickness, r.k])).collect::<Vec<_>>();
    let was = rules(&model.doc);
    assert_eq!((was.len(), &was[0][1]), (1, &json!("wall")));
    let (back, notes) = there_and_back(&model, "");
    assert_eq!((rules(&back), notes), (was, json!([])));
    let (back, notes) = there_and_back(&model, "design.userParameters.itemByName('wall').deleteMe()");
    assert_eq!((rules(&back), notes.as_array().unwrap().len()), (vec![], 1), "{notes}");
    assert!(notes[0].as_str().unwrap().contains("the sheet metal rule"), "{notes}");
}
