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
        (
            "into a component of its own",
            &format!(
                "thin(chain({ell}), IN, 2, undefined, undefined, 0, F.FeatureOperations.NewComponentFeatureOperation)"
            ),
            [0.96, 11.92],
            8,
        ),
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

/// Which way the edges in level planes run. `runs` has them by how high they are, or how far they are turned: of each
/// `+` if it goes along x, along y or, if it is round, to the left, the straight ones first and from left to right.
const RUNS: &str = r#"
const one = (d, taper = 0, way = UP) => (i) => i.setOneSideExtent(dist(d), way, deg(taper)), both = (i) => i.setSymmetricExtent(mm(10), false)
const to = (z, way = UP, taper = 0) => (i) => i.setOneSideExtent(F.ToEntityExtentDefinition.create(plane(z), false), way, deg(taper))
const two = (a, b, s = 0, t = 0) => (i) => i.setTwoSidesExtent(dist(a), dist(b), deg(s), deg(t)), on = (z) => F.FromEntityStartDefinition.create(plane(z), mm(0))
const { Side1: IN, Center: MID, Side2: OUT } = F.ThinExtrudeWallLocation
let back = false
const drawn = (s, a, b) => (back ? line(s, b, a) : line(s, a, b))
const plate = (x = 0, hole = true) => {
  const s = sketch(), p = (a, b) => point(x + a, b, 0)
  drawn(s, p(0, 0), p(2, 0)); drawn(s, p(0, 2), p(2, 2)); drawn(s, p(2, 0), p(2, 2)); s.sketchCurves.sketchArcs.addByThreePoints(p(0, 0), p(-1, 1), p(0, 2))
  if (hole) circle(s, x + 1, 1, 0.3)
  return s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]
}
const wall = (place, set, hole = false) => make(plate(0, hole), (i) => { set(i); i.setThinExtrude(place, mm(1)) })
const along_ = (points, place, set, round) => {
  const s = sketch(), at = [point(...points[0], 0)], all = []
  for (const p of points.slice(1)) { const l = drawn(s, at.at(-1), point(...p, 0)); at.push(back ? l.startSketchPoint : l.endSketchPoint); all.push(l) }
  if (round) all.push(s.sketchCurves.sketchArcs.addByThreePoints(at.at(-1), point(1, 3, 0), point(0, 2, 0)))
  return make(root.createOpenProfile(collection(all), false), (i) => { set(i); i.setThinExtrude(place, mm(1)) })
}
const angles = (a, b) => (i) => i.setTwoSideAngleExtent(deg(a), deg(b))
const corners = [[0, 0], [2, 0], [2, 2], [0, 2]], spin = (set, on = false) => {
  const i = revolves.createInput(on ? outline(back ? corners.toReversed() : corners) : plate(3), root.yConstructionAxis, NEW); set(i); return revolves.add(i)
}
const runs = (f) => {
  const turned = f.objectType.includes("Revolve"), far = (p) => Math.hypot(p.x, p.z), out = []
  const put = (p) => (turned ? { h: far(p) > 1e-6 ? Math.atan2(-p.z, p.x) * 180 / Math.PI : 0, x: far(p), y: p.y } : { h: p.z * 10, x: p.x, y: p.y })
  for (const e of f.bodies.toArray().flatMap((b) => b.edges.toArray())) {
    const g = e.geometry
    if (g.objectType.endsWith("3D") && !g.objectType.endsWith("Line3D")) {
      const c = put(g.center), a = turned ? c.h * Math.PI / 180 : 0, up = g.normal.x * Math.sin(a) + g.normal.z * Math.cos(a)
      if (Math.abs(up) > 0.9) out.push([c.h, 1, c.x, c.y, g.radius, up])
    } else {
      const [p, q] = [g.startPoint, g.endPoint].map(put), dx = q.x - p.x, dy = q.y - p.y
      if (turned || Math.abs(p.h - q.h) < 1e-6) out.push([(p.x > q.x ? p : q).h, 0, (p.x + q.x) / 2, (p.y + q.y) / 2, 0, Math.abs(dx) > Math.abs(dy) ? dx : dy])
    }
  }
  const all = out.map(([h, ...rest]) => [Math.round(h), ...rest.map((v, i) => (i === 4 ? v : Math.round(v * 100)))])
  all.sort((a, b) => a.map((v, i) => v - b[i]).find((d) => d !== 0) ?? 0)
  return [...new Set(all.map(([h]) => h))].map((h) => `${h}:` + all.filter((e) => e[0] === h).map((e) => (e[5] > 0 ? "+" : "-")).join("")).join(" ")
}
"#;

/// What each way makes of an outline drawn to and fro, and of the same with its lines drawn the other way round.
#[test]
fn edges_run_as_in_fusion() {
    let cases = [
        ("up", "one(10)", ["0:++++- 10:+-++-", "0:---+- 10:+-++-"]),
        ("up, taper", "one(10, 5)", ["0:+++++ 10:-+---", "0:---++ 10:-+---"]),
        ("down", "one(10, 0, DOWN)", ["-10:-+--+ 0:++++-", "-10:-+--+ 0:---+-"]),
        ("down, taper", "one(10, 5, DOWN)", ["-10:+-+++ 0:++++-", "-10:+-+++ 0:---+-"]),
        ("offset", "(i) => { i.startExtent = off(5); one(10)(i) }", ["5:++++- 15:+-++-", "5:---+- 15:+-++-"]),
        ("offset, taper", "(i) => { i.startExtent = off(5); one(10, 5)(i) }", ["5:+++++ 15:-+---", "5:---++ 15:-+---"]),
        (
            "offset below, down",
            "(i) => { i.startExtent = off(-5); one(10, 0, DOWN)(i) }",
            ["-15:-+--+ -5:++++-", "-15:-+--+ -5:---+-"],
        ),
        ("to a level face", "to(20)", ["0:++++- 20:+-++-", "0:---+- 20:+-++-"]),
        ("down to a level face", "to(-20, DOWN)", ["-20:-+--+ 0:++++-", "-20:-+--+ 0:---+-"]),
        ("up to a level face, taper", "to(20, UP, 5)", ["0:+++++ 20:+-++-", "0:---++ 20:+-++-"]),
        (
            "from a level face",
            "(i) => { i.startExtent = on(-10); one(20)(i) }",
            ["-10:-+--+ 10:+-++-", "-10:-+--+ 10:+-++-"],
        ),
        (
            "from a face above, up",
            "(i) => { i.startExtent = on(10); one(10)(i) }",
            ["10:-+--+ 20:+-++-", "10:-+--+ 20:+-++-"],
        ),
        (
            "from a face above, down",
            "(i) => { i.startExtent = on(30); one(10, 0, DOWN)(i) }",
            ["20:-+--+ 30:+-++-", "20:-+--+ 30:+-++-"],
        ),
        (
            "from a face below, up, taper",
            "(i) => { i.startExtent = on(-10); one(20, 5)(i) }",
            ["-10:-+--+ 10:-+---", "-10:-+--+ 10:-+---"],
        ),
        (
            "symmetric, taper",
            "(i) => i.setSymmetricExtent(mm(10), false, deg(5))",
            ["-10:+-+++ 0:+++++ 10:-+---", "-10:+-+++ 0:---++ 10:-+---"],
        ),
        ("two sides, tapers", "two(10, 5, 5, -3)", ["-5:+-+++ 0:+++++ 10:-+---", "-5:+-+++ 0:---++ 10:-+---"]),
        ("both ways, one taper", "two(10, 5, 5, 0)", ["-5:-+--+ 0:+++++ 10:-+---", "-5:-+--+ 0:---++ 10:-+---"]),
        ("both ways, the other taper", "two(10, 5, 0, 5)", ["-5:+-+++ 0:++++- 10:+-++-", "-5:+-+++ 0:---+- 10:+-++-"]),
        ("both ways, one slope", "two(10, 5, 5, -5)", ["-5:+-+++ 10:-+---", "-5:+-+++ 10:-+---"]),
        ("two sides, above", "two(20, -10)", ["10:+-++- 20:+-++-", "10:+-++- 20:+-++-"]),
        ("two sides, below", "two(-10, 20)", ["-20:-+--+ -10:-+--+", "-20:-+--+ -10:-+--+"]),
        ("above, tapers", "two(20, -10, 5, 5)", ["10:+-++- 20:-+---", "10:+-++- 20:-+---"]),
        ("below, tapers", "two(-10, 20, 5, 5)", ["-20:+-+++ -10:-+--+", "-20:+-+++ -10:-+--+"]),
        ("wall inside", "wall(IN, one(10))", ["0:+-++++++ 10:-++--+-+", "0:+---+-++ 10:-++--+-+"]),
        ("wall, down", "wall(IN, one(10, 0, DOWN))", ["-10:+--++-+- 0:-+++-+-+", "-10:+--++-+- 0:-+-----+"]),
        ("wall, taper", "wall(IN, one(10, 5))", ["0:+-++++++ 10:-+-+----", "0:+---+-++ 10:-+-+----"]),
        ("wall inside, both ways", "wall(IN, both)", ["-10:+--++-+- 10:-++--+-+", "-10:+--++-+- 10:-++--+-+"]),
        ("wall centre", "wall(MID, one(10))", ["0:+--++-++ 10:-+-+---+", "0:+--++-++ 10:-+-+---+"]),
        ("wall outside", "wall(OUT, one(10))", ["0:+--++-++ 10:-+-+---+", "0:+--++-++ 10:-+-+---+"]),
        ("wall outside, down", "wall(OUT, one(10, 0, DOWN))", ["-10:+--++-+- 0:-+-+---+", "-10:+--++-+- 0:-+-+---+"]),
        ("wall outside, taper", "wall(OUT, one(10, 5))", ["0:+--++-++ 10:-+-+----", "0:+--++-++ 10:-+-+----"]),
        ("wall outside, both ways", "wall(OUT, both)", ["-10:+--++-+- 10:-+-+---+", "-10:+--++-+- 10:-+-+---+"]),
        (
            "wall inside, with a hole",
            "wall(IN, one(10), true)",
            ["0:+-++++++-- 10:-++--+-+-+", "0:+---+-++-- 10:-++--+-+-+"],
        ),
        (
            "wall outside, with a hole",
            "wall(OUT, one(10), true)",
            ["0:+--++-++-- 10:-+-+---+-+", "0:+--++-++-- 10:-+-+---+-+"],
        ),
        ("wall along a line", "along_([[0, 0], [2, 0]], IN, one(10))", ["0:-++- 10:-++-", "0:+--+ 10:+--+"]),
        ("line, centre", "along_([[0, 0], [2, 0]], MID, one(10))", ["0:-++- 10:-++-", "0:+--+ 10:+--+"]),
        ("line, side 2", "along_([[0, 0], [2, 0]], OUT, one(10))", ["0:-++- 10:-++-", "0:+--+ 10:+--+"]),
        ("line, down", "along_([[0, 0], [2, 0]], IN, one(10, 0, DOWN))", ["-10:-++- 0:-++-", "-10:+--+ 0:+--+"]),
        ("line, both ways", "along_([[0, 0], [2, 0]], IN, both)", ["-10:-++- 10:-++-", "-10:+--+ 10:+--+"]),
        (
            "corner, side 1",
            "along_([[0, 0], [2, 0], [2, 2]], IN, one(10))",
            ["0:-+++++ 10:-+++++", "0:----+- 10:-+++++"],
        ),
        (
            "corner and arc, centre",
            "along_([[0, 0], [2, 0], [2, 2]], MID, one(10), true)",
            ["0:--++++++ 10:--++++++", "0:------++ 10:--++++++"],
        ),
        ("turned to YZ", "spin((i) => i.setOneSideToExtent(YZ))", ["-90:+-++- 0:++++-", "-90:+-++- 0:---+-"]),
        ("turned 90 and -30", "spin(angles(90, -30))", ["-90:+-++- -30:+-++-", "-90:+-++- -30:+-++-"]),
        ("turned -30 and 90", "spin(angles(-30, 90))", ["30:-+--+ 90:-+--+", "30:-+--+ 90:-+--+"]),
        ("on the axis, 50 and 20", "spin(angles(50, 20), true)", ["-50:+-+ 0:- 20:-+-", "-50:+-+ 0:+ 20:-+-"]),
        ("on the axis, to YZ", "spin((i) => i.setOneSideToExtent(YZ), true)", ["-90:+-+ 0:++-+", "-90:+-+ 0:+-+-"]),
    ];
    for turned in [false, true] {
        let made: Vec<String> = cases
            .iter()
            .map(|(_, set, _)| {
                let whole = ["wall(", "along_(", "spin("].iter().any(|own| set.starts_with(own));
                if whole { format!("() => {set}") } else { format!("() => make(plate(), {set})") }
            })
            .collect();
        let script = format!("{RUNS} back = {turned}; return [{}].map((f) => runs(f()))", made.join(",\n"));
        let (_, all) = ask(&script).unwrap_or_else(|e| panic!("{e}"));
        let wrong: Vec<String> = cases
            .iter()
            .enumerate()
            .filter(|(i, (_, _, want))| all[*i] != want[usize::from(turned)])
            .map(|(i, (name, _, want))| format!("{name}, {turned}: {} for {}", all[i], want[usize::from(turned)]))
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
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

/// The bodies of a cut, join or intersection are chosen when it is made. None of what changes later about how
/// far it goes, where it starts or how thick it is takes another one.
#[test]
fn a_changed_extent_keeps_its_bodies() {
    // Two plates of 16 cm³ on top of each other, and a square above them that is cut into the upper one.
    let plates = "
        box(0, 0, 4, 4, '10 mm')
        const on = sketch(plane(10)); rect(on, 0, 0, 4, 4); extrude(prof(on), '10 mm')
        const top = square(1, 2, plane(20))";
    let deeper = [
        (
            "through everything above",
            "const it = make(top, (i) => i.setTwoSidesExtent(all(), dist(5), deg(0), deg(0)), CUT)
             it.extentTwo.distance.expression = '15 mm'",
            15.0,
        ),
        (
            "leaning",
            "const it = make(top, (i) => i.setTwoSidesExtent(dist(5), dist(5), deg(5), deg(0)), CUT)
             it.extentTwo.distance.expression = '15 mm'",
            15.0,
        ),
        (
            "from an offset",
            "const it = from(off(5), (i) => i.setDistanceExtent(false, mm(-10)), top, CUT)
             it.startExtent.offset.expression = '-5 mm'",
            15.5,
        ),
        (
            "thin",
            "const it = make(top, (i) => { i.setDistanceExtent(false, mm(-5)); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1)) }, CUT)
             it.extentOne.distance.expression = '-15 mm'",
            15.64,
        ),
        (
            "from a face",
            "const s = sketch(plane(20)); rect(s, 1, 1, 2, 2); const post = extrude(prof(s), '5 mm').bodies.item(0)
             const it = make(flat(post, 'z', false), (i) => i.setDistanceExtent(false, mm(5)), CUT)
             it.extentOne.distance.expression = '15 mm'",
            15.5,
        ),
    ];
    let volumes = |script: &str| {
        let (model, _) = build(&format!("{script}\nreturn it")).unwrap_or_else(|e| panic!("{script}: {e}"));
        let wrong = carried(script, &model);
        assert!(wrong.is_empty(), "{wrong}");
        model.bodies().iter().map(|b| b.brep().volume).collect::<Vec<_>>()
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    for (name, script, left) in deeper {
        let is = volumes(&format!("{plates}\n{script}"));
        // The thin one leaves a plug of the upper plate as well, and the post with the face has 0.5 cm³.
        assert!(near(is[0], 16.0) && near(is[1..].iter().sum(), left), "{name}: {is:?}");
    }
    // One of two blocks on either side of the profile, which a revolution then turns to as well.
    let blocks = "
        const block = (z) => { const s = sketch(plane(z)); rect(s, 0, 0, 3, 2); extrude(prof(s), '5 mm') }
        block(5); block(-10)";
    let turned = |change: &str| {
        volumes(&format!(
            "{blocks}\nconst s = sketch(); rect(s, 1, 0, 2, 1)
             const input = revolves.createInput(prof(s), root.yConstructionAxis, CUT)
             input.setTwoSideAngleExtent(deg(90), deg(5)); const it = revolves.add(input); {change}"
        ))
    };
    let (was, is) = (turned(""), turned("it.extentDefinition.angleTwo.expression = '90 deg'"));
    assert!(was[0] < 2.9 && near(was[1], 3.0) && is.iter().zip(&was).all(|(a, b)| near(*a, *b)), "{was:?} {is:?}");
}

/// The same for ends and starts at something else: a slab with a slanted underside and one with a slanted top.
const ENDS: &str = r#"
const wedge = (points) => make(outline(points.map(([x, z]) => [x, 0, z]), XZ), (i) => i.setTwoSidesExtent(dist(30), dist(20))).bodies.item(0)
const slab = () => wedge([[-2, 3], [3, 4], [3, 6], [-2, 6]]), floor = () => wedge([[-2, -1], [3, 0.5], [3, -3], [-2, -3]])
const slanted = (body) => body.faces.toArray().find((f) => { const n = f.evaluator.getNormalAtPoint(f.pointOnFace)[1]; return Math.abs(n.z) > 0.1 && Math.abs(n.x) > 0.1 })
const roof = () => slanted(slab()), ramp = () => slanted(floor())
const to = (e, d) => F.ToEntityExtentDefinition.create(e, false, d === undefined ? null : mm(d)), at = (e, d = 0) => F.FromEntityStartDefinition.create(e, mm(d))
const until = (e, d, angle = 0, p = square(), way = UP) => make(p, (i) => i.setOneSideExtent(to(e, d), way, deg(angle)))
const hinted = (e, z) => make(square(), (i) => { const t = to(e); t.directionHint = vector(0, 0, z); i.setOneSideExtent(t, UP) })
const corner = () => slab().vertices.toArray().find((v) => Math.abs(v.geometry.z - 4) < 1e-6)
const one = (d, angle = 0, way = UP) => (i) => i.setOneSideExtent(dist(d), way, deg(angle)), dot = () => disc(0.5, 0.5, 0.4)
"#;

fn ends(cases: &[Case]) {
    let scripts: Vec<String> = cases.iter().map(|(_, script, ..)| format!("{BOX}{ENDS} {script}")).collect();
    let cases = cases.iter().zip(&scripts).map(|((name, _, sizes, faces), script)| (*name, &**script, *sizes, *faces));
    every(&cases.collect::<Vec<_>>());
}

fn no_end(cases: &[(&str, &str)]) {
    let cases: Vec<(&str, String)> = cases.iter().map(|(words, s)| (*words, format!("{BOX}{ENDS} {s}"))).collect();
    refused(&cases.iter().map(|(words, s)| (*words, s.as_str())).collect::<Vec<_>>());
}

#[test]
fn an_extrusion_goes_up_to_a_plane_a_face_or_a_vertex() {
    ends(&[
        ("a plane", "return until(plane(25))", [2.5, 12.0], 6),
        ("a slanted face", "return until(roof())", [3.5, 16.0198039], 6),
        ("a vertex", "return until(corner())", [4.0, 18.0], 6),
        // A face is its whole plane, and the way given does not matter.
        ("a small face", "return until(under(box(0.2, 0.2, 0.6, 0.6, 10, 20)))", [2.0, 10.0], 6),
        ("a face beside it", "return until(under(box(3, 3, 4, 4, 10, 20)))", [2.0, 10.0], 6),
        ("the other way", "return until(roof(), 0, 0, square(), DOWN)", [3.5, 16.0198039], 6),
        ("a plane below", "return until(plane(-20))", [2.0, 10.0], 6),
        ("a plane below, as hinted", "return hinted(plane(-20), -1)", [2.0, 10.0], 6),
        ("a plane above, hinted down", "return hinted(plane(25), -1)", [2.5, 12.0], 6),
        // An offset goes out of the face, along the normal of a plane, or along the profile's for a vertex.
        ("5 mm off the face", "return until(roof(), 5)", [2.99009805, 13.9801961], 6),
        ("5 mm into the face", "return until(roof(), -5)", [4.00990195, 18.05941171], 6),
        ("5 mm off a plane below", "return until(plane(-20), 5, 0, square(), DOWN)", [1.5, 8.0], 6),
        ("5 mm above a vertex", "return until(corner(), 5)", [4.5, 20.0], 6),
        ("leaning to a plane", "return until(plane(20), 0, 10)", [3.74225536, 14.89624174], 6),
        ("leaning to a face", "return until(roof(), 0, -5)", [1.79402868, 10.9023884], 6),
        ("a round one, leaning", "return until(roof(), 0, 5, dot())", [3.45167789, 14.31937334], 3),
        (
            "two faces",
            "const a = roof(), b = plane(-15); return make(square(), (i) => i.setTwoSidesExtent(to(a), to(b)))",
            [5.0, 22.0198039],
            6,
        ),
        (
            "two faces on one side",
            "const a = roof(), b = plane(15); return make(square(), (i) => i.setTwoSidesExtent(to(a), to(b)))",
            [2.0, 10.0198039],
            6,
        ),
        (
            "a face and a distance",
            "const a = roof(); return make(square(), (i) => i.setTwoSidesExtent(to(a), dist(10)))",
            [4.5, 20.0198039],
            6,
        ),
        (
            "two leaning ways",
            "const a = roof(), b = plane(-15); return make(square(), (i) => i.setTwoSidesExtent(to(a), to(b), deg(5), deg(-3)))",
            [7.36245816, 27.2742746],
            10,
        ),
        (
            "joined",
            "const a = roof(); return make(square(), (i) => i.setOneSideExtent(to(a), UP), JOIN)",
            [66.0, 114.47529367],
            11,
        ),
        (
            "a boss beside the profile",
            "const b = box(-1, -1, 2, 2, 30, 20); extrudes.addSimple((() => { const s = root.sketches.addWithoutEdges(plane(20)); rect(s, 1.25, 1.25, 1.75, 1.75); return prof(s) })(), mm(-10), JOIN); return until(b.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - 2) < 1e-6))",
            [2.0, 10.0],
            6,
        ),
    ]);
}

#[test]
fn an_extrusion_starts_from_a_plane_or_a_face() {
    ends(&[
        ("a plane", "return from(at(plane(10)), one(20))", [2.0, 10.0], 6),
        ("5 mm from a plane", "return from(at(plane(10), 5), one(20))", [2.0, 10.0], 6),
        ("a slanted face", "return from(at(ramp()), one(20))", [2.0, 10.0880613], 6),
        ("down from it", "return from(at(ramp()), one(20, 0, DOWN))", [2.0, 10.0880613], 6),
        ("leaning", "return from(at(ramp()), one(20, 5))", [2.76335263, 12.33207432], 6),
        ("leaning inwards", "return from(at(ramp()), one(20, -5))", [1.39305179, 8.15034557], 6),
        (
            "leaning both ways",
            "return from(at(ramp()), (i) => i.setSymmetricExtent(mm(20), true, deg(5)))",
            [2.36212576, 11.58306702],
            10,
        ),
        ("symmetric", "return from(at(ramp()), (i) => i.setSymmetricExtent(mm(10), true))", [1.0, 6.0880613], 6),
        ("round", "return from(at(ramp()), one(20), dot())", [1.00530965, 6.07612233], 3),
        (
            "from face to face",
            "const a = ramp(), b = roof(); return from(at(a), (i) => i.setOneSideExtent(to(b), UP))",
            [3.75, 17.06383455],
            6,
        ),
        (
            "from face to face, leaning",
            "const a = ramp(), b = roof(); return from(at(a), (i) => i.setOneSideExtent(to(b), UP, deg(5)))",
            [6.67546018, 23.68610748],
            6,
        ),
        (
            "from an offset to a face",
            "const a = roof(); return from(off(10), (i) => i.setOneSideExtent(to(a), UP))",
            [2.5, 12.0198039],
            6,
        ),
        (
            "from above it down to a face",
            "const a = roof(); return from(off(50), (i) => i.setOneSideExtent(to(a), UP))",
            [1.5, 8.0198039],
            6,
        ),
    ]);
}

#[test]
fn what_has_no_end_is_refused() {
    no_end(&[
        ("is square to the plane of its profile", "return until(flat(box(3, 0, 4, 1), 1, 0, 0))"),
        ("is in the plane of its profile", "return until(XY)"),
        ("a vertex", "const v = corner(); return from(at(v), one(20))"),
        ("NEEDS_FUSION", "return from(at(ramp(), 1), one(20))"),
        ("NEEDS_FUSION", "return from(at(ramp()), one(20, 5), dot())"),
        // The underside of the block has a hole over the whole profile: Fusion makes nothing there.
        (
            "NEEDS_FUSION",
            "const b = box(-1, -1, 2, 2, 30, 20); extrudes.addSimple((() => { const s = root.sketches.addWithoutEdges(plane(20)); rect(s, 0.2, 0.2, 0.8, 0.8); return prof(s) })(), mm(10), CUT); const s = sketch(); rect(s, 0.4, 0.4, 0.6, 0.6); return until(under(b), 0, 0, prof(s))",
        ),
        (
            "Repeating an extrusion that goes up to something",
            "const a = roof(), f = until(a), rows = root.features.rectangularPatternFeatures; return rows.add(rows.createInput(collection([f]), root.xConstructionAxis, value('2'), mm(20), F.PatternDistanceType.SpacingPatternDistanceType))",
        ),
    ]);
}

/// What an extrusion goes up to or starts from may move, and the offset may be changed: it keeps to the
/// bodies it was given, and to the face.
#[test]
fn an_end_follows_its_face() {
    let build = |script: &str| {
        let (model, _) = build(&format!("{BOX}{ENDS}{script}\nreturn it")).unwrap_or_else(|e| panic!("{script}: {e}"));
        let wrong = carried(script, &model);
        assert!(wrong.is_empty(), "{wrong}");
        model.bodies().iter().map(|b| b.brep().volume).collect::<Vec<_>>()
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let post = "const post = box(3, 0, 4, 1, 20), it = until(top(post))";
    let is = build(&format!("{post}; extrudes.item(0).extentOne.distance.expression = '35 mm'"));
    assert!(near(is[1], 3.5), "it goes up with the face: {is:?}");
    let is = build(&format!("{post}; it.extentOne.offset.expression = '2 mm'"));
    assert!(near(is[1], 2.2), "and further by its offset: {is:?}");
    // Two plates, and a cut down into the upper one that then goes to the bottom of the lower one.
    let is = build(
        "box(0, 0, 4, 4, 20); box(0, 0, 4, 4, 20, 20)
         const s = root.sketches.addWithoutEdges(plane(40)); rect(s, 1, 1, 2, 2); const down = plane(30)
         const it = make(prof(s), (i) => i.setOneSideExtent(to(down), UP), CUT)
         down.definition.offset.expression = '10 mm'",
    );
    assert!(near(is[0], 32.0) && near(is[1], 30.0), "only the upper plate is cut: {is:?}");
}

/// Fusion makes one of the two, with a warning. The sides are those of where it starts.
#[test]
fn profiles_on_both_sides_of_an_end_are_refused() {
    let start = "const s = root.sketches.addWithoutEdges(XY); rect(s, -2, 0, -1, 1); rect(s, 2, 0, 2.9, 1); const low = ramp()
        const both = (z, more) => make(collection([prof(s, 0), prof(s, 1)]), (i) => { i.startExtent = at(low); i.setOneSideExtent(to(plane(z)), UP); more?.(i) })";
    let both = |ways: &str| format!("{BOX}{ENDS}{start}\nreturn both({ways})");
    let sides = "An extrusion of profiles on both sides";
    refused(&[
        (sides, &both("-3")),
        (sides, &both("-3, (i) => i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1))")),
    ]);
    ends(&[("both under it", &format!("{start}\nreturn both(5)"), [1.35 + 0.1485, 9.91065824], 12)]);
}

/// The same for ends and starts that are not flat.
const ROUND: &str = r#"
const kindOf = (body, kind) => body.faces.toArray().find((f) => f.geometry.objectType.endsWith(kind)), wide = () => square(-0.5, 1)
const on = (x, y, z) => { const s = root.sketches.addWithoutEdges(XZ), p = s.modelToSketchSpace(point(x, y, z)); return [s, p] }
const rod = (r, z, long = 80, x = 0, op = NEW) => { const [s, p] = on(x, 0, z); circle(s, p.x, p.y, r); return make(prof(s), (i) => i.setSymmetricExtent(mm(long), true), op).bodies.item(0) }
const tube = (r, z) => kindOf(rod(r, z), "Cylinder")
const spun = (points) => { const i = revolves.createInput(outline(points, XZ), root.zConstructionAxis, NEW); i.setAngleExtent(false, deg(360)); return revolves.add(i).bodies.item(0) }
const upTo = (e, p = square(), { d = 0, chain = false, last = false, hint, angle = 0, way = UP } = {}) => make(p, (i) => {
  const t = F.ToEntityExtentDefinition.create(e, chain, mm(d)); if (last) t.isMinimumSolution = false; if (hint) t.directionHint = vector(...hint)
  i.setOneSideExtent(t, way, deg(angle))
})
const block = (x0, x1, z0, z1, y0 = -1, y1 = 2) => box(x0, y0, x1, y1, z1 - z0, z0)
const dig = (x0, x1, deep, op = CUT) => { const s = root.sketches.addWithoutEdges(plane(20)); rect(s, x0, x0, x1, x1); return extrudes.addSimple(prof(s), mm(deep), op) }
const stepped = () => { const b = block(-1, 0.5, 20, 50); const s = root.sketches.addWithoutEdges(plane(30)); rect(s, 0.5, -1, 2, 2); extrudes.addSimple(prof(s), mm(20), JOIN); return b }
const pocket = () => { const b = block(-1, 2, 20, 50); dig(0.25, 0.75, 10); return b }
const floorOf = (b, z) => b.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - z) < 1e-6)
"#;

/// A body that is over one profile and under the other, and walls that lean, or differ.
#[test]
fn walls_that_find_their_end_are_refused_as_others_are() {
    let start = "const c = make(outline([[-1, 0, -4], [2, 0, -4], [2, 0, 3], [5, 0, 3], [5, 0, 5], [1.5, 0, 5], [1.5, 0, -2], [-1, 0, -2]], XZ), (i) => i.setSymmetricExtent(mm(80), true)).bodies.item(0)
        const L = F.ThinExtrudeWallLocation, s = root.sketches.addWithoutEdges(XY); rect(s, 0, 0, 1, 1); rect(s, 3, 0, 4, 1)";
    let thin = |set: &str| {
        format!("{BOX}{ENDS}{start}\nreturn make(collection([prof(s, 0), prof(s, 1)]), (i) => {{ {set} }})")
    };
    let sides = "An extrusion of profiles on both sides";
    refused(&[
        (sides, &thin("i.setOneSideExtent(to(c), UP); i.setThinExtrude(L.Side1, mm(1))")),
        (sides, &thin("i.setOneSideExtent(to(c), UP, deg(-2)); i.setThinExtrude(L.Side1, mm(1))")),
        (
            "two different walls",
            &thin("i.setTwoSidesExtent(to(c), dist(5)); i.setThinExtrude(L.Side1, mm(1), L.Side1, mm(2))"),
        ),
    ]);
}

/// While it is suppressed nobody can tell which way it goes, so the hint says it.
#[test]
fn a_suppressed_extrusion_keeps_its_hint() {
    let script = format!(
        "return (() => {{ {BOX}{ENDS}{ROUND}
        const f = upTo(tube(2, 0.5), square(), {{ hint: [0, 0, -1] }}), was = f.bodies.item(0).volume
        f.timelineObject.isSuppressed = true; return was }})()"
    );
    let (model, was) = ask(&script).expect("it is made");
    let (report, _) = builtin(model, "pull", Value::Null);
    let (back, notes) = Model::from_outline(&report["result"]["outline"]).expect("it reads");
    assert_eq!(notes, [""; 0]);
    let host: Arc<dyn Host> = Arc::new(Headless::new(back, false));
    let on = "const f = app.activeProduct.rootComponent.features.extrudeFeatures.item(1); f.timelineObject.isSuppressed = false; return f.bodies.item(0).volume";
    let is = execute(&host, Job::Script(on), &Options::default());
    let near = |a: &Value, b: f64| (a.as_f64().unwrap_or(f64::NAN) - b).abs() < 1e-7;
    assert!(near(&was, 1.41322295) && near(&is["result"], 1.41322295), "{was} {is}");
}

#[test]
fn an_extrusion_goes_up_to_a_round_face_or_a_body() {
    let of = |script: &str| format!("{ROUND} {script}");
    ends(&[
        ("a cylinder", &of("return upTo(tube(2, 5), wide())"), [6.89594042, 23.2706106], 6),
        ("its far side", &of("return upTo(tube(2, 5), wide(), { last: true })"), [15.60405958, 45.88706358], 6),
        ("off it", &of("return upTo(tube(2, 5), wide(), { d: 5 })"), [5.74012499, 20.09061398], 6),
        ("into it", &of("return upTo(tube(2, 5), wide(), { d: -5 })"), [8.07625422, 26.6264879], 6),
        (
            "off its far side",
            &of("return upTo(tube(2, 5), wide(), { d: 5, last: true })"),
            [16.75987501, 49.00594677],
            6,
        ),
        ("leaning to it", &of("return upTo(tube(2, 5), wide(), { angle: 5 })"), [9.85401985, 29.80431612], 6),
        // It is lengthened, but does not go further round than the face.
        ("a short one", &of("return upTo(kindOf(rod(2, 5, 8), 'Cylinder'), wide())"), [6.89594042, 23.2706106], 6),
        ("from inside", &of("return upTo(tube(2, 0.5))"), [2.41322295, 11.60569427], 6),
        (
            "from inside, down",
            &of("return upTo(tube(2, 0.5), square(), { hint: [0, 0, -1] })"),
            [1.41322295, 7.60569427],
            6,
        ),
        (
            "the wall of a bore",
            &of(
                "const b = box(-3, -3, 4, 3, 60, -30); rod(2, 0, 100, 0, CUT); return upTo(kindOf(b, 'Cylinder'), wide())",
            ),
            [4.35405958, 15.88706358],
            6,
        ),
        (
            "off the wall of a bore",
            &of(
                "const b = box(-3, -3, 4, 3, 60, -30); rod(2, 0, 100, 0, CUT); return upTo(kindOf(b, 'Cylinder'), wide(), { d: 3 })",
            ),
            [3.65053736, 13.9816419],
            6,
        ),
        (
            "a cone",
            &of("return upTo(kindOf(spun([[0, 0, 3], [3, 0, 6], [0, 0, 6]]), 'Cone'))"),
            [3.76519572, 17.70980071],
            6,
        ),
        // Fusion measures these two 1e-5 and 2e-4 smaller, as it does with edges that are no line, circle or ellipse.
        ("round to round", &of("return upTo(tube(2, 5), dot())"), [1.5454649311, 8.780614256], 3),
        ("a body", &of("return upTo(slab())"), [3.5, 16.0198039], 6),
        ("past a body", &of("return upTo(slab(), square(), { last: true })"), [6.0, 26.0], 6),
        // A hint to where there is nothing is as none.
        (
            "a body, hinted the other way",
            &of("return upTo(slab(), square(), { hint: [0, 0, -1] })"),
            [3.5, 16.0198039],
            6,
        ),
        (
            "a cylinder, hinted the other way",
            &of("return upTo(tube(2, 5), square(), { hint: [0, 0, -1] })"),
            [3.08677705, 14.48870083],
            6,
        ),
        ("a body from inside", &of("return upTo(rod(2, 0.5))"), [2.41322295, 11.60569427], 6),
        ("leaning to a body", &of("return upTo(slab(), square(), { angle: -5 })"), [1.79402868, 10.9023884], 6),
        (
            "joined to a body",
            &of("const e = to(slab()); return make(square(), (i) => i.setOneSideExtent(e, UP), JOIN)"),
            [66.0, 114.47529367],
            11,
        ),
        ("a body with a step", &of("return upTo(stepped())"), [2.5, 13.0], 8),
        ("past a body with a step", &of("return upTo(stepped(), square(), { last: true })"), [5.0, 22.0], 6),
        ("a body with a pocket", &of("return upTo(pocket())"), [2.25, 12.0], 11),
        ("a chain", &of("return upTo(floorOf(pocket(), 3), square(), { chain: true })"), [2.25, 12.0], 11),
        (
            "the last of a chain is the first",
            &of("return upTo(floorOf(pocket(), 2), square(), { chain: true, last: true })"),
            [2.25, 12.0],
            11,
        ),
        (
            "a chain with a boss",
            &of(
                "const b = block(-1, 2, 20, 50); dig(0.25, 0.75, -10, JOIN); return upTo(floorOf(b, 2), square(), { chain: true })",
            ),
            [1.75, 12.0],
            11,
        ),
        // 1 cm³ below its profile, and the same above it as without that.
        (
            "to a cylinder and 10 mm down",
            &of("const e = to(tube(2, 5)); return make(wide(), (i) => i.setTwoSidesExtent(e, dist(10)))"),
            [9.14594042, 29.2706106],
            6,
        ),
    ]);
}

/// What a sphere bounds is over the profile also where it is a hole in a body.
#[test]
fn an_extrusion_goes_into_a_void() {
    let void = "const b = box(-2.5, -2.5, 3.5, 3.5, 60, 20), c = root.sketches.addWithoutEdges(XZ), [p, q, m] = [[0.5, 0, 3.5], [0.5, 0, 6.5], [0.5, 0, 5]].map((p) => c.modelToSketchSpace(point(...p)))
        const l = line(c, p, q); c.sketchCurves.sketchArcs.addByCenterStartSweep(m, l.startSketchPoint, Math.PI)
        const i = revolves.createInput(prof(c), l, CUT); i.setAngleExtent(false, deg(360)); revolves.add(i)
        const ball = b.faces.toArray().find((f) => f.geometry.objectType.endsWith('Sphere'))";
    let up = |how: &str| {
        format!("{void}; return make(square(), (i) => {{ const t = to(ball{how}; i.setOneSideExtent(t, UP) }})")
    };
    ends(&[
        ("a void", &up(")"), [3.65109949, 16.99906691], 6),
        ("its far side", &up("); t.isMinimumSolution = false"), [6.34890051, 27.24325824], 6),
        ("just off it", &up(", -0.001)"), [3.65098737, 16.99856848], 6),
    ]);
}

#[test]
fn an_extrusion_starts_from_a_round_face() {
    let of = |script: &str| format!("{ROUND} {script}");
    ends(&[
        ("20 mm", &of("return from(at(tube(2, -3)), one(20))"), [2.0, 10.0943951], 6),
        (
            "up to a plane",
            &of("const q = plane(20), a = at(tube(2, -3)); return from(a, (i) => i.setOneSideExtent(to(q), UP))"),
            [3.08677705, 14.48870083],
            6,
        ),
        (
            "up to a round face",
            &of("const a = at(tube(2, -3)), b = to(tube(2, 5)); return from(a, (i) => i.setOneSideExtent(b, UP))"),
            [4.17355409, 18.97740167],
            6,
        ),
        ("1 mm off it", &of("return from(at(tube(2, -3), 1), one(20))"), [2.0, 10.08453292], 6),
        ("5 mm into it", &of("return from(at(tube(2, -3), -5), one(20))"), [2.0, 10.18918297], 6),
        (
            "both ways",
            &of("return from(at(tube(2, -3)), (i) => i.setTwoSidesExtent(dist(15), dist(5)))"),
            [2.0, 10.0943951],
            6,
        ),
        ("from above it", &of("return from(at(tube(2, 5)), one(20, 0, DOWN))"), [2.0, 10.0943951], 6),
    ]);
}

#[test]
fn what_is_only_partly_there_is_no_end() {
    let of = |script: &str| format!("{ROUND} {script}");
    no_end(&[
        ("does not cover all of its profile", &of("return upTo(tube(0.8, 5), wide())")),
        ("does not cover all of its profile", &of("return upTo(block(0.5, 2, 20, 50))")),
        (
            "does not cover all of its profile",
            &of("const b = block(-1, 2, 20, 50); dig(0.25, 0.75, 30); return upTo(b)"),
        ),
        ("NEEDS_FUSION", &of("return upTo(slab(), square(), { d: 5 })")),
        // Fusion goes to the top of the block here, past its underside.
        ("NEEDS_FUSION", &of("return upTo(top(block(-1, 2, 20, 50)), square(), { chain: true })")),
        // A roof over the profile that is reached from the side.
        (
            "NEEDS_FUSION",
            &of(
                "const b = block(-1, 2, 20, 60); make(outline([[0.5, 2], [0.8, 2], [0.8, 3.5], [-0.5, 3.5], [-0.5, 3], [0.5, 3]].map(([x, z]) => [x, 0, z]), XZ), (i) => i.setSymmetricExtent(mm(100), true), CUT); return upTo(b)",
            ),
        ),
        ("cannot lean", &of("return from(at(tube(2, -3)), one(20, 5))")),
        (
            "NEEDS_FUSION",
            &of(
                "const a = to(tube(2, 5)), b = to(tube(2, -5)); return make(square(), (i) => i.setTwoSidesExtent(a, b))",
            ),
        ),
    ]);
}

/// The same for revolutions: a plate that stands on the axis at an angle, and is told by the side that looks back.
const TURNS: &str = r#"
const meet = (e, hint) => turn((i) => i.setOneSideToExtent(e, hint))
const plate = (angle, r0 = 0.5, r1 = 3, y0 = -10, long = 30) => {
  const t = angle * Math.PI / 180, at = (r, h) => [r * Math.cos(t) - h * Math.sin(t), 0, r * Math.sin(t) + h * Math.cos(t)]
  const b = make(outline([at(r0, 0), at(r1, 0), at(r1, 0.4), at(r0, 0.4)], XZ), (i) => { i.startExtent = off(y0); i.setOneSideExtent(dist(long), UP) }).bodies.item(0)
  return flat(b, Math.sin(t), 0, -Math.cos(t))
}
const leaning = () => {
  const b = make(outline([[0, -1, 0.3], [0, 2, 0.9], [0, 2, 2], [0, -1, 2]], YZ), (i) => i.setTwoSidesExtent(dist(30), dist(30))).bodies.item(0)
  return b.faces.toArray().find((f) => { const n = f.evaluator.getNormalAtPoint(f.pointOnFace)[1]; return Math.abs(n.z) > 0.1 && Math.abs(n.y) > 0.1 })
}
"#;

#[test]
fn a_revolution_turns_until_it_meets_something() {
    let of = |script: &str| format!("{TURNS} {script}");
    ends(&[
        ("a face", &of("return meet(plate(40))"), [1.04719755, 6.1887902], 6),
        ("whatever its hint", &of("return meet(plate(40), vector(0, 0, -1))"), [1.04719755, 6.1887902], 6),
        // All of the plane counts, also past the axis and beside the face.
        ("a face behind it", &of("return meet(plate(-70))"), [2.87979327, 13.51917306], 6),
        ("a face past half a turn", &of("return meet(plate(200))"), [0.52359878, 4.0943951], 6),
        ("a small face", &of("return meet(plate(40, 1.3, 1.6, 2, 3))"), [1.04719755, 6.1887902], 6),
        ("a plane", &of("return meet(YZ)"), [2.35619449, 11.42477796], 6),
        ("a plane beside the axis", &of("return meet(plane(8))"), [0.85259819, 5.68855558], 6),
        (
            "a vertex",
            &of(
                "return meet(plate(40).body.vertices.toArray().find((v) => Math.abs(Math.atan2(v.geometry.z, v.geometry.x) * 180 / Math.PI - 40) < 1e-6))",
            ),
            [1.04719755, 6.1887902],
            6,
        ),
    ]);
    // The integral of r asin((0.5 + 0.2 y) / r).
    let (model, bodies) = build(&format!("{BOX}{ENDS}{TURNS} return meet(leaning())")).expect("it is made");
    let ([volume, _], faces) = sums(&bodies);
    assert!((volume - 0.620728532423).abs() < 1e-9 && faces == 6, "{volume} with {faces}");
    assert_eq!(carried("a plane that leans along the axis", &model), "");
    no_end(&[
        ("never meets", &of("return meet(plane(15))")),
        ("touches or cuts through", &of("return meet(ramp())")),
        ("square to its axis", &of("return meet(XZ)")),
        ("in the plane of its profile", &of("return meet(XY)")),
        ("NEEDS_FUSION", &of("return meet(plate(40).body)")),
        ("NEEDS_FUSION", &of("return meet(plate(-40).body.vertices.item(0))")),
        (
            "NEEDS_FUSION",
            &of(
                "return meet(extrudes.addSimple(disc(5, 5, 1), mm(10), NEW).bodies.item(0).faces.toArray().find((f) => f.geometry.objectType.endsWith('Cylinder')))",
            ),
        ),
        (
            "Repeating a revolution that goes up to something",
            &of(
                "const f = meet(YZ), rows = root.features.rectangularPatternFeatures; return rows.add(rows.createInput(collection([f]), root.xConstructionAxis, value('2'), mm(50), F.PatternDistanceType.SpacingPatternDistanceType))",
            ),
        ),
    ]);
    // It follows what it meets.
    let script = format!(
        "{BOX}{ENDS}{TURNS} const q = plane(5), f = meet(q); q.definition.offset.expression = '8 mm'; return f"
    );
    let (_, bodies) = build(&script).expect("it is made");
    assert!((sums(&bodies).0[0] - 0.85259819).abs() < 1e-8);
}

/// The ways that are exact for any curve, and not those that bend it or cut it off.
#[test]
fn ellipses_and_splines_go_only_the_ways_that_keep_them_exact() {
    let bent = r#"
const oval = (on = XY) => { const s = root.sketches.addWithoutEdges(on); s.sketchCurves.sketchEllipses.add(point(5, 5, 0), point(7, 5, 0), point(5, 6, 0)); return prof(s) }
const blob = (on = XY) => { const s = root.sketches.addWithoutEdges(on); s.sketchCurves.sketchFittedSplines.add(collection([point(5, 5, 0), point(8, 5, 0), point(6, 8, 0)])).isClosed = true; return prof(s) }
const spin = (p, set) => { const i = revolves.createInput(p, root.yConstructionAxis, NEW); set(i); return revolves.add(i) }
const aside = () => { const i = root.constructionPlanes.createInput(); i.setByAngle(root.yConstructionAxis, deg(-50), XY); return root.constructionPlanes.add(i) }
"#;
    let whole = |p: &str, script: &str| format!("{BOX}{ENDS}{TURNS}{bent} const p = {p}(); {script}");
    // The area and the length of the outline: of the spline as `addSimple` has them.
    let (oval, blob) = ([std::f64::consts::TAU, 9.688448220547673], [10.512608544585166, 11.565315832671794]);
    let straight = [
        ("from an offset", "return from(off(5), (i) => i.setDistanceExtent(false, mm(10)), p)", 1.0),
        ("to both sides", "return make(p, (i) => i.setTwoSidesExtent(dist(10), dist(5)))", 1.5),
        ("with one below", "return make(p, (i) => i.setTwoSidesExtent(dist(10), dist(-5)))", 0.5),
        ("up to a level", "return make(p, (i) => i.setOneSideExtent(to(plane(20)), UP))", 2.0),
        ("from a level", "return from(at(plane(20)), (i) => i.setDistanceExtent(false, mm(10)), p)", 1.0),
    ];
    let scripts = [("oval", oval), ("blob", blob)].map(|(p, [area, round])| {
        let sizes = |h: f64| [area * h, 2.0 * area + round * h];
        straight.map(|(name, script, h)| (format!("{p} {name}"), whole(p, script), sizes(h)))
    });
    // Its centre goes round as far as the plane is.
    let angle = 50_f64.to_radians();
    let turned = [oval[0] * 5.0 * angle, 2.0 * oval[0] + oval[1] * 5.0 * angle];
    let round = [
        ("oval by angles on one side", "return spin(p, (i) => i.setTwoSideAngleExtent(deg(70), deg(-20)))"),
        ("oval up to a plane through its axis", "return spin(p, (i) => i.setOneSideToExtent(aside()))"),
    ]
    .map(|(name, script)| (name.to_owned(), whole("oval", script), turned));
    let cases: Vec<Case> =
        scripts.iter().flatten().chain(&round).map(|(name, script, sizes)| (&**name, &**script, *sizes, 3)).collect();
    every(&cases);

    let no: Vec<_> = [
        ("Tapering a profile with", "make(p, (i) => i.setTwoSidesExtent(dist(10), dist(5), deg(5), deg(0)))"),
        ("Tapering a profile with", "make(p, (i) => i.setSymmetricExtent(mm(10), false, deg(5)))"),
        (
            "A thin extrusion along",
            "make(p, (i) => { one(10)(i); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1)) })",
        ),
        ("up to something that slants", "until(roof(), 0, 0, p)"),
        ("up to something that slants", "from(at(ramp()), one(90), p)"),
        ("up to something that is not flat", "make(p, (i) => i.setOneSideExtent(to(box(0, 0, 9, 9, 10, 40)), UP))"),
        ("as a profile", "up(make(p, one(10)).endFaces.item(0))"),
        ("with an angle each way", "spin(p, (i) => i.setTwoSideAngleExtent(deg(30), deg(20)))"),
        ("something its axis is not in", "spin(p, (i) => i.setOneSideToExtent(plane(90, YZ)))"),
        ("elliptical or a free-form face", "until(make(p, one(10)).sideFaces.item(0), 0, 0, square(0, 1, XZ))"),
    ]
    .into_iter()
    .flat_map(|(words, script)| ["oval", "blob"].map(|p| (words, whole(p, script))))
    .collect();
    refused(&no.iter().map(|(words, script)| (*words, &**script)).collect::<Vec<_>>());
}

/// In a component called host, on a sketch 10 mm above its origin.
const APART: &str = r#"
const APART = F.FeatureOperations.NewComponentFeatureOperation, still = adsk.core.Matrix3D.create()
const host = root.occurrences.addNewComponent(still).component; host.name = 'host'
const high = (() => { const i = host.constructionPlanes.createInput(); i.setByOffset(host.xYConstructionPlane, mm(10)); return host.constructionPlanes.add(i) })()
const drawn = (x0, x1, on = high) => { const s = host.sketches.addWithoutEdges(on); rect(s, x0, x0, x1, x1); return prof(s) }
const own = (profile, set) => { const list = host.features.extrudeFeatures, i = list.createInput(profile, APART); set(i); return list.add(i) }
"#;

#[test]
fn a_feature_makes_a_component_of_its_own() {
    let of = |script: &str| format!("{APART} {script}");
    every(&[
        ("a distance", &of("return own(drawn(0, 1), (i) => i.setDistanceExtent(false, mm(20)))"), [2.0, 10.0], 6),
        ("at once", &of("return host.features.extrudeFeatures.addSimple(drawn(0, 1), mm(20), APART)"), [2.0, 10.0], 6),
        (
            "two profiles",
            &of("return own(collection([drawn(0, 1), drawn(3, 4)]), (i) => i.setDistanceExtent(false, mm(10)))"),
            [2.0, 12.0],
            12,
        ),
        (
            "a revolution",
            &of(
                "const s = host.sketches.addWithoutEdges(host.xYConstructionPlane); rect(s, 1, 0, 2, 1); const list = host.features.revolveFeatures, i = list.createInput(prof(s), host.yConstructionAxis, APART); i.setAngleExtent(false, deg(90)); return list.add(i)",
            ),
            [2.35619449, 11.42477796],
            6,
        ),
        (
            "a revolution up to a plane",
            &of(
                "const s = host.sketches.addWithoutEdges(host.xYConstructionPlane); rect(s, 1, 0, 2, 1); const list = host.features.revolveFeatures, i = list.createInput(prof(s), host.yConstructionAxis, APART); i.setOneSideToExtent(host.yZConstructionPlane); return list.add(i)",
            ),
            [2.35619449, 11.42477796],
            6,
        ),
        // On the box of the component it comes from: a face of it as profile, up to another, and from one.
        (
            "of a face",
            &of(
                "const box = own(drawn(0, 1), (i) => i.setDistanceExtent(false, mm(20))).bodies.item(0), list = box.parentComponent.features.extrudeFeatures, i = list.createInput(box.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - 3) < 1e-9), APART); i.setDistanceExtent(false, mm(5)); return list.add(i)",
            ),
            [0.5, 4.0],
            6,
        ),
        (
            "up to a face",
            &of(
                "const box = host.features.extrudeFeatures.addSimple(drawn(0, 1), mm(20), NEW).bodies.item(0), top = box.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - 3) < 1e-9); return own(drawn(2, 3), (i) => i.setOneSideExtent(F.ToEntityExtentDefinition.create(top, false), UP))",
            ),
            [2.0, 10.0],
            6,
        ),
        (
            "up to a body and from a face",
            &of(
                "const list = host.features.extrudeFeatures, box = list.addSimple(drawn(0, 1), mm(20), NEW).bodies.item(0), lid = list.addSimple(drawn(-1, 4, host.xYConstructionPlane), mm(5), NEW), low = lid.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - 0.5) < 1e-9); return own(drawn(0.2, 0.8, host.xYConstructionPlane), (i) => { i.startExtent = F.FromEntityStartDefinition.create(low, mm(0)); i.setOneSideExtent(F.ToEntityExtentDefinition.create(box, false), UP) })",
            ),
            [0.18, 1.92],
            6,
        ),
    ]);
    refused(&[(
        "NEEDS_FUSION",
        &of(
            "const list = host.features.sweepFeatures; return list.createInput(drawn(0, 1), host.features.createPath(host.sketches.item(0).sketchCurves.sketchLines.item(0)), APART)",
        ),
    )]);
}

/// Two steps in the timeline, with the names, numbers and placement that Fusion gave them.
#[test]
fn a_component_of_a_feature_is_as_fusion_makes_it() {
    let script = format!(
        "{APART}
        const f = own(drawn(0, 1), (i) => i.setDistanceExtent(false, mm(20)))
        const g = own(collection([drawn(0, 1), drawn(3, 4)]), (i) => i.setDistanceExtent(false, mm(10)))
        const place = host.occurrences.item(0), its = f.parentComponent, list = its.features.extrudeFeatures
        const out = {{
          steps: design.timeline.toArray().map((t) => t.name.trim()),
          f: [f.name, f.operation, its.name, f.bodies.item(0).name, f.profile.parentSketch.parentComponent.name],
          g: [g.name, g.parentComponent.name, ...g.bodies.toArray().map((b) => b.name)],
          place: [place.name, place.isGroundToParent, place.transform.isEqualTo(still)],
          counts: [host.features.count, host.sketches.count, its.features.count, its.modelParameters.count],
          active: design.activeComponent.name === root.name,
        }}
        const more = list.addSimple(f.bodies.item(0).faces.item(0), mm(5), NEW)
        out.next = [more.name, design.rootComponent.features.count]
        f.extentOne.distance.expression = '30 mm'
        out.larger = f.bodies.item(0).volume
        g.deleteMe()
        out.left = [host.occurrences.count, host.occurrences.item(1).component.bRepBodies.count]
        return out"
    );
    let (model, told) = ask(&script).expect("it is made");
    let steps =
        ["host:1", "Plane1", "Sketch1", "Component2:1", "Extrude1", "Sketch2", "Sketch3", "Component3:1", "Extrude1"];
    let want = json!({
        "steps": steps,
        "f": ["Extrude1", 3, "Component2", "Body1", "host"],
        "g": ["Extrude1", "Component3", "Body1", "Body2"],
        "place": ["Component2:1", true, true],
        "counts": [0, 3, 1, 2],
        "active": true,
        "next": ["Extrude2", 0],
        "larger": 3,
        "left": [2, 0],
    });
    let mut wrong = String::new();
    differ("it", &told, &want, &mut wrong);
    assert_eq!(wrong, "");
    assert!(model.doc.to_json().contains("\"mahito\": 5"));
}

/// What a script could not have Fusion make, `push` does not make otherwise either.
#[test]
fn a_component_that_was_moved_after_its_feature_is_not_pushed() {
    let script = format!(
        "{APART}
        const f = own(drawn(0, 1), (i) => i.setDistanceExtent(false, mm(20))), to = adsk.core.Matrix3D.create()
        to.translation = adsk.core.Vector3D.create(5, 0, 0)
        host.occurrences.item(0).transform = to
        return f"
    );
    let (model, bodies) = build(&script).expect("it is made");
    assert!((sums(&bodies).0[0] - 2.0).abs() < 1e-9);
    let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
    let (report, _) = builtin(empty, "push", json!({ "outline": model.outline() }));
    let why = report["error"]["message"].as_str().unwrap_or_default();
    assert!(why.contains("its component was moved"), "{report}");
}

/// Which of the ways to extrude and revolve a Mahito before them reads otherwise, or not at all.
#[test]
fn a_document_says_that_it_needs_a_newer_mahito() {
    let own = |script: &str| format!("{BOX}{ENDS}{TURNS} return {script}");
    let format = |script: &str| {
        let (model, _) = build(&own(script)).unwrap_or_else(|e| panic!("{script}: {e}"));
        let text = model.doc.to_json();
        text.split_once("\"mahito\": ").and_then(|(_, rest)| rest.chars().next()).expect("it says so")
    };
    for script in [
        "from(off(5), (i) => i.setOneSideExtent(dist(10), UP))",
        "up(top(box(0, 0, 1, 1)))",
        "make(square(), (i) => { i.setOneSideExtent(dist(10), UP); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1)) })",
        "until(plane(25))",
        "make(square(), (i) => i.setTwoSidesExtent(to(plane(25)), dist(10)))",
        "make(square(), (i) => i.setTwoSidesExtent(dist(10), dist(10), deg(5), deg(0)))",
        "make(square(), (i) => i.setSymmetricExtent(mm(10), true, deg(5)))",
        "turn((i) => i.setTwoSideAngleExtent(deg(60), deg(30)))",
        "meet(plate(40))",
    ] {
        assert_eq!(format(script), '5', "{script}");
    }
    for script in [
        "make(square(), (i) => i.setTwoSidesExtent(dist(10), dist(20)))",
        "make(square(), (i) => i.setSymmetricExtent(mm(10), true, deg(0)))",
        "make(square(), (i) => i.setOneSideExtent(dist(10), UP, deg(5)))",
    ] {
        assert_eq!(format(script), '1', "{script}");
    }
}

/// Which surface it goes up to can only be said before, and then nothing has changed.
#[test]
fn what_a_made_extrusion_goes_up_to_stays() {
    let changing = |change: &str| format!("{BOX}{ENDS} const f = until(roof()); f.extentOne.{change}; return f");
    refused(&[
        ("once it is made", &changing("isMinimumSolution = false")),
        ("once it is made", &changing("directionHint = vector(0, 0, -1)")),
    ]);
}

/// The way that an extrusion went by itself is told, and comes back without a hint of its own.
#[test]
fn a_hint_that_follows_from_the_rest_is_not_kept() {
    let on = "const under_it = under(box(-1, -1, 1, 1, 6, 8)), bar = (() => { const s = sketch(XZ), c = s.modelToSketchSpace(point(0, 0, 0.5)); circle(s, c.x, c.y, 2); return make(prof(s), (i) => i.setSymmetricExtent(mm(80), true)).bodies.item(0) })()
      const rod = bar.faces.toArray().find((f) => f.geometry.objectType.endsWith('Cylinder'))
      const go = (hint) => make(under_it, (i) => { const t = to(rod); if (hint) t.directionHint = vector(0, 0, hint); i.setOneSideExtent(t, UP) })";
    let told = |hint: &str| {
        let (model, told) = ask(&format!(
            "return (() => {{ {BOX}{ENDS}{on}\nconst f = go({hint}); return [f.extentOne.directionHint.z, f.bodies.item(0).volume] }})()"
        ))
        .expect("it is made");
        assert_eq!(carried(hint, &model), "");
        let (report, _) = builtin(model, "pull", Value::Null);
        let (back, _) = Model::from_outline(&report["result"]["outline"]).expect("it reads");
        (told, back.doc.to_json().contains("\"hint\""))
    };
    let (up, down, none) = (told("1"), told("-1"), told("0"));
    assert_eq!((&up.0[0], &down.0[0], &none.0[0]), (&json!(1), &json!(-1), &json!(-1)));
    for (told, volume) in [(&up, 6.45289182), (&down, 8.85289182), (&none, 8.85289182)] {
        assert!((told.0[1].as_f64().unwrap_or_default() - volume).abs() < 1e-8, "{told:?}");
    }
    assert_eq!([up.1, down.1, none.1], [true, false, false]);
    // With nothing that way it goes the other way, and reads so.
    let (_, told) = ask(&format!(
        "return (() => {{ {BOX}{ENDS} const f = make(square(), (i) => {{ const t = to(box(-1, -1, 2, 2, 10, 30)); t.directionHint = vector(0, 0, -1); i.setOneSideExtent(t, UP) }}); return f.extentOne.directionHint.z }})()"
    ))
    .expect("it is made");
    assert_eq!(told, json!(1));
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

/// A sketch on each flat face of what a feature made: which way its x goes, or that it is refused. The names are
/// `swept` for x along `d × n`, with d the way that side was extruded, `drawn` for that of the profile's sketch,
/// turned with it, or round where the face looks against it, and `default` for that of any other face. In YZ the
/// first differs from the others, in XZ the second.
const LIES: &str = r#"
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], unit = (a) => a.map((c) => c / Math.hypot(...a))
const YZ = root.yZConstructionPlane, of = (v) => [v.x, v.y, v.z], along = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const lies = (f, { d, on = YZ, turned = 0 } = {}) => {
  const s = root.sketches.addWithoutEdges(on), y = of(s.yDirection), up = cross(of(s.xDirection), y), angle = turned * Math.PI / 180
  const round = ([a, b, c]) => [a * Math.cos(angle) - b * Math.sin(angle), a * Math.sin(angle) + b * Math.cos(angle), c]
  const faces = f.bodies.toArray().flatMap((b) => b.faces.toArray()).filter((face) => face.geometry.objectType.endsWith("Plane"))
  return faces.map((face) => {
    const n = of(face.evaluator.getNormalAtPoint(face.pointOnFace)[1]), at = along(of(face.pointOnFace), up), low = at < -1e-9
    const cap = turned && Math.abs(along(n, round(up))) > 0.999, what = (low ? "low " : "") + (cap ? "turned" : along(n, up) > 0.9 ? "end" : along(n, up) < -0.9 ? "start" : "side")
    try {
      const s = root.sketches.addWithoutEdges(face), x = of(s.xDirection); s.deleteMe()
      const ways = { swept: cross(d ?? up.map((c) => (low ? -c : c)), n), drawn: cross(cap ? round(y) : y, n), default: cross(Math.abs(n[1]) > 0.8660254 ? [1, 0, 0] : [0, 1, 0], n) }
      return `${what}: ${Object.keys(ways).filter((way) => Math.hypot(...ways[way]) > 1e-6 && unit(ways[way]).every((c, i) => Math.abs(c - x[i]) < 1e-6)).join("/") || x}`
    } catch (e) {
      return `${what}: ${e.message.includes("not known how Fusion turns it") ? "refused" : e.message}`
    }
  }).sort().filter((it, i, all) => it !== all[i - 1]).join(", ")
}
const rise = (d, angle = 0) => (i) => i.setOneSideExtent(dist(d), UP, deg(angle)), sink = (d, angle = 0) => (i) => i.setOneSideExtent(dist(d), DOWN, deg(angle))
const slope = (z0, z1, z) => wedge([[z, -2], [z0, -2], [z1, 4], [z, 4]])
const spin = (set, p = square(1, 2, YZ)) => { const i = revolves.createInput(p, root.zConstructionAxis, NEW); set(i); return revolves.add(i) }
const thin = (d, angle) => (i) => { rise(d, angle)(i); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(6)) }
"#;

#[test]
fn a_sketch_on_a_new_face_has_the_axes_fusion_gives_it_or_is_refused() {
    let cases = [
        (
            "up",
            "return lies(make(square(0, 1, YZ), rise(10)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "down",
            "return lies(make(square(0, 1, YZ), sink(10)))",
            "end: drawn/default, low side: swept, low start: drawn/default",
        ),
        (
            "up, in XZ",
            "return lies(make(square(0, 1, XZ), rise(10)), { on: XZ })",
            "end: default, side: swept/default, start: drawn",
        ),
        (
            "a taper",
            "return lies(make(square(0, 1, YZ), rise(10, 5)))",
            "end: drawn/default, side: swept, side: swept/default, side: swept/drawn/default, start: drawn/default",
        ),
        (
            "a taper, in XZ",
            "return lies(make(square(0, 1, XZ), rise(10, 5)), { on: XZ })",
            "end: drawn, side: swept/default, side: swept/drawn/default, start: drawn",
        ),
        (
            "a taper down, in XZ",
            "return lies(make(square(0, 1, XZ), sink(10, 5)), { on: XZ })",
            "end: drawn, low side: swept, low side: swept/drawn, low start: drawn",
        ),
        (
            "a taper to a point",
            "return lies(make(square(0, 1, YZ), rise(30, -20)))",
            "side: swept, side: swept/default, side: swept/drawn/default, start: drawn/default",
        ),
        (
            "a taper each way",
            "return lies(make(square(0, 1, YZ), (i) => i.setTwoSidesExtent(dist(10), dist(20), deg(5), deg(-3))))",
            "end: drawn/default, low side: swept, low side: swept/drawn, low start: drawn/default, side: swept, side: swept/default, side: swept/drawn/default",
        ),
        (
            "a taper each way, in XZ",
            "return lies(make(square(0, 1, XZ), (i) => i.setTwoSidesExtent(dist(10), dist(20), deg(5), deg(-3))), { on: XZ })",
            "end: drawn, low side: swept, low side: swept/drawn, low start: drawn, side: swept/default, side: swept/drawn/default",
        ),
        (
            "from an offset",
            "return lies(from(off(5), rise(10), square(0, 1, YZ)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "from an offset, in XZ",
            "return lies(from(off(5), rise(10), square(0, 1, XZ)), { on: XZ })",
            "end: default, side: swept/default, start: drawn",
        ),
        (
            "from an offset back to the sketch",
            "return lies(from(off(5), sink(5), square(0, 1, YZ)), { d: [-1, 0, 0] })",
            "end: drawn/default, side: swept, start: drawn/default",
        ),
        (
            "from an offset past the sketch",
            "return lies(from(off(5), sink(10), square(0, 1, YZ)), { d: [-1, 0, 0] })",
            "end: drawn/default, low start: drawn/default, side: swept",
        ),
        (
            "of a face",
            "const a = make(square(0, 1, YZ), rise(10)); return lies(make(a.endFaces.item(0), rise(10)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "a wall",
            "return lies(make(square(0, 2, YZ), thin(10, 0)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "a wall, in XZ",
            "return lies(make(square(0, 2, XZ), thin(10, 0)), { on: XZ })",
            "end: default, side: swept/default, start: drawn",
        ),
        (
            "a wall that comes apart",
            "return lies(make(outline([[0, 0], [6, 0], [6, 1], [3, 1], [3, 3], [0, 3]].map(([y, z]) => [0, y, z]), YZ), thin(20, 20)))",
            "end: drawn/default, side: swept, side: swept/default, side: swept/drawn/default, start: drawn/default",
        ),
        (
            "up to a plane",
            "return lies(make(square(0, 1, YZ), (i) => i.setOneSideExtent(to(plane(-10, YZ)), UP)))",
            "end: drawn/default, low side: swept, low start: drawn/default",
        ),
        (
            "up to a plane, leaning",
            "return lies(make(square(0, 1, XZ), (i) => i.setOneSideExtent(to(plane(10, XZ)), UP, deg(5))), { on: XZ })",
            "end: refused, side: swept/default, side: swept/drawn/default, start: drawn",
        ),
        (
            "up to a slope",
            "return lies(make(square(0, 1, YZ), (i) => i.setOneSideExtent(to(slanted(slope(2, 3, 5))), UP)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "down to a slope, leaning",
            "return lies(make(square(0, 1, YZ), (i) => i.setOneSideExtent(to(slanted(slope(-2, -3, -5))), UP, deg(5))))",
            "end: drawn/default, low side: swept, low side: swept/drawn, low start: drawn/default",
        ),
        (
            "from a slope",
            "return lies(from(at(slanted(slope(-2, -3, -5))), rise(10), square(0, 1, YZ)), { d: [6, 0, 1] })",
            "low end: drawn/default, low side: swept, low start: drawn/default",
        ),
        (
            "from a slope, leaning",
            "return lies(from(at(slanted(slope(-2, -3, -5))), rise(10, 5), square(0, 1, YZ)), { d: [6, 0, 1] })",
            "low end: drawn/default, low side: swept, low side: swept/drawn, low start: drawn/default",
        ),
        (
            "to a slope and up, leaning",
            "return lies(make(square(0, 1, YZ), (i) => i.setTwoSidesExtent(dist(10), to(slanted(slope(-2, -3, -5))), deg(5), deg(5))))",
            "end: drawn/default, low side: swept, low side: swept/drawn, low start: drawn/default, side: swept, side: swept/default, side: swept/drawn/default",
        ),
        (
            "up to a body",
            "return lies(make(square(0, 1, YZ), (i) => i.setOneSideExtent(to(slope(2, 3, 5)), UP)))",
            "end: drawn/default, side: swept, side: swept/default, start: drawn/default",
        ),
        (
            "down to a body",
            "return lies(make(square(0, 1, YZ), (i) => i.setOneSideExtent(to(slope(-2, -3, -5)), UP)))",
            "end: drawn/default, low side: swept, low start: drawn/default",
        ),
        (
            "from a round face",
            r#"const rod = make(disc(-12, 0, 9), (i) => i.setSymmetricExtent(mm(90), true)).bodies.item(0).faces.toArray().find((s) => s.geometry.objectType.endsWith("Cylinder")); return lies(from(at(rod), rise(30), square(0, 1, YZ)))"#,
            "low side: refused",
        ),
        (
            "turned",
            "return lies(spin((i) => i.setAngleExtent(false, deg(60))), { turned: 60 })",
            "side: drawn/default, side: swept/drawn/default, start: drawn/default",
        ),
        (
            "turned, in XZ",
            "return lies(spin((i) => i.setAngleExtent(false, deg(60)), square(1, 2, XZ)), { on: XZ, turned: 60 })",
            "side: swept/default, start: drawn, turned: drawn",
        ),
        (
            "turned to a plane",
            "return lies(spin((i) => i.setOneSideToExtent(XZ)))",
            "side: drawn/default, side: swept/default, start: drawn/default",
        ),
        (
            "turned, of a face",
            "const a = make(square(1, 2, YZ), sink(10)); return lies(spin((i) => i.setAngleExtent(false, deg(60)), a.startFaces.item(0)), { turned: 60 })",
            "end: drawn/default, low side: swept, low start: drawn/default, side: drawn/default, side: swept/drawn/default, start: drawn/default",
        ),
    ];
    let wrong = |(name, script, want): &(&str, &str, &str)| {
        let script = format!("return (() => {{ {BOX}{ENDS}{LIES}\n{script} }})()");
        let got = ask(&script).map(|(_, told)| told);
        (got != Ok(json!(want))).then(|| format!("{name}: {got:?}\n"))
    };
    let wrong: String = std::thread::scope(|scope| {
        let running: Vec<_> = cases.iter().map(|case| scope.spawn(move || wrong(case))).collect();
        running.into_iter().filter_map(|t| t.join().unwrap_or_else(|_| Some("a case panicked\n".into()))).collect()
    });
    assert!(wrong.is_empty(), "{wrong}");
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

/// Its placement can be left out, or be pinned between it and a joint, like that of any other.
#[test]
fn the_part_that_a_feature_made_can_be_left_out_and_pinned() {
    let made = "const f = make(square(), (i) => i.setOneSideExtent(dist(20), UP), F.FeatureOperations.NewComponentFeatureOperation), o = root.occurrences.item(0)";
    let own = |change: &str| {
        let script = format!("{made}; {change}; return 1");
        let (model, _) = ask(&script).unwrap_or_else(|e| panic!("{change}: {e}"));
        assert_eq!(carried(change, &model), "");
        model
    };
    own("o.isGrounded = true");
    own("o.timelineObject.isSuppressed = true");
    let first = "design.timeline.item(1).rollTo(false); o.initialTransform = adsk.core.Matrix3D.create()";
    refused(&[("not valid for Edit Initial Position", &format!("{made}; {first}; return f"))]);
}

/// Bodies of other materials that one of these joins into another, or that are in the component one makes. What
/// has gone into another comes back of what it was.
#[test]
fn materials_stay_with_the_bodies() {
    let start = r#"
        const block = (x, h) => { const s = root.sketches.addWithoutEdges(XY); rect(s, x, 0, x + 2, 2); return extrudes.addSimple(prof(s), mm(h), NEW).bodies.item(0) }
        const of = (name) => { const m = design.materials.addByCopy(design.materials.item(0), name); return m }
        const a = block(0, 10), b = block(4, 20); a.material = of("Red"); b.material = of("Blue")
        const top = a.faces.toArray().find((f) => Math.abs(f.pointOnFace.z - 1) < 1e-6)
        const bridge = () => { const s = root.sketches.addWithoutEdges(XY); rect(s, 0.5, 0.5, 5.5, 1.5); return prof(s) }"#;
    let joined = ["Red"];
    let cases = [
        ("make(bridge(), (i) => i.setOneSideExtent(to(top), UP), JOIN)", &joined[..]),
        ("make(bridge(), (i) => i.setTwoSidesExtent(dist(5), dist(5), deg(5), deg(-3)), JOIN)", &joined),
        ("from(off(5), (i) => i.setOneSideExtent(dist(10), DOWN), bridge(), JOIN)", &joined),
        (
            "make(bridge(), (i) => { i.setOneSideExtent(dist(5), UP); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(2)) }, JOIN)",
            &joined,
        ),
        (
            "make(bridge(), (i) => i.setOneSideExtent(dist(5), UP), F.FeatureOperations.NewComponentFeatureOperation)",
            &["Red", "Blue", "Green"],
        ),
    ];
    for (script, want) in cases {
        let (model, told) = ask(&format!(
            "{ENDS}{start}
            const it = {script}, own = it.parentComponent; if (own.id !== root.id) it.bodies.item(0).material = of('Green')
            return [root.bRepBodies, ...(own.id === root.id ? [] : [own.bRepBodies])].flatMap((all) => all.toArray().map((x) => x.material.name))"
        ))
        .unwrap_or_else(|e| panic!("{script}: {e}"));
        assert_eq!(told, json!(want), "{script}");
        let wrong = carried(script, &model);
        assert!(wrong.is_empty(), "{wrong}");
        let host: Arc<dyn Host> = Arc::new(Headless::new(model, false));
        let back =
            "const f = root.features.extrudeFeatures, it = f.item(f.count - 1); it.timelineObject.isSuppressed = true
            return root.bRepBodies.toArray().map((b) => b.material.name)";
        let report = execute(&host, Job::Script(back), &Options::default());
        if want.len() == 1 {
            assert_eq!(report["result"], json!(["Red", "Blue"]), "{script}: {report}");
        }
    }
}

/// The axis of a round face runs the way its side was extruded, and zero of a tangent plane is at the axes of the
/// sketch. Nobody has looked at which way the edges of the new ways run, nor at what starts at a face.
#[test]
fn what_is_built_on_the_new_ways_is_as_in_fusion_or_refused() {
    let build = |list: &str, how: &str, of: &str| {
        let way = if list == "Axes" { "direction" } else { "normal" };
        format!(
            "{BOX}{ENDS} const f = {of}, i = root.construction{list}.createInput(); i.{how}; const d = root.construction{list}.add(i).geometry.{way}; return [d.x, d.y, d.z]"
        )
    };
    let round = "f.bodies.item(0).faces.toArray().find((s) => s.geometry.objectType.endsWith('Cylinder'))";
    let side = "f.sideFaces.item(0)";
    let along = "f.bodies.item(0).edges.toArray().find((e) => Math.abs(e.startVertex.geometry.z - e.endVertex.geometry.z) > 0.5)";
    let (axis, tangent) = (format!("setByCircularFace({round})"), format!("setByTangent({round}, deg(0), XZ)"));
    let (offset, edge) = (format!("setByOffset({side}, mm(1))"), format!("setByEdge({along})"));
    let late = |z: i32| format!("make(disc(5, 5, 1), (i) => i.setOneSideExtent(to(plane({z})), UP))");
    let sides = |one: i32| format!("make(square(), (i) => i.setTwoSidesExtent(dist({one}), dist(20)))");
    let on_face = "make(disc(5, 5, 1), (i) => { one(10)(i); i.startExtent = at(top(box(0, 0, 9, 9))) })";
    let thin = "make(square(), (i) => { one(10)(i); i.setThinExtrude(F.ThinExtrudeWallLocation.Side1, mm(1)) })";
    refused(&[
        ("Something built on the axis of a round face", &build("Axes", &axis, on_face)),
        ("Which way that edge goes", &build("Axes", &edge, "until(roof())")),
        ("Which way that edge goes", &build("Axes", &edge, thin)),
        // One of the four runs down.
        ("Which way that edge goes", &build("Axes", &edge, &sides(10))),
        ("Which way that edge goes", &build("Axes", &edge, &sides(-10))),
        (
            "Which way that edge goes",
            &build("Axes", &edge, "make(square(), (i) => i.setSymmetricExtent(mm(10), true))"),
        ),
    ]);
    for (script, way) in [
        (build("Axes", &axis, &late(25)), [0, 0, 1]),
        (build("Axes", &axis, &late(-25)), [0, 0, -1]),
        (build("Axes", &axis, "make(disc(5, 5, 1), one(10))"), [0, 0, 1]),
        (build("Planes", &tangent, &late(25)), [0, -1, 0]),
        (build("Planes", &tangent, "make(disc(5, 5, 1), one(10))"), [0, -1, 0]),
        (build("Planes", &offset, thin), [0, -1, 0]),
        (build("Axes", &edge, "make(square(), one(10))"), [0, 0, 1]),
    ] {
        let script = format!("return (() => {{ {script} }})()");
        let (_, told) = ask(&script).unwrap_or_else(|e| panic!("{script}: {e}"));
        assert_eq!(told, json!(way), "{script}");
    }
}

/// A side of several curves has the names of all of them. Curves come together and apart when a sketch changes, so
/// what goes up to that side, or starts there, finds it by each.
#[test]
fn a_side_of_several_curves_is_found_by_any_of_its_names() {
    let long = "const long = make(outline([[0, 0], [1, 0], [2, 0], [2, 1], [0, 1]]), one(10)).bodies.item(0), side = flat(long, 0, -1, 0)
        const high = square(0.2, 0.8, plane(-20, XZ))";
    let round = "const s = sketch(), arcs = s.sketchCurves.sketchArcs, a = arcs.addByCenterStartSweep(point(0, 0, 0), point(1, 0, 0), 1), b = arcs.addByCenterStartSweep(a.centerSketchPoint, a.endSketchPoint, Math.PI - 1)
        line(s, b.endSketchPoint, a.startSketchPoint)
        const long = make(prof(s), (i) => i.setSymmetricExtent(mm(40), true)).bodies.item(0), side = long.faces.toArray().find((f) => f.geometry.objectType.endsWith('Cylinder'))
        const high = square(-0.4, 0.4, plane(20, XZ))";
    for (name, script) in [
        ("up to a flat one", format!("{long}\nmake(high, (i) => i.setOneSideExtent(to(side), UP))")),
        ("from a flat one", format!("{long}\nfrom(at(side), one(10), high)")),
        ("up to a round one", format!("{round}\nmake(high, (i) => i.setOneSideExtent(to(side), UP))")),
        ("from a round one", format!("{round}\nfrom(at(side), one(10), high)")),
    ] {
        let (model, _) =
            ask(&format!("return (() => {{ {BOX}{ENDS}{script}\n}})()")).unwrap_or_else(|e| panic!("{name}: {e}"));
        let doc = model.doc.to_json();
        let from = doc.rfind(":side:").expect("the side it is told by") + ":side:".len();
        let names = &doc[from..from + doc[from..].find('"').expect("its end")];
        let all: Vec<&str> = names.split('+').collect();
        assert_eq!(all.len(), 2, "{name}: {names}");
        let made = |model: &Model| model.bodies().last().map(|b| b.solid.points.clone());
        for one in all {
            let doc = format!("{}{one}{}", &doc[..from], &doc[from + names.len()..]);
            let again = Model::new(Document::from_json(&doc).expect("a document")).expect("it is evaluated");
            assert_eq!(again.first_issue(), None, "{name} by {one}");
            assert!(made(&again) == made(&model), "{name} by {one}");
        }
    }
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

/// An image becomes one with a body that one of these made, along a wall and along what it goes up to.
#[test]
fn an_image_joins_what_the_new_ways_made() {
    let up = "make(square(1, 2), (i) => i.setOneSideExtent(F.ToEntityExtentDefinition.create(plane(20), false), UP))";
    for (script, wanted) in [
        ("thin((i) => i.setOneSideExtent(dist(10), UP))", "plane(20, YZ)", [0.72, 13.84, 14.0]),
        ("thin((i) => i.setOneSideExtent(dist(10), UP))", "XY", [0.72, 15.12, 10.0]),
        (up, "plane(20, YZ)", [4.0, 16.0, 6.0]),
        (up, "plane(20)", [4.0, 18.0, 6.0]),
    ]
    .map(|(f, plane, wanted)| {
        (format!("{COPIES} const f = {f}; mirrored([f.bodies.item(0)], {plane}, true); return f"), wanted)
    }) {
        let (model, bodies) = build(&script).unwrap_or_else(|e| panic!("{script}: {e}"));
        let (is, faces) = sums(&bodies);
        assert!(
            (is[0] - wanted[0]).abs() < 1e-7 && (is[1] - wanted[1]).abs() < 1e-7 && faces as f64 == wanted[2],
            "{script}: {is:?}, {faces}"
        );
        assert_eq!(carried(&script, &model), "");
    }
}

/// Nobody has looked at what Fusion does with these.
#[test]
fn copies_of_what_finds_its_end_are_refused() {
    let to = "const f = make(square(1, 2), (i) => i.setOneSideExtent(F.ToEntityExtentDefinition.create(plane(20), false), UP))";
    let side = "const f = make(square(1, 2), (i) => i.setTwoSidesExtent(dist(10), F.ToEntityExtentDefinition.create(plane(-20), false)))";
    let start = "const f = from(F.FromEntityStartDefinition.create(plane(20), mm(0)), (i) => i.setDistanceExtent(false, mm(10)), square(1, 2))";
    let turned = "const f = turn((i) => i.setOneSideToExtent(YZ))";
    for make in [to, side, start, turned] {
        for copy in ["gap([f])", "round([f])", "follow([f])", "mirrored([f], plane(70, YZ))"] {
            refused(&[("that goes up to something", &format!("{COPIES} {make}; {copy}"))]);
        }
    }
}

#[test]
fn copies_of_a_feature_stay_in_the_component_it_made() {
    let apart = "const f = make(square(1, 2), (i) => i.setDistanceExtent(false, mm(10)), F.FeatureOperations.NewComponentFeatureOperation)";
    for copy in ["gap([f])", "follow([f])", "mirrored([f], plane(70, YZ))"] {
        refused(&[("something of another component", &format!("{COPIES} {apart}; {copy}"))]);
    }
}

/// Parts that features made hang in a chain that nothing holds, with one that is pinned after its joint. Wherever its
/// joints are driven to, the chain stands as it does in all the ways it is carried on.
#[test]
fn parts_that_features_made_hang_in_loose_chains() {
    let chain = r#"
const APART = F.FeatureOperations.NewComponentFeatureOperation
root.occurrences.addNewComponent(C.Matrix3D.create()) // The first of all is grounded by itself.
const part = (x) => { const f = make(disc(x, 0, 1), (i) => i.setDistanceExtent(false, mm(20)), APART); return root.occurrences.toArray().find((o) => o.component.equals(f.parentComponent)) }
const rim = (o, high) => F.JointGeometry.createByCurve(o.component.bRepBodies.item(0).edges.toArray().find((e) => e.pointOnEdge.z > 1 === high).createForAssemblyContext(o), F.JointKeyPointTypes.CenterKeyPoint)
const tie = (one, two, to) => { const i = root.joints.createInput(rim(one, false), rim(two, true)); i.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection); const j = root.joints.add(i); j.jointMotion.rotationValue = to; return j }
const a = part(0), b = part(10), c = part(20)
"#;
    let made = |more: &str| ask(&format!("{chain} {more}; return 1")).unwrap_or_else(|e| panic!("{more}: {e}")).0;
    for more in [
        "tie(b, a, 0.4); tie(c, b, 0.3)",
        "tie(b, a, 0.4); tie(b, c, 0.3)",
        "tie(b, a, 0.4); a.isGrounded = true; tie(c, b, 0.3)",
        "tie(b, a, 0.4); const d = part(30); tie(c, d, 0.3); d.isGrounded = true",
    ] {
        assert_eq!(carried(more, &made(more)), "");
    }
    let push = |model: &Model| {
        let empty = Model::new(Document::new("here", Units::Millimetres)).expect("an empty document evaluates");
        builtin(empty, "push", json!({ "outline": model.outline() })).0["error"]["message"].to_string()
    };
    // The part that gave way stood elsewhere before its joint.
    let gave = made(
        "const j = tie(b, a, 0.4); b.isGrounded = true; const d = part(30); tie(d, b, 0.5); j.jointMotion.rotationValue = 0.7",
    );
    assert!(push(&gave).contains("its component was moved"), "{}", push(&gave));
    // Fusion drives a joint of an older Mahito otherwise, so that the chain has to begin elsewhere.
    let text = made("tie(b, a, 0.4); tie(b, c, 0.3)").doc.to_json().replace("\"carries\": true", "\"carries\": false");
    let older = Model::new(Document::from_json(&text).expect("it reads")).expect("it works out");
    assert!(push(&older).contains("has to be somewhere else at first"), "{}", push(&older));
}
