//! The other ways to extrude and revolve, against what Fusion measured for the same scripts. Each design
//! also has to be the same in all the ways one is carried on: worked out again, kept, rebuilt feature by
//! feature as `ma push` does it, and read back as `ma pull` does.

// The numbers are as Fusion gave them, also where one is a third of pi.
#![allow(clippy::approx_constant)]

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use mahito_headless::Headless;
use mahito_model::units::Units;
use mahito_model::{Document, Model};
use mahito_script::host as script;
use mahito_script::host::{Class, Failure, Method, Object, Prop};
use mahito_script::{Host, Job, Options, builtins, execute};
use serde_json::{Value, json};

/// What the scripts below are written with, after `parity/lib.js`.
const SHORT: &str = r#"
const extrudes = root.features.extrudeFeatures, revolves = root.features.revolveFeatures
const X = F.ExtentDirections, UP = X.PositiveExtentDirection, DOWN = X.NegativeExtentDirection
const mm = (x) => value(`${x} mm`), deg = (x) => value(`${x} deg`)
const dist = (x) => F.DistanceExtentDefinition.create(mm(x)), all = () => F.ThroughAllExtentDefinition.create()
const plane = (z, on = XY) => { const i = root.constructionPlanes.createInput(); i.setByOffset(on, mm(z)); return root.constructionPlanes.add(i) }
const square = (x0 = 0, x1 = 1, on = XY) => { const s = root.sketches.addWithoutEdges(on); rect(s, x0, x0, x1, x1); return prof(s) }
const disc = (x, y, r, on = XY) => { const s = root.sketches.addWithoutEdges(on); circle(s, x, y, r); return prof(s) }
const outline = (points, on = XY) => {
  const s = root.sketches.addWithoutEdges(on), at = points.map(([x, y, z]) => (z === undefined ? point(x, y, 0) : s.modelToSketchSpace(point(x, y, z))))
  const first = line(s, at[0], at[1]); let last = first
  for (const p of at.slice(2)) last = line(s, last.endSketchPoint, p)
  line(s, last.endSketchPoint, first.startSketchPoint)
  return prof(s)
}
const turn = (set, x0 = 1, x1 = 2, axis = root.yConstructionAxis) => {
  const s = sketch(); rect(s, x0, 0, x1, 1)
  const input = revolves.createInput(prof(s), axis, NEW); set(input); return revolves.add(input)
}
const make = (profile, set, op = NEW) => { const input = extrudes.createInput(profile, op); set(input); return extrudes.add(input) }
const off = (d) => F.OffsetStartDefinition.create(mm(d))
const from = (start, set, profile = square(), op = NEW) => make(profile, (i) => { i.startExtent = start; set(i) }, op)
"#;

type Case<'a> = (&'a str, &'a str, [f64; 2], usize);

/// Runs a script and answers with the document, and the bodies of what the script returns.
fn build(script: &str) -> Result<(Model, Value), String> {
    let sizes = "return made.bodies.toArray().map(b => [b.volume, b.area, b.faces.count])";
    ask(&format!("const made = (() => {{\n{script}\n}})()\n{sizes}"))
}

/// The same with what the script returns itself.
fn ask(script: &str) -> Result<(Model, Value), String> {
    let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
    let headless = Arc::new(Headless::new(empty, false));
    let host: Arc<dyn Host> = headless.clone();
    let shared = include_str!("../../../parity/lib.js");
    let script = format!("{shared}{SHORT}{script}");
    let report = execute(&host, Job::Script(&script), &Options::default());
    let result = if report["ok"] == true { Ok(()) } else { Err(report["error"].to_string()) };
    result.map(|()| (headless.model(), report["result"].clone()))
}

/// The volume, area and number of faces of all that a feature made or changed.
fn sums(bodies: &Value) -> ([f64; 2], usize) {
    let of = |i: usize| bodies.as_array().into_iter().flatten().filter_map(|b| b[i].as_f64()).sum::<f64>();
    ([of(0), of(1)], of(2) as usize)
}

/// Runs every case beside the others and says what is wrong with them.
fn every(cases: &[Case]) {
    let one = |(name, script, sizes, faces): &Case| match build(script) {
        Err(e) => format!("{name}: {e}\n"),
        Ok((model, bodies)) => {
            let (is, count) = sums(&bodies);
            let mut wrong = String::new();
            if count != *faces || is.iter().zip(sizes).any(|(a, b)| (a - b).abs() > 3e-7 * b.max(1.0)) {
                let _ = writeln!(wrong, "{name}: {is:?} with {count} faces, wanted {sizes:?} with {faces}");
            }
            wrong + &carried(name, &model)
        }
    };
    let wrong: String = std::thread::scope(|scope| {
        let running: Vec<_> = cases.iter().map(|case| scope.spawn(move || one(case))).collect();
        running.into_iter().map(|t| t.join().unwrap_or_else(|_| "a case panicked\n".into())).collect()
    });
    assert!(wrong.is_empty(), "{wrong}");
}

/// Passes everything on, and notes what the document was before a call that failed and is after it.
struct Watched(Arc<Headless>, Mutex<Vec<[String; 2]>>);

impl Watched {
    fn watch<T>(&self, call: impl FnOnce(&Headless) -> Result<T, Failure>) -> Result<T, Failure> {
        let text = || self.0.model().doc.to_json();
        let before = text();
        let got = call(&self.0);
        if got.is_err() {
            self.1.lock().unwrap().push([before, text()]);
        }
        got
    }
}

impl Host for Watched {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn namespaces(&self) -> Vec<(String, Object)> {
        self.0.namespaces()
    }

    fn roots(&self) -> Result<Vec<(String, script::Value)>, Failure> {
        self.0.roots()
    }

    fn class(&self, class: u32) -> Option<Arc<Class>> {
        self.0.class(class)
    }

    fn class_of(&self, handle: u32) -> Option<u32> {
        self.0.class_of(handle)
    }

    fn objects(&self) -> usize {
        self.0.objects()
    }

    fn get(&self, handle: u32, class: &Class, prop: &Prop) -> Result<script::Value, Failure> {
        self.0.get(handle, class, prop)
    }

    fn set(&self, handle: u32, class: &Class, prop: &Prop, value: script::Value) -> Result<(), Failure> {
        self.watch(|host| host.set(handle, class, prop, value))
    }

    fn call(
        &self,
        handle: u32,
        class: &Class,
        method: &Method,
        args: Vec<script::Value>,
        named: Vec<(String, script::Value)>,
    ) -> Result<script::Value, Failure> {
        self.watch(|host| host.call(handle, class, method, args, named))
    }

    fn member(&self, handle: u32, name: &str) -> Result<Option<Object>, Failure> {
        self.0.member(handle, name)
    }

    fn same(&self, a: u32, b: u32) -> bool {
        self.0.same(a, b)
    }

    fn describe(&self, target: &str, limit: usize) -> Result<script::Value, Failure> {
        self.0.describe(target, limit)
    }

    fn missing(&self, class: &Class) -> String {
        self.0.missing(class)
    }
}

/// What a script is refused with has to contain these words, and it leaves the document as it was.
fn refused(cases: &[(&str, &str)]) {
    for (words, script) in cases {
        let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
        let host = Arc::new(Watched(Arc::new(Headless::new(empty, false)), Mutex::default()));
        let whole = format!("{}{SHORT}return (() => {{\n{script}\n}})()", include_str!("../../../parity/lib.js"));
        let report = execute(&(host.clone() as Arc<dyn Host>), Job::Script(&whole), &Options::default());
        let error = report["error"].to_string();
        assert!(error.contains(words), "{script}\nwas refused with {error}\nand not with {words}");
        for [before, after] in &*host.1.lock().unwrap() {
            assert!(before == after, "{script}\nleft something, though it was refused with {error}");
        }
    }
}

fn facts(model: &Model) -> Value {
    let host: Arc<dyn Host> = Arc::new(Headless::new(model.clone(), false));
    let script = "return { bodies: ma.measure(), rest: ma.inspect('components,parameters,timeline') }";
    let report = execute(&host, Job::Script(script), &Options::default());
    if report["ok"] == true { report["result"].clone() } else { report["error"].clone() }
}

fn differ(path: &str, got: &Value, want: &Value, out: &mut String) {
    match (got, want) {
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            b.iter().for_each(|(k, v)| differ(&format!("{path}.{k}"), &got[k], v, out));
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).enumerate().for_each(|(i, (x, y))| differ(&format!("{path}[{i}]"), x, y, out));
        }
        (Value::Number(a), Value::Number(b)) => {
            let (x, y) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            if (x - y).abs() > 1e-9 * y.abs().max(1.0) || x.is_nan() {
                let _ = writeln!(out, "{path}: {x}, wanted {y}");
            }
        }
        _ if got == want => {}
        _ => {
            let _ = writeln!(out, "{path}: {got}, wanted {want}");
        }
    }
}

fn builtin(model: Model, name: &str, params: Value) -> (Value, Model) {
    let headless = Arc::new(Headless::new(model, false));
    let host: Arc<dyn Host> = headless.clone();
    let script = builtins::find(name).expect("it is a built-in script");
    let report = execute(&host, Job::Builtin(script), &Options { params, ..Options::default() });
    (report, headless.model())
}

/// What is wrong with a design after it went each of the ways.
fn carried(name: &str, model: &Model) -> String {
    let (mut wrong, own) = (String::new(), facts(model));
    let mut same = |way: &str, back: &Model| differ(&format!("{name}, {way}"), &facts(back), &own, &mut wrong);
    let text = model.doc.to_json();
    let fresh = |text: &str| Model::new(Document::from_json(text).expect("it reads")).expect("it works out");
    same("from its text", &fresh(&text));
    let bytes = model.afresh().expect("it works out").packed().expect("nothing was changed");
    same("kept", &Model::unpacked(&text, &bytes).expect("it reads"));

    let mut notes = Vec::new();
    match Model::from_outline(&model.outline()) {
        Ok((back, _)) if back.doc.to_json() == text => {}
        Ok((back, _)) => {
            let is = back.doc.to_json();
            let line = text.lines().zip(is.lines()).find(|(a, b)| a != b);
            notes.push(format!("from its outline: {line:?}"));
        }
        Err(e) => notes.push(format!("from its outline: {e}")),
    }
    let empty = Model::new(Document::new(&model.doc.name, Units::Millimetres)).expect("an empty document evaluates");
    let (report, there) = builtin(empty, "push", json!({ "outline": model.outline() }));
    if report["ok"] == true && report["result"]["notes"] == json!([]) {
        same("pushed", &there);
    } else {
        notes.push(format!("pushed: {} {}", report["error"], report["result"]["notes"]));
    }
    let (report, _) = builtin(model.clone(), "pull", Value::Null);
    let result = &report["result"];
    if report["ok"] == true && result["notes"] == json!([]) && result["beyond"] == json!([]) {
        match Model::from_outline(&result["outline"]) {
            Ok((back, more)) if more.is_empty() => same("pulled", &back),
            other => notes.push(format!("pulled: {:?}", other.map(|(_, notes)| notes))),
        }
    } else {
        notes.push(format!("pulled: {} {} {}", report["error"], result["notes"], result["beyond"]));
    }

    // Every dimension a little larger, one after the other: that may not work out, but never otherwise
    // than it does from the text.
    for at in 0..model.doc.quantities().len() {
        let mut changed = model.clone();
        let name = model.doc.quantities()[at].3.name.clone();
        let grown = |doc: &mut Document| {
            for f in &mut doc.timeline {
                f.what.visit(&mut |_, _, q| {
                    if q.name == name {
                        q.expression = format!("({}) * 1.02 + 0.01", q.expression);
                    }
                });
            }
            Ok(())
        };
        if changed.change(0, grown).is_ok() {
            differ(&format!("{at} larger"), &facts(&changed), &facts(&fresh(&changed.doc.to_json())), &mut wrong);
        }
    }
    notes.iter().for_each(|note| wrong.push_str(&format!("{name}, {note}\n")));
    wrong
}

#[test]
fn tapers_lean_from_the_profile_both_ways() {
    let both = |a, b, s, t| {
        format!("return make(square(), (i) => i.setTwoSidesExtent(dist({a}), dist({b}), deg({s}), deg({t})))")
    };
    let [apart, turned, above, below] =
        [both(10, 20, 5, -3), both(10, 20, 5, -5), both(10, -4, 5, 5), both(-4, 10, 5, 5)];
    every(&[
        (
            "all of 20 mm",
            "return make(square(), (i) => i.setSymmetricExtent(mm(20), true, deg(12.34)))",
            [3.00269041, 14.11372649],
            10,
        ),
        (
            "20 mm each",
            "return make(square(), (i) => i.setSymmetricExtent(mm(20), false, deg(5)))",
            [5.56310963, 22.51620393],
            10,
        ),
        (
            "inwards",
            "return make(square(), (i) => i.setSymmetricExtent(mm(20), true, deg(-5)))",
            [1.67045672, 8.68930067],
            10,
        ),
        ("two angles", &apart, [2.79521758, 13.54312902], 10),
        // The walls go straight on, so they are one.
        ("the same slope", &turned, [2.56691921, 12.79509445], 6),
        // The end of one side is on the other: the profile is not in the solid, but still what the walls lean from.
        ("above the profile", &above, [0.75653348, 5.22970472], 6),
        ("below the profile", &below, [0.75653348, 5.22970472], 6),
        (
            "a circle",
            "return make(disc(0, 0, 1), (i) => i.setTwoSidesExtent(dist(10), dist(20), deg(5), deg(-3)))",
            [9.07208131, 24.74010463],
            4,
        ),
        (
            "a triangle",
            "return make(outline([[0, 0], [4, 0], [1, 3]]), (i) => i.setTwoSidesExtent(dist(15), dist(8), deg(8), deg(3)))",
            [15.91744926, 43.45745744],
            8,
        ),
        (
            "given as numbers, 5.7 and 11.5",
            "return make(square(), (i) => i.setTwoSidesExtent(dist(10), dist(10), value(0.1), value(0.2)))",
            [2.67500517, 12.75202498],
            10,
        ),
    ]);
}

#[test]
fn a_taper_that_leaves_nothing_ends_in_a_point_or_a_ridge() {
    let inwards = |profile: &str, by: f64, far: f64| {
        format!("return make({profile}, (i) => i.setOneSideExtent(dist({far}), UP, deg({by})))")
    };
    // Of an oblong it is a ridge: 2 by 1 at 45 degrees is half a cube between two halves of a pyramid.
    let oblong = inwards("outline([[0, 0], [2, 0], [2, 1], [0, 1]])", -45.0, 10.0);
    every(&[
        ("a square", &inwards("square()", -20.0, 30.0), [0.4579129, 3.92380440], 5),
        ("a circle", &inwards("disc(0, 0, 1)", -30.0, 30.0), [1.81379936, 9.42477796], 2),
        ("an oblong", &oblong, [0.25 + 1.0 / 6.0, 2.0 + 2.0 * 2f64.sqrt()], 5),
    ]);
    refused(&[
        ("NEEDS_FUSION", &inwards("outline([[0, 0], [3, 0], [3, 1], [1, 1], [1, 3], [0, 3]])", -45.0, 10.0)),
        // The two walls of a ring meet halfway, though each could go on.
        (
            "NEEDS_FUSION",
            "const s = sketch(); circle(s, 0, 0, 2); circle(s, 0, 0, 1.5); const ring = s.profiles.toArray().sort((a, b) => a.areaProperties().area - b.areaProperties().area)[0]; return make(ring, (i) => i.setOneSideExtent(dist(10), UP, deg(-30)))",
        ),
        ("less than 90 degrees", &inwards("square()", 90.0, 10.0)),
    ]);
}

/// What Fusion made of it ends elsewhere, so a pull says that it is there instead of making another.
#[test]
fn a_pull_lists_a_body_that_goes_through_everything_on_one_side() {
    let script = "box(-2, -2, 3, 3, 40); return make(square(), (i) => i.setTwoSidesExtent(dist(10), all()), CUT)";
    let text = build(script).expect("it is made").0.doc.to_json();
    for op in ["new", "join"] {
        let older = text.replace("\"operation\": \"cut\"", &format!("\"operation\": \"{op}\""));
        assert_ne!(older, text);
        let model = Model::new(Document::from_json(&older).expect("it reads")).expect("it works out");
        let (report, _) = builtin(model, "pull", Value::Null);
        let beyond = mahito_model::exchange::beyond(&report["result"]["outline"]);
        assert_eq!(beyond, ["Extrude2: a new body or a join that goes through everything"], "{report}");
    }
}

#[test]
fn one_side_goes_through_everything() {
    const TOWER: &str =
        "const s = sketch(); rect(s, -2, -2, 3, 3); make(prof(s), (i) => i.setTwoSidesExtent(dist(40), dist(30)));";
    let through =
        |sides: &str, op: &str| format!("{TOWER} return make(square(), (i) => i.setTwoSidesExtent({sides}), {op})");
    every(&[
        ("10 mm and all", &through("dist(10), all()", "CUT"), [171.0, 206.0], 11),
        ("all and 10 mm", &through("all(), dist(10)", "CUT"), [170.0, 210.0], 11),
        ("below and all", &through("dist(-10), all()", "CUT"), [173.0, 198.0], 11),
        ("both, leaning", &through("all(), all(), deg(5), deg(-3)", "CUT"), [165.39166203, 218.44930409], 14),
        (
            "10 mm and all, leaning",
            &through("dist(10), all(), deg(5), deg(2)", "CUT"),
            [170.14234257, 207.54942121],
            15,
        ),
        ("what they have in common", &through("all(), dist(10)", "INTERSECT"), [5.0, 22.0], 6),
    ]);
    refused(&[
        ("NEEDS_FUSION", &through("all(), dist(10)", "NEW")),
        ("NEEDS_FUSION", &through("all(), all()", "JOIN")),
        ("no body to go through", "return make(square(), (i) => i.setTwoSidesExtent(all(), dist(10)), CUT)"),
    ]);
}

#[test]
fn a_revolution_goes_both_ways_by_angles_of_their_own() {
    every(&[
        ("60 and 30", "return turn((i) => i.setTwoSideAngleExtent(deg(60), deg(30)))", [2.35619449, 11.42477796], 6),
        (
            "left of the axis",
            "return turn((i) => i.setTwoSideAngleExtent(deg(60), deg(30)), -2, -1)",
            [2.35619449, 11.42477796],
            6,
        ),
        ("from 20 to 60", "return turn((i) => i.setTwoSideAngleExtent(deg(60), deg(-20)))", [1.04719755, 6.1887902], 6),
        (
            "the other 20 to 60",
            "return turn((i) => i.setTwoSideAngleExtent(deg(-20), deg(60)))",
            [1.04719755, 6.1887902],
            6,
        ),
        (
            "a whole turn",
            "return turn((i) => i.setTwoSideAngleExtent(deg(200), deg(160)))",
            [9.42477796, 37.69911184],
            4,
        ),
        (
            "more than that",
            "return turn((i) => i.setTwoSideAngleExtent(deg(200), deg(200)))",
            [9.42477796, 37.69911184],
            4,
        ),
        ("against only", "return turn((i) => i.setTwoSideAngleExtent(deg(0), deg(60)))", [1.57079633, 8.28318531], 6),
        (
            "a number and an expression",
            "return turn((i) => i.setTwoSideAngleExtent(value(1), deg(12.34)))",
            [1.82317094, 9.29268375],
            6,
        ),
    ]);
    refused(&[("NEEDS_FUSION", "return turn((i) => i.setTwoSideAngleExtent(deg(20), deg(-60)))")]);
}

#[test]
fn an_extrusion_starts_away_from_its_profile() {
    every(&[
        ("up", "return from(off(10), (i) => i.setOneSideExtent(dist(20), UP))", [2.0, 10.0], 6),
        ("down", "return from(off(-10), (i) => i.setOneSideExtent(dist(20), DOWN))", [2.0, 10.0], 6),
        // The taper counts from there.
        (
            "leaning",
            "return from(off(10), (i) => i.setOneSideExtent(dist(20), UP, deg(5)))",
            [2.78155481, 12.25810196],
            6,
        ),
        ("both ways", "return from(off(10), (i) => i.setTwoSidesExtent(dist(20), dist(5)))", [2.5, 12.0], 6),
        ("symmetric", "return from(off(10), (i) => i.setSymmetricExtent(mm(10), true))", [1.0, 6.0], 6),
        (
            "through",
            "const s = sketch(); rect(s, -2, -2, 3, 3); make(prof(s), (i) => i.setTwoSidesExtent(dist(40), dist(30))); return from(off(10), (i) => i.setTwoSidesExtent(dist(10), all()), square(), CUT)",
            [170.0, 210.0],
            11,
        ),
        // Where it is, is what the next one touches.
        (
            "on another",
            "make(square(), (i) => i.setOneSideExtent(dist(10), UP)); return from(off(10), (i) => i.setOneSideExtent(dist(10), UP), square(), JOIN)",
            [2.0, 10.0],
            6,
        ),
        (
            "in a row",
            "const f = from(off(10), (i) => i.setOneSideExtent(dist(20), UP)), rows = root.features.rectangularPatternFeatures; return rows.add(rows.createInput(collection([f]), root.xConstructionAxis, value('3'), mm(20), F.PatternDistanceType.SpacingPatternDistanceType))",
            [4.0, 20.0],
            12,
        ),
    ]);
}

/// What the scripts with faces are written with: a box, and its flat face that looks some way.
const BOX: &str = r#"
const box = (x0, y0, x1, y1, h = 10, at = 0) => { const s = sketch(); rect(s, x0, y0, x1, y1); return from(off(at), (i) => i.setOneSideExtent(dist(h), UP), prof(s)).bodies.item(0) }
const flat = (body, x, y, z) => body.faces.toArray().find((f) => { const [, n] = f.evaluator.getNormalAtPoint(f.pointOnFace); return f.geometry.objectType.endsWith("Plane") && n.x * x + n.y * y + n.z * z > 1 - 1e-9 })
const top = (body) => flat(body, 0, 0, 1), under = (body) => flat(body, 0, 0, -1)
const up = (faces, op = NEW, by = 10) => extrudes.addSimple(faces, mm(by), op)
"#;

fn with_box(script: &str) -> String {
    format!("{BOX}{script}")
}

#[test]
fn a_flat_face_is_a_profile() {
    // The bodies that the faces are of count as well.
    every(&[
        ("the top", &with_box("return up(top(box(0, 0, 2, 1)))"), [4.0, 20.0], 12),
        ("joined", &with_box("return up(top(box(0, 0, 2, 1)), JOIN)"), [4.0, 16.0], 6),
        ("into its body", &with_box("return up(top(box(0, 0, 2, 1)), CUT, -5)"), [1.0, 7.0], 6),
        (
            "the underside, leaning",
            &with_box("return make(under(box(0, 0, 2, 1)), (i) => i.setOneSideExtent(dist(10), UP, deg(5)))"),
            [4.27267168, 20.9297595],
            12,
        ),
        ("a side", &with_box("return up(flat(box(0, 0, 2, 1), 1, 0, 0))"), [3.0, 16.0], 12),
        (
            "with a hole",
            &with_box("const b = box(0, 0, 2, 2); extrudes.addSimple(disc(1, 1, 0.5), mm(10), CUT); return up(top(b))"),
            [2.0 * 3.21460184, 2.0 * 17.57079633],
            14,
        ),
        (
            "two apart",
            &with_box("return up(collection([top(box(0, 0, 1, 1)), top(box(2, 0, 3, 1))]))"),
            [4.0, 24.0],
            24,
        ),
        // Fusion makes one side of two that are in line.
        (
            "two that touch",
            &with_box("return up(collection([top(box(0, 0, 1, 1)), top(box(1, 0, 3, 1))]))"),
            [6.0, 30.0],
            18,
        ),
        (
            "two that touch, joined",
            &with_box("return up(collection([top(box(0, 0, 1, 1)), top(box(1, 0, 3, 1))]), JOIN)"),
            [6.0, 22.0],
            6,
        ),
        (
            "over a profile",
            &with_box(
                "const a = box(0, 0, 2, 1), s = root.sketches.addWithoutEdges(plane(10)); rect(s, 1, 0, 3, 1); return up(collection([top(a), prof(s)]))",
            ),
            [5.0, 24.0],
            12,
        ),
        (
            "at two heights",
            &with_box("return up(collection([top(box(0, 0, 1, 1)), top(box(2, 0, 3, 1, 15))]))"),
            [4.5, 26.0],
            24,
        ),
        (
            "from below it",
            &with_box("return from(off(5), (i) => i.setOneSideExtent(dist(10), UP), under(box(0, 0, 2, 1)))"),
            [4.0, 20.0],
            12,
        ),
        (
            "both ways",
            &with_box("return make(top(box(0, 0, 2, 1)), (i) => i.setSymmetricExtent(mm(10), true))"),
            [4.0, 20.0],
            12,
        ),
        (
            "turned out of its body",
            &with_box(
                "const i = revolves.createInput(top(box(1, 0, 2, 1, 5, -5)), root.yConstructionAxis, NEW); i.setAngleExtent(false, deg(60)); return revolves.add(i)",
            ),
            [2.07079633, 12.28318531],
            12,
        ),
        (
            "and into it",
            &with_box(
                "const i = revolves.createInput(under(box(1, 0, 2, 1, 5)), root.yConstructionAxis, NEW); i.setAngleExtent(false, deg(60)); return revolves.add(i)",
            ),
            [2.07079633, 12.28318531],
            12,
        ),
        (
            "of a body that grows",
            &with_box(
                "const b = box(0, 0, 3, 3), f = up(top(b)); extrudes.item(0).extentOne.distance.expression = '20 mm'; if (Math.abs(f.bodies.item(0).boundingBox.maxPoint.z - 3) > 1e-9) throw new Error('it stayed'); return f",
            ),
            [27.0, 72.0],
            12,
        ),
    ]);
    refused(&[
        (
            "flat",
            &with_box(
                "const b = extrudes.addSimple(disc(0, 0, 1), mm(10), NEW).bodies.item(0); return up(b.faces.toArray().find((f) => f.geometry.objectType.endsWith('Cylinder')))",
            ),
        ),
        ("NEEDS_FUSION", &with_box("const b = box(0, 0, 1, 1); return up(collection([top(b), under(b)]))")),
        ("NEEDS_FUSION", &with_box("const b = box(0, 0, 1, 1); return up(collection([top(b), flat(b, 1, 0, 0)]))")),
    ]);
}

/// Fusion goes on with the outline a face had when it was picked, which nobody can see from the face.
#[test]
fn a_face_with_another_outline_than_it_had_is_not_followed() {
    let error = build(&with_box(
        "const b = box(0, 0, 2, 2), cut = extrudes.addSimple(disc(1, 1, 0.5), mm(10), CUT), f = up(top(b)); cut.isSuppressed = true; if (f.healthState === 0) throw new Error('it is well'); cut.isSuppressed = false; return f",
    ));
    let (_, bodies) = error.expect("it works out again");
    assert_eq!(sums(&bodies).1, 2 * 7);
}

/// The same for walls along an outline.
const WALLS: &str = r#"
const { Side1: IN, Center: MID, Side2: OUT } = F.ThinExtrudeWallLocation
const thin = (p, place, t, set = (i) => i.setOneSideExtent(dist(10), UP), other, u, op = NEW) => make(p, (i) => { set(i); if (other === undefined) i.setThinExtrude(place, mm(t)); else i.setThinExtrude(place, mm(t), other, mm(u)) }, op)
const oblong = () => outline([[0, 0], [2, 0], [2, 1], [0, 1]]), lean = (a) => (i) => i.setOneSideExtent(dist(10), UP, deg(a))
const both = (a, b, s = 0, t = 0) => (i) => i.setTwoSidesExtent(dist(a), dist(b), deg(s), deg(t))
const chain = (points) => { const s = sketch(); let last, first; for (let i = 1; i < points.length; i++) { last = line(s, last ? last.endSketchPoint : point(...points[i - 1], 0), point(...points[i], 0)); first ??= last } return root.createOpenProfile(first, true) }
const notched = () => outline([[0, 0], [4, 0], [4, 3], [2.2, 3], [2.2, 2.6], [1.8, 2.6], [1.8, 3], [0, 3]])
const half = (at, angle) => { const s = sketch(), a = arc(s, 0, 0, at, angle); line(s, a.startSketchPoint, a.endSketchPoint); return prof(s) }
const arc = (s, x, y, from, angle) => s.sketchCurves.sketchArcs.addByCenterStartSweep(point(x, y, 0), point(...from, 0), angle)
"#;

fn walled(script: &str) -> String {
    format!("{WALLS} return {script}")
}

fn walls(cases: &[Case]) {
    let scripts: Vec<String> = cases.iter().map(|(_, script, ..)| format!("{WALLS} return {script}")).collect();
    let cases = cases.iter().zip(&scripts).map(|((name, _, sizes, faces), script)| (*name, &**script, *sizes, *faces));
    every(&cases.collect::<Vec<_>>());
}

#[test]
fn a_thin_extrusion_is_a_wall_along_its_outline() {
    walls(&[
        ("inside", "thin(oblong(), IN, 1)", [0.56, 12.32], 10),
        ("in the middle", "thin(oblong(), MID, 1)", [0.6, 13.2], 10),
        ("outside", "thin(oblong(), OUT, 1)", [0.64, 14.08], 10),
        ("drawn the other way round", "thin(outline([[0, 0], [0, 1], [2, 1], [2, 0]]), IN, 1)", [0.56, 12.32], 10),
        ("a side in two pieces", "thin(outline([[0, 0], [1, 0], [2, 0], [2, 1], [0, 1]]), IN, 1)", [0.56, 12.32], 10),
        ("a circle", "thin(disc(0, 0, 1), IN, 1)", [0.5969026, 13.13185729], 4),
        ("a wide one", "thin(disc(0, 0, 1), MID, 19.9)", [12.50353876, 37.57344814], 4),
        (
            "a ring",
            "thin((() => { const s = sketch(); circle(s, 0, 0, 1); circle(s, 0, 0, 2); return s.profiles.toArray().find((p) => p.areaProperties().area > 5) })(), IN, 1)",
            [0.65973446 + 1.22522113, 14.51415806 + 26.95486497],
            8,
        ),
        ("downwards", "thin(oblong(), IN, 1, (i) => i.setOneSideExtent(dist(10), DOWN))", [0.56, 12.32], 10),
        ("symmetric", "thin(oblong(), IN, 1, (i) => i.setSymmetricExtent(mm(20), true))", [1.12, 23.52], 10),
        ("both ways", "thin(oblong(), IN, 1, both(10, 20), IN, 3)", [3.44, 33.28], 15),
        (
            "two at once",
            "thin(collection([square(), outline([[1, 0], [3, 0], [3, 1], [1, 1]])]), IN, 1)",
            [0.76, 16.72],
            10,
        ),
        // Corners stay sharp, however far that goes.
        ("a sharp corner", "thin(outline([[0, 0], [4, 0], [0, 0.4]]), OUT, 2)", [2.57018458, 30.84221492], 8),
        (
            "half a disc in two arcs",
            "thin((() => { const s = sketch(), a = arc(s, 0, 0, [1, 0], 1), b = s.sketchCurves.sketchArcs.addByCenterStartSweep(a.centerSketchPoint, a.endSketchPoint, Math.PI - 1); line(s, b.endSketchPoint, a.startSketchPoint); return prof(s) })(), OUT, 1)",
            [0.54956382, 12.087639],
            6,
        ),
        ("half a disc", "thin(half([1, 0], Math.PI), OUT, 2)", [1.16891881, 14.01764876], 6),
        ("inside half a disc", "thin(half([1, 0], Math.PI), IN, 2)", [0.88212137, 10.56401446], 6),
        (
            "more than half a disc",
            "thin(half([Math.cos(0.9), -Math.sin(0.9)], Math.PI + 1.8), OUT, 2)",
            [1.36358003, 16.36251901],
            6,
        ),
    ]);
}

#[test]
fn walls_go_through_everything_both_ways() {
    let cut = |other: &str| {
        format!("{WALLS} const s = sketch(); rect(s, -3, -3, 3, 3); make(prof(s), (i) => i.setTwoSidesExtent(dist(20), dist(20)))
            const f = make(outline([[-1, -1], [1, -1], [1, 1], [-1, 1]]), (i) => {{ i.setTwoSidesExtent(all(), all()); i.setThinExtrude(IN, mm(2){other}) }}, CUT); return {{ bodies: root.bRepBodies }}")
    };
    every(&[("two walls", &cut(", IN, mm(6)"), [134.4, 216.32], 21)]);
    refused(&[("each has a wall", &cut(""))]);
}

#[test]
fn what_vanishes_between_walls_is_left_out() {
    walls(&[
        ("an arm", "thin(outline([[0, 0], [3, 0], [3, 1], [2, 1], [2, 4], [0, 4]]), IN, 6)", [6.76, 34.72], 12),
        ("just an arm", "thin(outline([[0, 0], [3, 0], [3, 1], [2, 1], [2, 4], [0, 4]]), IN, 5)", [6.0, 34.0], 12),
        ("round a notch", "thin(notched(), IN, 3)", [4.08, 35.36], 18),
        ("over a notch", "thin(notched(), OUT, 3)", [4.72, 40.64], 14),
        ("just over a notch", "thin(notched(), OUT, 2)", [3.12, 36.64], 14),
    ]);
    refused(&[
        ("so thick", &walled("thin(oblong(), IN, 6)")),
        ("so thick", &walled("thin(oblong(), IN, 5)")),
        ("so thick", &walled("thin(disc(0, 0, 1), IN, 10)")),
        ("above zero", &walled("thin(oblong(), IN, 0)")),
        ("NEEDS_FUSION", &walled("thin(oblong(), IN, 1, both(10, 20), OUT, 2)")),
        ("each has a wall", &walled("thin(oblong(), IN, 1, both(10, 20))")),
    ]);
}

#[test]
fn a_wall_that_leans_is_as_thick_as_it_is_square_to_itself() {
    walls(&[
        ("inside", "thin(oblong(), IN, 1, lean(5))", [0.59711487, 13.13652723], 10),
        ("outside", "thin(oblong(), OUT, 1, lean(5))", [0.67772722, 14.90999874], 10),
        ("in the middle", "thin(oblong(), MID, 1, lean(5))", [0.63742104, 14.02326299], 10),
        ("a circle", "thin(disc(0, 0, 1), IN, 1, lean(5))", [0.62665258, 13.78635669], 4),
        (
            "a triangle",
            "thin(outline([[0, 0], [4, 0], [1, 3]]), IN, 2.5, (i) => i.setOneSideExtent(dist(20), UP, deg(7)))",
            [5.72806071, 51.55254642],
            8,
        ),
    ]);
}

/// What is open between them can grow a new part on the way. Where a part closes Fusion ends the whole wall.
#[test]
fn walls_that_lean_come_apart_on_the_way() {
    const ARM: &str = "outline([[0, 0], [6, 0], [6, 1], [3, 1], [3, 3], [0, 3]])";
    const NOTCH: &str = "outline([[0, 0], [6, 0], [6, 3], [3.4, 3], [3.4, 1], [2.6, 1], [2.6, 3], [0, 3]])";
    let arm = |place: &str, angle: i32| {
        format!("thin({ARM}, {place}, 6, (i) => i.setOneSideExtent(dist(20), UP, deg({angle})))")
    };
    let notch = |place: &str, angle: i32| format!("thin({NOTCH}, {place}, 5, lean({angle}))");
    walls(&[
        ("an arm opens", &arm("IN", 20), [23.28494892, 98.32580929], 14),
        ("an arm that is open", &arm("OUT", 20), [29.96612468, 129.85320694], 14),
        ("a notch opens", &notch("OUT", -20), [11.96789868, 70.30946676], 17),
        ("a notch that is open", &notch("IN", -20), [8.80068786, 50.96649333], 18),
        ("a notch that is closed", &notch("OUT", 20), [12.35679188, 74.90922425], 14),
        (
            "both ways",
            &format!("thin({ARM}, IN, 6, (i) => i.setSymmetricExtent(mm(40), true, deg(20)))"),
            [46.56989784, 178.58898474],
            26,
        ),
        (
            "down",
            &format!("thin({ARM}, IN, 6, (i) => i.setOneSideExtent(dist(20), DOWN, deg(20)))"),
            [23.28494892, 98.32580929],
            14,
        ),
    ]);
    refused(&[("NEEDS_FUSION", &walled(&arm("IN", -20))), ("NEEDS_FUSION", &walled(&arm("OUT", -20)))]);
}

#[test]
fn a_wall_goes_along_curves_that_do_not_close() {
    let [ell, back] = ["[[0, 0], [3, 0], [3, 2]]", "[[3, 2], [3, 0], [0, 0]]"];
    walls(&[
        ("inside", &format!("thin(chain({ell}), IN, 2)"), [0.96, 11.92], 8),
        ("drawn backwards", &format!("thin(chain({back}), IN, 2)"), [0.96, 11.92], 8),
        ("in the middle", &format!("thin(chain({ell}), MID, 2)"), [1.0, 12.4], 8),
        ("outside", &format!("thin(chain({ell}), OUT, 2)"), [1.04, 12.88], 8),
        ("down", &format!("thin(chain({ell}), IN, 2, (i) => i.setOneSideExtent(dist(10), DOWN))"), [0.96, 11.92], 8),
        ("both ways", &format!("thin(chain({ell}), IN, 2, both(10, 10), IN, 2)"), [1.92, 21.92], 8),
        ("a line", "thin(chain([[0, 0], [3, 0]]), IN, 2)", [0.6, 7.6], 6),
        ("a line in two pieces", "thin(chain([[0, 0], [1, 0], [2, 0]]), IN, 1)", [0.2, 4.6], 6),
        ("a corner after two pieces", "thin(chain([[0, 0], [1, 0], [2, 0], [2, 1]]), IN, 1)", [0.29, 6.58], 8),
        ("a U", "thin(chain([[0, 2], [0, 0], [3, 0], [3, 2]]), IN, 2)", [1.32, 16.24], 10),
        ("an S", "thin(chain([[0, 0], [2, 0], [2, 2], [4, 2]]), IN, 2)", [1.2, 14.8], 10),
        ("a shallow bend", "thin(chain([[0, 0], [3, 0], [6, 1]]), IN, 2)", [1.22596443, 15.11157311], 8),
        (
            "an arc",
            "thin((() => { const s = sketch(); return root.createOpenProfile(arc(s, 0, 0, [1, 0], Math.PI / 2), true) })(), IN, 2)",
            [0.28274334, 3.79292007],
            6,
        ),
    ]);
    refused(&[
        ("NEEDS_FUSION", &walled(&format!("thin(chain({ell}), IN, 2, lean(5))"))),
        ("only a thin extrusion", &walled(&format!("extrudes.addSimple(chain({ell}), mm(10), NEW)"))),
        ("NEEDS_FUSION", &walled("thin(chain([[0, 2], [0, 0], [3, 0], [3, 2]]), IN, 16)")),
    ]);
}

/// Which side of an open profile is its inside: read off from the box round the wall.
#[test]
fn the_inside_of_an_open_profile_is_what_it_bounds() {
    let boxes = |points: &str| {
        let script = format!(
            "{WALLS} const f = thin(chain({points}), IN, 2), b = f.bodies.item(0).boundingBox; return {{ bodies: {{ toArray: () => [{{ volume: b.minPoint.x, area: b.minPoint.y, faces: {{ count: b.maxPoint.y }} }}] }} }}"
        );
        let (_, found) = build(&script).expect(points);
        [0, 1, 2].map(|i| (found[0][i].as_f64().expect("a number") * 1e6).round() / 1e6)
    };
    // From -x, from -y and to y, as Fusion has it.
    for (points, wanted) in [
        ("[[0, 0], [0, 3]]", [-0.2, 0.0, 3.0]),
        ("[[0, 0], [-3, 0]]", [-3.0, -0.2, 0.0]),
        ("[[0, 0], [0, -3]]", [0.0, -3.0, 0.0]),
        ("[[0, 0], [2, 0], [2, 2], [4, 2]]", [0.0, 0.0, 2.2]),
        ("[[4, 2], [2, 2], [2, 0], [0, 0]]", [0.0, -0.2, 2.0]),
        ("[[0, 0], [3, 0], [3, 1], [4, 1]]", [0.0, 0.0, 1.2]),
        ("[[4, 1], [3, 1], [3, 0], [0, 0]]", [0.0, 0.0, 1.2]),
        ("[[0, 0], [1, 0], [1, 1], [4, 1]]", [0.0, -0.2, 1.0]),
        ("[[0, 0], [1, 0], [1, -1], [4, -1]]", [0.0, -1.0, 0.2]),
        ("[[6, -1], [3, 0], [0, 0]]", [0.0, -1.189737, 0.0]),
    ] {
        assert_eq!(boxes(points), wanted, "{points}");
    }
}

/// A picture has the sketches in it that nothing was made from.
#[test]
fn a_sketch_with_a_wall_along_it_is_used() {
    let folder = std::env::temp_dir().join(format!("mahito-extrudes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("there is a folder for what is temporary");
    let picture = |name: &str, script: &str| {
        let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
        let host: Arc<dyn Host> = Arc::new(Headless::new(empty, false));
        let library = include_str!("../../../parity/lib.js");
        let script = format!(
            "{library}{SHORT};(() => {{ {WALLS}{script} }})(); app.activeViewport.saveAsImageFile('{name}', 300, 200)"
        );
        let options = Options { project: Some(folder.clone()), ..Options::default() };
        let report = execute(&host, Job::Script(&script), &options);
        assert_eq!(report["ok"], true, "{report}");
        std::fs::read(folder.join(name)).expect("it was written")
    };
    let along = picture("along.png", "thin(chain([[0, 0], [3, 0]]), IN, 2)");
    let filled = picture("filled.png", "make(outline([[0, 0], [3, 0], [3, 0.2], [0, 0.2]]), lean(0))");
    let loose = picture("loose.png", "thin(chain([[0, 0], [3, 0]]), IN, 2); chain([[0, 1], [3, 1]])");
    std::fs::remove_dir_all(&folder).expect("it is ours");
    assert!(along == filled, "the line that the wall is along is not drawn");
    assert!(along != loose, "one with nothing along it is");
}

/// Fusion ends such a body where the visible design does.
#[test]
fn a_body_goes_through_everything_on_neither_side() {
    let tower = "const s = sketch(); rect(s, -2, -2, 3, 3); make(prof(s), (i) => i.setOneSideExtent(dist(40), UP))";
    let all = |sides: &str, op: &str| format!("{tower}\nreturn make(square(), (i) => {sides}, {op})");
    refused(&[
        ("NEEDS_FUSION", &all("i.setTwoSidesExtent(all(), all())", "JOIN")),
        ("NEEDS_FUSION", &all("i.setTwoSidesExtent(all(), all(), deg(5), deg(5))", "NEW")),
    ]);
}

/// Zero can be a parameter that is something else later.
#[test]
fn a_taper_that_is_zero_for_now_is_kept() {
    let script =
        "const s = sketch(); rect(s, -3, -3, 3, 3); make(prof(s), (i) => i.setTwoSidesExtent(dist(20), dist(20)))
        design.userParameters.add('tilt', value('0 deg'), 'deg', '')
        const f = make(square(), (i) => i.setTwoSidesExtent(all(), all(), value('tilt'), value('tilt')), CUT)
        design.userParameters.itemByName('tilt').expression = '5 deg'
        return f";
    let (model, bodies) = build(script).expect("it is made");
    // Fusion's own is this wide on each side: a square of 1 that grows by 2 tan 5 degrees in 20 mm.
    let (b, h) = (1.0 + 4.0 * 5f64.to_radians().tan(), 2.0);
    assert!((sums(&bodies).0[0] - (144.0 - 2.0 * h / 3.0 * (1.0 + b + b * b))).abs() < 1e-8, "{bodies}");
    assert_eq!(carried("tilt", &model), "");
}

/// Copies of what these make are the same, wherever they go, and with what was done to them.
const COPIES: &str = r#"
const mirrored = (what, plane, combine = false) => { const all = root.features.mirrorFeatures, i = all.createInput(collection(what), plane); i.isCombine = combine; return all.add(i) }
const row = (what, set = () => {}, along = root.xConstructionAxis) => { const all = root.features.rectangularPatternFeatures, i = all.createInput(collection(what), along, value("4"), mm(50), F.PatternDistanceType.SpacingPatternDistanceType); set(i); return all.add(i) }
// Two on one side and one on the other, of which one is left out.
const gap = (what) => { const r = row(what, (i) => { i.isSymmetricInDirectionOne = true }); r.timelineObject.rollTo(true); r.suppressedElementsIds = [2]; design.timeline.moveToEnd(); return r }
const round = (what) => { const all = root.features.circularPatternFeatures, i = all.createInput(collection(what), root.zConstructionAxis); i.quantity = value("3"); return all.add(i) }
const follow = (what, turned = false) => {
  const s = sketch(), path = root.features.createPath(line(s, point(5, 5, 0), point(5, 30, 0)), false), all = root.features.pathPatternFeatures
  const i = all.createInput(collection(what), path, value("3"), mm(50), F.PatternDistanceType.SpacingPatternDistanceType); i.isOrientationAlongPath = turned
  return all.add(i)
}
const thin = (set, p = square(1, 2), op = NEW) => make(p, (i) => { i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1)); set(i) }, op)
const shape = (b) => [b.volume, b.area, b.faces.count, b.edges.count]
"#;

#[test]
fn copies_of_the_new_ways_are_as_their_originals() {
    let wrong: String = std::thread::scope(|scope| {
        let one = |make: &str, copy: &str, apart: usize| {
            let script = format!(
                "{COPIES} const f = {make}, own = [shape(f.bodies.toArray().at(-1))], n = root.bRepBodies.count; {copy};
                return [own, root.bRepBodies.toArray().slice(n).map(shape)]"
            );
            let (model, told) = ask(&script).unwrap_or_else(|e| panic!("{make}, {copy}: {e}"));
            let mut wrong = String::new();
            let want: Vec<Value> = (0..apart).flat_map(|_| told[0].as_array().unwrap().clone()).collect();
            differ(&format!("{make}, {copy}"), &told[1], &json!(want), &mut wrong);
            wrong + &carried(&format!("{make}, {copy}"), &model)
        };
        let running: Vec<_> = [
            "thin((i) => i.setOneSideExtent(dist(10), UP))",
            "thin((i) => i.setSymmetricExtent(mm(10), true, deg(8)))",
            "make(square(1, 2), (i) => i.setSymmetricExtent(mm(10), true, deg(10)))",
            "make(square(1, 2), (i) => i.setTwoSidesExtent(dist(10), dist(5), deg(8), deg(-5)))",
            "from(off(5), (i) => i.setDistanceExtent(false, mm(-10)), square(1, 2))",
            "from(off(5), (i) => i.setOneSideExtent(dist(10), UP, deg(10)), square(1, 2))",
            "make(extrudes.addSimple(square(1, 2), mm(10), NEW).faces.item(0), (i) => i.setDistanceExtent(false, mm(10)))",
            "turn((i) => i.setTwoSideAngleExtent(deg(60), deg(30)))",
        ]
        .into_iter()
        .flat_map(|make| {
            [("gap([f])", 2), ("round([f])", 2), ("follow([f])", 2), ("mirrored([f], plane(70, YZ))", 1)]
                .map(|(copy, apart)| scope.spawn(move || one(make, copy, apart)))
        })
        .collect();
        running.into_iter().map(|t| t.join().unwrap_or_else(|_| "a case panicked\n".into())).collect()
    });
    assert!(wrong.is_empty(), "{wrong}");
}

/// On a plate of 300 by 40 mm, 10 mm thick.
const PLATE: &str = r#"
const on = (() => { const s = sketch(); rect(s, -10, 0, 20, 4); return extrudes.addSimple(prof(s), mm(10), NEW).bodies.item(0) })()
const near = (x, y, z) => on.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
const hollow = (f) => { const all = root.features.shellFeatures, b = f.bodies.item(0), i = all.createInput(collection([b.faces.toArray().find((f) => f.geometry.normal?.z > 0.9)]), false); i.insideThickness = mm(1); return all.add(i) }
const combined = (f) => { const all = root.features.combineFeatures, i = all.createInput(on, collection([f.bodies.item(0)])); i.operation = CUT; return all.add(i) }
"#;

/// What was done to the original is done to each copy.
#[test]
fn what_is_done_to_the_new_ways_is_repeated_with_them() {
    let round = 0.04 * (1.0 - std::f64::consts::FRAC_PI_4);
    for (made, volume) in [
        // A wall on the plate with a corner rounded, and one below it.
        (
            "const f = thin((i) => i.setOneSideExtent(dist(10), UP), square(1, 2, plane(10)), JOIN); gap([f, fillet([near(1, 1, 1.5)], '2 mm')])",
            120.0 + 3.0 * (0.36 - round),
        ),
        (
            "const f = from(off(10), (i) => i.setDistanceExtent(false, mm(10)), square(1, 2), JOIN); gap([f, fillet([near(1, 1, 1.5)], '2 mm')])",
            120.0 + 3.0 * (1.0 - round),
        ),
        (
            "const f = from(off(5), (i) => i.setOneSideExtent(all(), UP), square(1, 2), CUT); gap([f, fillet([near(1, 1, 0.75)], '2 mm')])",
            120.0 - 3.0 * (0.5 - round / 2.0),
        ),
        (
            "const f = make(square(1, 2), (i) => i.setTwoSidesExtent(dist(4), all()), CUT); mirrored([f], plane(50, YZ))",
            120.0 - 2.0 * 0.4,
        ),
        (
            "const f = from(off(20), (i) => i.setDistanceExtent(false, mm(10)), square(1, 2)); gap([f, hollow(f)])",
            120.0 + 3.0 * (1.0 - 0.64 * 0.9),
        ),
        (
            "const f = from(off(5), (i) => i.setDistanceExtent(false, mm(10)), square(1, 2)); row([f, combined(f)], (i) => { i.isSymmetricInDirectionOne = true })",
            120.0 - 4.0 * 0.5,
        ),
    ] {
        let script =
            format!("{COPIES}{PLATE} {made}; return root.bRepBodies.toArray().reduce((n, b) => n + b.volume, 0)");
        let (model, told) = ask(&script).unwrap_or_else(|e| panic!("{made}: {e}"));
        assert!((told.as_f64().unwrap() - volume).abs() < 1e-7, "{made}: {told}, wanted {volume}");
        assert_eq!(carried(made, &model), "");
    }
}
