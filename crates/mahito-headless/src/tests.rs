use std::collections::BTreeMap;

use mahito_model::doc::ROOT;
use mahito_model::units::Units;
use mahito_model::{Document, Model};
use mahito_script::{Job, Options, execute};
use serde_json::{Value as Json, json};

use super::*;

pub(crate) fn open() -> Arc<Headless> {
    let model = Model::new(Document::new("test", Units::Millimetres)).expect("an empty document");
    Arc::new(Headless::new(model, false))
}

pub(crate) fn run(host: &Arc<Headless>, script: &str) -> Json {
    let host: Arc<dyn Host> = host.clone();
    let options = Options { project: Some(std::env::temp_dir()), ..Options::default() };
    let report = execute(&host, Job::Script(script), &options);
    assert!(report["ok"] == true, "{}", report["error"]);
    report["result"].clone()
}

/// Runs a script after the short builders that the parity cases use.
fn built(host: &Arc<Headless>, script: &str) -> Json {
    run(host, &format!("{}\n{script}", include_str!("../../../parity/lib.js")))
}

/// Something of everything, and all of it returned.
const EVERYTHING: &str = include_str!("../../../parity/everything.js");

/// Every member the API lists has code behind it, on every kind of object that can have it.
#[test]
fn every_member_has_code() {
    let host = open();
    run(&host, EVERYTHING);
    let state = host.state().clone();
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let mut problems = Vec::new();
    // Objects reached by reading properties join the queue behind those the script left.
    let mut walk = state.clone();
    let mut next = 0;
    while next < walk.objects.len() {
        let handle = next as u32;
        next += 1;
        let Ok(obj) = walk.at(handle).cloned() else { continue };
        if matches!(obj, Obj::Module(_) | Obj::Class(_)) {
            continue;
        }
        let name = walk.class_name(&obj);
        let times = seen.entry(name.to_owned()).or_default();
        *times += 1;
        // The same class again only gets the same answers, but for the odd variant.
        if *times > 500 {
            continue;
        }
        let class = api().find(Kind::Instance, name).and_then(|c| api().class(c)).expect(name).clone();
        for prop in &class.props {
            if let Ok(None) = walk.get(handle, &prop.name) {
                problems.push(format!("{name}.{} cannot be read", prop.name));
            }
        }
        if class.is_collection() && *times < 100 {
            let names = ["index".to_owned()];
            for i in 0..60 {
                let args = Args { what: "item".into(), names: &names, list: vec![Value::Num(f64::from(i))] };
                if walk.call(handle, &class, "item", &args).is_err() {
                    break;
                }
            }
        }
    }
    let mut left: Vec<String> = Vec::new();
    for class in api().classes().filter(|c| c.kind == Kind::Instance) {
        // What only others inherit from is never handed out itself.
        let base = [
            "Base",
            "Curve3D",
            "Surface",
            "Document",
            "Product",
            "UnitsManager",
            "Feature",
            "SketchEntity",
            "SketchCurve",
            "GeometricConstraint",
            "SketchDimension",
            "ExtentDefinition",
            "JointMotion",
            "Parameter",
            "ExportOptions",
        ];
        let name = class.qualified().trim_start_matches("adsk.").to_owned();
        if !base.contains(&class.name.as_str()) && !seen.contains_key(&name) {
            left.push(name);
        }
    }
    assert!(left.is_empty(), "never seen: {left:?}");

    // One object of each class, in a design as the script left it.
    let mut found: BTreeMap<&'static str, Obj> = BTreeMap::new();
    for obj in walk.objects.iter().filter(|o| !matches!(o, Obj::Module(_) | Obj::Class(_))) {
        found.entry(walk.class_name(obj)).or_insert_with(|| obj.clone());
    }
    let mut tried: Vec<String> = Vec::new();
    for (name, obj) in found {
        let mut fresh = state.clone();
        let handle = fresh.register(obj).handle;
        let class = api().find(Kind::Instance, name).and_then(|c| api().class(c)).expect("its class").clone();
        for method in &class.methods {
            let mut state = fresh.clone();
            let args = Args { what: method.name.clone(), names: &method.params, list: Vec::new() };
            if let Ok(None) = state.call(handle, &class, &method.name, &args) {
                problems.push(format!("{name}.{}() has no code", method.name));
            }
            tried.push(method.name.clone());
        }
        for prop in class.props.iter().filter(|p| !p.readonly) {
            let mut state = fresh.clone();
            let Ok(Some(value)) = state.get(handle, &prop.name) else { continue };
            let names = [prop.name.clone()];
            let args = Args { what: prop.name.clone(), names: &names, list: vec![value] };
            if let Ok(false) = state.set(handle, &prop.name, &args) {
                problems.push(format!("{name}.{} cannot be set", prop.name));
            }
        }
    }
    assert!(tried.len() > 150);
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// As in Fusion: a change that takes the ground from under a feature goes through, the feature does
/// nothing and says why, and it is back once the ground is.
#[test]
fn what_no_longer_works_out_is_told_and_kept() {
    let host = open();
    built(
        &host,
        r#"
        box(0, 0, 4, 4, "10 mm"); rod(2, 2, 1, "20 mm", JOIN).name = "Boss"
        fillet(body().edges.toArray().filter((e) => !isLine(e) && Math.abs(e.pointOnEdge.z - 2) < 1e-6), "2 mm").name = "Round""#,
    );
    let state = r#"const f = root.features.filletFeatures.item(0)
        return { volume: body().volume, state: f.healthState, says: f.errorOrWarningMessage }"#;
    let before = built(&host, state);
    assert_eq!((&before["state"], &before["says"]), (&json!(0), &json!("")));
    let suppress = |on: bool| built(&host, &format!("root.features.itemByName('Boss').isSuppressed = {on}\n{state}"));
    let without = suppress(true);
    assert_eq!(without["state"], 2);
    assert!((without["volume"].as_f64().unwrap() - 16.0).abs() < 1e-9, "{without}");
    assert!(!without["says"].as_str().unwrap().is_empty());
    assert_eq!(suppress(false), before);
}

#[test]
fn what_cannot_be_right_is_refused() {
    for (script, code, says) in [
        // A round that runs into the wall of something else would leave that in the air.
        (
            r#"box(0, 0, 4, 4, "10 mm"); rod(2, 1.2, 1, "30 mm", JOIN)
               return fillet(body().edges.toArray().filter((e) => !isLine(e) && Math.abs(e.pointOnEdge.z - 1) < 1e-6), "5 mm")"#,
            "NEEDS_FUSION",
            "runs into something",
        ),
        // Fusion makes something else of this, or nothing, but never the four as they were asked for.
        (
            r#"box(0, 0, 4, 4, "10 mm"); return fillet(body().edges.toArray().filter((e) => Math.abs(e.pointOnEdge.z - 0.5) < 1e-6), "21 mm")"#,
            "NEEDS_FUSION",
            "run into each other",
        ),
        (
            r#"box(0, 0, 4, 4, "10 mm"); box(1.8, 0, 2.1, 4, "20 mm", JOIN); const f = root.features.shellFeatures, i = f.createInput(collection([flat(body(), "z", false)]))
               i.insideThickness = value("2 mm"); return f.add(i)"#,
            "NEEDS_FUSION",
            "thinner",
        ),
        (
            r#"box(0, 0, 1, 1, "10 mm"); box(3, 0, 4, 1, "10 mm"); return rod(9, 0, 1, "10 mm", INTERSECT)"#,
            "MODEL_ERROR",
            "no body there",
        ),
        (
            r#"box(0, 0, 4, 4, "10 mm"); const h = root.features.holeFeatures, i = h.createSimpleInput(value("5 mm"))
               const s = root.sketches.add(flat(body(), "z", true)); i.setPositionBySketchPoint(s.sketchPoints.add(point(2, 2, 0))); i.setDistanceExtent(value("5 mm")); i.tipAngle = value("200 deg")
               return h.add(i)"#,
            "MODEL_ERROR",
            "angle",
        ),
    ] {
        let host: Arc<dyn Host> = open();
        let script = format!("{}\n{script}", include_str!("../../../parity/lib.js"));
        let report = execute(&host, Job::Script(&script), &Options::default());
        assert_eq!(report["error"]["code"], code, "{report}");
        assert!(report["error"]["message"].as_str().unwrap().contains(says), "{report}");
    }
}

/// What a script holds on to is looked up again after the design has changed.
#[test]
fn a_held_corner_moves_with_its_body() {
    let there = built(
        &open(),
        r#"
        const e = box(0, 0, 2, 2, "10 mm"), top = body().vertices.toArray().filter((v) => v.geometry.z > 0.5)[0]
        e.extentOne.distance.expression = "30 mm"
        return top.geometry.z"#,
    );
    assert!((there.as_f64().unwrap() - 3.0).abs() < 1e-12);
    let gone = built(
        &open(),
        r#"
        box(0, 0, 4, 4, "10 mm")
        const corner = body().vertices.toArray().filter((v) => v.geometry.x > 3 && v.geometry.y > 3 && v.geometry.z > 0.5)[0]
        fillet(body().edges.toArray().filter((e) => e.pointOnEdge.x > 3.9 && e.pointOnEdge.y > 3.9), "5 mm")
        return corner.isValid"#,
    );
    assert_eq!(gone, false);
}

/// A slot cuts a bar in two. What is held of a piece stays with that piece, whichever is larger, and
/// is gone while the piece is.
#[test]
fn what_is_held_of_a_piece_stays_with_it() {
    let seen = built(
        &open(),
        r#"
        const xx = design.userParameters.add("xx", value("20 mm"), "mm", ""), s = sketch()
        box(0, 0, 10, 3, "10 mm"); rect(s, 2, 0, 3.5, 3)
        const across = F.DimensionOrientations.HorizontalDimensionOrientation, sides = s.sketchCurves.sketchLines.toArray(), [first] = sides
        for (const l of sides) Math.abs(l.startSketchPoint.geometry.y - l.endSketchPoint.geometry.y) < 1e-9 ? s.geometricConstraints.addHorizontal(l) : s.geometricConstraints.addVertical(l)
        s.sketchDimensions.addDistanceDimension(s.originPoint, first.startSketchPoint, across, point(1, 1, 0)).parameter.expression = "xx"
        s.sketchDimensions.addDistanceDimension(first.startSketchPoint, first.endSketchPoint, across, point(1, 1, 0))
        extrude(prof(s), "10 mm", CUT)
        const left = (b) => b.boundingBox.minPoint.x
        const held = root.bRepBodies.toArray().sort((a, b) => left(a) - left(b)).map((b) => [
          b, flat(b, "z", true), b.edges.toArray().filter(along("x")).filter((e) => e.pointOnEdge.z > 0.9)[0],
        ])
        const at = (thing, place) => thing.isValid ? Math.round(place(thing) * 1000) / 1000 : "gone"
        const show = () => held.map(([b, f, e]) => [at(b, left), at(f, (f) => f.centroid.x), at(e, (e) => e.pointOnEdge.x)])
        return ["20 mm", "80 mm", "90 mm", "20 mm"].map((now) => { xx.expression = now; return show() })"#,
    );
    let both = json!([[0, 1, 1], [3.5, 6.75, 6.75]]);
    assert_eq!(seen[0], both);
    assert_eq!(seen[1], json!([[0, 4, 4], [9.5, 9.75, 9.75]]));
    // In Fusion too, the body that was there before the cut is the one that is left.
    assert_eq!(seen[2], json!([["gone", 4.5, 4.5], [0, "gone", "gone"]]));
    assert_eq!(seen[3], both);
}

/// A plane that is left out, and what lies on it, has no place: the origin would be a wrong answer.
#[test]
fn what_is_left_out_is_nowhere() {
    let host = open();
    built(
        &host,
        r#"
        box(0, 0, 4, 4, "10 mm").name = "Block"
        const input = root.constructionPlanes.createInput()
        input.setByOffset(flat(body(), "z", true), value("5 mm"))
        root.sketches.add(root.constructionPlanes.add(input)).name = "On top""#,
    );
    let ask = r#"
        const told = (ask) => { try { return ask() } catch (e) { return e.message } }
        const s = root.sketches.itemByName("On top")
        return [told(() => root.constructionPlanes.item(0).geometry.origin.z), told(() => s.origin.z), s.sketchCurves.count]"#;
    assert_eq!(built(&host, ask), json!([1.5, 1.5, 0]));
    let left = built(&host, &format!("root.features.itemByName('Block').isSuppressed = true\n{ask}"));
    for answer in [&left[0], &left[1]] {
        assert!(answer.as_str().is_some_and(|says| says.contains("is nowhere")), "{left}");
    }
    assert_eq!(left[2], 0);
}

/// Where Fusion turns a line of 2 cm when its angle to a level one changes.
#[test]
fn a_line_turns_far_and_stays_on_its_side() {
    for (from, to, wanted) in [
        (45, 135, 135),
        (30, 150, 150),
        (45, 200, 160),
        (45, 270, 90),
        (45, 400, 40),
        (-45, 200, -160),
        (45, -200, -160),
    ] {
        for free in [false, true] {
            let turned = built(
                &open(),
                &format!(
                    r#"
                    const s = root.sketches.add(root.xYConstructionPlane), a = {from} * Math.PI / 180, L = s.sketchCurves.sketchLines
                    const at = (r, a) => point(1 + r * Math.cos(a), 1 + r * Math.sin(a), 0)
                    const p = L.addByTwoPoints(at(0, 0), at(3, 0)), q = L.addByTwoPoints(p.startSketchPoint, at(2, a))
                    s.geometricConstraints.addHorizontal(p)
                    if (!{free}) s.sketchDimensions.addDistanceDimension(q.startSketchPoint, q.endSketchPoint, 0, at(1, 2 * a))
                    s.sketchDimensions.addAngularDimension(p, q, at(1, a / 2)).parameter.expression = "{to} deg"
                    const [b, e] = [q.startSketchPoint.geometry, q.endSketchPoint.geometry]
                    return [Math.atan2(e.y - b.y, e.x - b.x) * 180 / Math.PI, b.distanceTo(e), s.healthState]"#
                ),
            );
            let (angle, length) = (turned[0].as_f64().unwrap(), turned[1].as_f64().unwrap());
            assert!((angle - f64::from(wanted)).abs() < 1e-6 && turned[2] == 0, "{from} to {to}: {turned}");
            assert!(if free { length > 1.0 } else { (length - 2.0).abs() < 1e-9 }, "{from} to {to}: {turned}");
        }
    }
}

#[test]
fn a_joint_holds_until_it_is_suppressed() {
    let host = open();
    built(
        &host,
        r#"
        for (const name of ["a", "b"]) {
          const c = root.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component; c.name = name
          const s = c.sketches.add(c.xYConstructionPlane); rect(s, 0, 0, 1, 1); c.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW)
        }
        const top = (o) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", true), null, F.JointKeyPointTypes.CenterKeyPoint)
        const input = root.joints.createInput(top(root.occurrences.item(1)), top(root.occurrences.item(0)))
        input.setAsRigidJointMotion(); root.joints.add(input)"#,
    );
    let to = "const o = root.occurrences.item(1), m = o.transform2; m.translation = vector(9, 0, 0)\n";
    let held = built(
        &host,
        &format!("{to}try {{ o.transform2 = m }} catch (e) {{ return [e.message, o.transform2.translation.x] }}"),
    );
    assert!(held[0].as_str().unwrap().contains("joint holds"), "{held}");
    assert_eq!(held[1], 0);
    let free = built(
        &host,
        &format!("root.joints.item(0).isSuppressed = true\n{to}o.transform2 = m; return o.transform2.translation.x"),
    );
    assert_eq!(free, 9);
}

/// Pictures are drawn a strip at a time, and nothing of that shows where the strips meet.
#[test]
fn strips_make_one_picture() {
    let host = open();
    run(&host, include_str!("../../../examples/bearing-block.js"));
    let mut state = host.state();
    let parts = state.parts(&Obj::Component(ROOT.into())).expect("the block");
    let sketches = vec![vec![parts[0].brep.bounds.min, parts[0].brep.bounds.max]];
    let scene = render::Scene { parts, sketches };
    for perspective in [false, true] {
        let camera = Camera { perspective, ..state.camera };
        let view = render::View { camera, all: !perspective, width: 400, height: 300, units: Units::Millimetres };
        let whole = render::png(&scene, &view, 600);
        for strip in [2, 14, 256] {
            assert!(render::png(&scene, &view, strip) == whole, "in strips of {strip}");
        }
    }
}
