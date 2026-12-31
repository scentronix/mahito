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
