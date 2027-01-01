use std::collections::BTreeMap;

use mahito_kernel::{Brep, v2, v3};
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

thread_local! {
    /// Tells no script where the threads are, as it is in Fusion.
    pub(crate) static AS_IN_FUSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn run(host: &Arc<Headless>, script: &str) -> Json {
    let host: Arc<dyn Host> = host.clone();
    let options = Options { project: Some(std::env::temp_dir()), ..Options::default() };
    let report = execute(&host, Job::Script(script), &options);
    assert!(report["ok"] == true, "{}", report["error"]);
    report["result"].clone()
}

/// Runs a script after the short builders that the parity cases use.
pub(crate) fn built(host: &Arc<Headless>, script: &str) -> Json {
    run(host, &format!("{}\n{script}", include_str!("../../../parity/lib.js")))
}

/// A document as Mahito up to 0.1.4 would have it, which made a side of each piece, and had edges run otherwise.
pub(crate) fn as_in_0_1_4(text: &str) -> Document {
    let mut old: Json = serde_json::from_str(text).unwrap();
    old["mahito"] = json!(1);
    for feature in old["timeline"].as_array_mut().unwrap() {
        for new in ["joined", "forward", "carries"] {
            feature.as_object_mut().unwrap().remove(new);
        }
    }
    Document::from_json(&old.to_string()).unwrap()
}

/// A square turned by 30 degrees on its way up, with a rod through it if asked.
pub(crate) fn twisted(hole: bool) -> Site {
    let host = open();
    built(
        &host,
        r#"
        const s = layer(3), corner = (i) => point(8 ** 0.5 * Math.cos((0.75 + i / 2 + 1 / 6) * Math.PI), 8 ** 0.5 * Math.sin((0.75 + i / 2 + 1 / 6) * Math.PI), 0)
        const first = line(s, corner(0), corner(1)), next = line(s, first.endSketchPoint, corner(2)), third = line(s, next.endSketchPoint, corner(3))
        line(s, third.endSketchPoint, first.startSketchPoint); loft([rectAt(0, 2), prof(s)])"#,
    );
    if hole {
        built(
            &host,
            r#"const across = sketch(YZ), m = across.modelToSketchSpace(point(0, 0, 1.5)); circle(across, m.x, m.y, 0.5)
            const input = root.features.extrudeFeatures.createInput(prof(across), CUT); input.setSymmetricExtent(value("100 mm"), true)
            root.features.extrudeFeatures.add(input)"#,
        );
    }
    let (path, body, brep) = host.state().solids(ROOT, &crate::brep::no_path()).unwrap().remove(0);
    Site { path, body: body.into(), brep, own: Arc::from([]) }
}

#[test]
fn a_free_form_face_tells_what_it_is_made_of() {
    let host = open();
    let site = twisted(true);
    let mut state = host.state().clone();
    let get = |state: &mut State, obj: &Obj, prop: &str| state.get_geometry(obj, prop).unwrap_or(Value::Null);
    let free = (0..site.brep.faces.len()).find(|f| site.brep.surface(*f).kind() == "NurbsSurface").unwrap();
    let surface = crate::brep::surface_of(&site.brep, free);
    assert_eq!(state.class_name(&surface), "core.NurbsSurface");
    for (prop, wanted) in [("surfaceType", 7.0), ("degreeU", 1.0), ("controlPointCountV", 2.0), ("propertiesU", 1.0)] {
        assert!(matches!(get(&mut state, &surface, prop), Value::Num(n) if n == wanted), "{prop}");
    }
    let handle = state.register(surface).handle;
    let class = api().find(Kind::Instance, "core.NurbsSurface").and_then(|c| api().class(c)).unwrap();
    let none = Args { what: "getData".into(), names: &[], list: Vec::new() };
    let Ok(Some(Value::List(data))) = state.call(handle, class, "getData", &none) else { panic!("no data") };
    assert!(data.len() == 11 && matches!(&data[5], Value::List(points) if points.len() == 4));

    let edge = (0..site.brep.edges.len()).find(|e| site.brep.edges[*e].kind() == "NurbsCurve3D").unwrap();
    let curve = Obj::Curve(crate::brep::curve_of(&site.brep, edge).unwrap());
    assert_eq!(state.class_name(&curve), "core.NurbsCurve3D");
    assert!(matches!(get(&mut state, &curve, "degree"), Value::Num(3.0)));
    assert!(matches!(get(&mut state, &curve, "isClosed"), Value::Bool(true)));
}

/// The side goes from (-2, 2) to (-2, -2) at its foot, and is turned by 30 degrees at its top, 3 cm up. The
/// rod goes through its middle.
#[test]
fn a_free_form_face_is_evaluated() {
    let host = open();
    let site = twisted(true);
    let mut state = host.state().clone();
    let first =
        |f: &usize| site.brep.surface(*f).free().is_some_and(|s| s.at(0.0, 0.0).p.dist(v3(-2.0, 2.0, 0.0)) < 1e-9);
    let face = (0..site.brep.faces.len()).find(first).unwrap();
    let handle = state.register(Obj::Evaluator(site, face)).handle;
    let class = api().find(Kind::Instance, "core.SurfaceEvaluator").and_then(|c| api().class(c)).unwrap();
    let ask = |state: &mut State, name: &str, arg: Option<Value>| {
        let args = Args { what: name.into(), names: &[], list: arg.into_iter().collect() };
        state.call(handle, class, name, &args).unwrap().unwrap()
    };
    // What comes after the `true` that says it worked.
    let answer = |said: Value| match said {
        Value::List(mut parts) if parts.len() == 2 && parts[0] == Value::Bool(true) => parts.remove(1),
        other => panic!("{other:?}"),
    };
    let what = |state: &State, value: &Value| match value {
        Value::Object(o) => state.at(o.handle).unwrap().clone(),
        other => panic!("{other:?}"),
    };

    let range = ask(&mut state, "parametricRange", None);
    assert!(matches!(what(&state, &range), Obj::Range(a, b) if a == v2(0.0, 0.0) && b == v2(1.0, 1.0)));
    for (u, v, on) in [(0.25, 0.25, true), (0.25, 0.5, false), (1.25, 0.25, false)] {
        let q = state.put(Obj::Point2(v2(u, v)));
        assert_eq!(ask(&mut state, "isParameterOnFace", Some(q)), Value::Bool(on), "{u} {v}");
    }
    let known = [
        (v2(0.25, 0.25), v3(-2.0580127019, 0.7165063509, 0.75)),
        (v2(0.25, 0.5), v3(-2.1160254038, 0.4330127019, 1.5)),
    ];
    let asked = known.map(|(q, _)| state.put(Obj::Point2(q)));
    let one = answer(ask(&mut state, "getPointAtParameter", Some(asked[0].clone())));
    assert!(matches!(what(&state, &one), Obj::Point(p) if p.dist(known[0].1) < 1e-9));
    let all = answer(ask(&mut state, "getPointsAtParameters", Some(Value::List(asked.to_vec()))));
    let Value::List(all) = all else { panic!("{all:?}") };
    assert_eq!(all.len(), 2);
    for (point, (q, p)) in all.into_iter().zip(known) {
        assert!(matches!(what(&state, &point), Obj::Point(at) if at.dist(p) < 1e-9));
        let back = answer(ask(&mut state, "getParameterAtPoint", Some(point)));
        assert!(matches!(what(&state, &back), Obj::Point2(at) if at.dist(q) < 1e-9));
    }
}

/// Something of everything, and all of it returned.
const EVERYTHING: &str = include_str!("../../../parity/everything.js");

/// Lofts with every end there is, one of which gives a free-form face, a body from an ellipse and a sketch
/// on one from a spline.
const CURVED: &str = r#"
    const at = (x) => [circleAt(200, 2, x), circleAt(204, 1, x)], held = []
    const f = loft(at(200), NEW, (input, [a, b]) => { a.setDirectionEndCondition(value("60 deg"), value("1")); held.push(a.endCondition, b.endCondition, input.centerLineOrRails) })
    loft([circleAt(200, 2, 210), pointAt(204, 210)], NEW, (input, [, b]) => { b.setPointTangentEndCondition(value("1")); held.push(b.endCondition) })
    held.push(loft([circleAt(200, 2, 220), pointAt(204, 220)]).loftSections.item(1).endCondition)
    const s = sketch(); s.sketchCurves.sketchEllipses.add(point(200, 230, 0), point(203, 230, 0), point(200, 231, 0))
    const round = sketch(); round.sketchCurves.sketchFittedSplines.add(collection([point(210, 230, 0), point(213, 230, 0), point(211, 233, 0)])).isClosed = true
    const { sketchFixedSplines } = root.sketches.add(extrude(prof(round), 1).endFaces.item(0)).sketchCurves
    return [f.loftSections, f.sideFaces.item(0).geometry, extrude(prof(s), 1).sideFaces.item(0).geometry, sketchFixedSplines]"#;

/// Every member the API lists has code behind it, on every kind of object that can have it.
#[test]
fn every_member_has_code() {
    // Sheet metal has a design of its own, as each change makes all that comes after it again.
    let [(mut seen, mut tried, mut problems), sheet] = std::thread::scope(|s| {
        [(EVERYTHING, CURVED), (include_str!("sheet/everything.js"), "")]
            .map(|(script, more)| s.spawn(move || members(script, more)))
            .map(|half| half.join().expect("both halves"))
    });
    assert!(tried.len() > 150);
    seen.extend(sheet.0);
    tried.extend(sheet.1);
    problems.extend(sheet.2);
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
            "LoftEndCondition",
            "FlangeEdgeDefinition",
            "HemFeatureDefinition",
        ];
        let name = class.qualified().trim_start_matches("adsk.").to_owned();
        if !base.contains(&class.name.as_str()) && !seen.contains_key(&name) {
            left.push(name);
        }
    }
    assert!(left.is_empty(), "never seen: {left:?}");
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Tries every member of what two scripts leave, the second with the builders of the parity cases: the classes it met, the methods it called and what has no code.
fn members(script: &str, more: &str) -> (BTreeMap<String, u32>, Vec<String>, Vec<String>) {
    let host = open();
    run(&host, script);
    built(&host, more);
    let state = host.state().clone();
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let mut problems = Vec::new();
    // Objects reached by reading properties join the queue behind those the script left.
    let mut walk = state.clone();
    walk.register(Obj::Range(v2(0.0, 0.0), v2(1.0, 1.0)));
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
    (seen, tried, problems)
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

/// A hole that leans leaves an ellipse in the face it comes out of. The numbers are Fusion's for a sketch
/// on that face: the ellipse has a centre, and no lines for its axes.
#[test]
fn a_sketch_on_a_face_has_its_ellipses() {
    let host = open();
    built(
        &host,
        "design.userParameters.add('hole', value('5 mm'), 'mm', ''); box(0, 0, 10, 4, 2)
        const i = root.constructionPlanes.createInput(); i.setByOffset(XZ, value(2)); const s = sketch(root.constructionPlanes.add(i))
        const lean = 20 * Math.PI / 180, at = (along, off) => { const p = s.modelToSketchSpace(point(5 + along * Math.sin(lean) + off * Math.cos(lean), 2, 1 + along * Math.cos(lean) - off * Math.sin(lean))); return point(p.x, p.y, 0) }
        const axis = line(s, at(-3, 0), at(3, 0)), b = line(s, axis.endSketchPoint, at(3, 0.4)), c = line(s, b.endSketchPoint, at(-3, 0.4)), d = line(s, c.endSketchPoint, axis.startSketchPoint)
        for (const l of [b, d]) s.geometricConstraints.addPerpendicular(axis, l)
        s.geometricConstraints.addParallel(axis, c); axis.startSketchPoint.isFixed = axis.endSketchPoint.isFixed = true
        s.sketchDimensions.addDistanceDimension(b.startSketchPoint, b.endSketchPoint, F.DimensionOrientations.AlignedDimensionOrientation, at(4, 0)).parameter.expression = 'hole'
        const j = root.features.revolveFeatures.createInput(prof(s), axis, CUT); j.setAngleExtent(false, value('360 deg')); root.features.revolveFeatures.add(j)
        root.sketches.add(flat(body(), 'z', false)).name = 'on'",
    );
    let on = |what: &str| {
        run(
            &host,
            &format!(
                "const k = root.sketches.itemByName('on'), e = k.sketchCurves.sketchEllipses.item(0)
                const round = () => {{ const {{ x, y }} = e.centerSketchPoint.geometry; return [e.majorAxisRadius, e.minorAxisRadius, Math.abs(x), y, Math.abs(e.majorAxis.y)] }}
                {what}"
            ),
        )
    };
    let round = on("return round()");
    assert!(near(&round, &[0.5320888862, 0.5, 4.6360297657, 2.0, 0.0]), "{round}");
    let whole = on(
        "return [e.isReference, e.majorAxisLine, k.sketchCurves.count, k.sketchPoints.count, k.profiles.count, k.isFullyConstrained]",
    );
    assert_eq!(whole, json!([true, null, 5, 6, 2, true]));
    let wider = on("design.userParameters.itemByName('hole').expression = '10 mm'; return round()");
    assert!(near(&wider, &[1.0641777725, 1.0, 4.6360297657, 2.0, 0.0]), "{wider}");
    // With half of the plate gone, half of it is left.
    let half = on("design.userParameters.itemByName('hole').expression = '5 mm'
        const s = root.sketches.add(root.xYConstructionPlane), cut = adsk.fusion.FeatureOperations.CutFeatureOperation
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(10, 2, 0)); root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(2), cut)
        const f = root.bRepBodies.item(0).faces.toArray().find((f) => Math.abs(f.pointOnFace.z) < 1e-9), n = root.sketches.add(f), a = n.sketchCurves.sketchEllipticalArcs.item(0)
        return [a.majorAxisRadius, a.minorAxisRadius, n.sketchCurves.count, n.sketchPoints.count, n.profiles.count, n.profiles.item(0).areaProperties().area - f.area]");
    assert!(near(&half, &[0.5320888862, 0.5, 6.0, 8.0, 1.0, 0.0]), "{half}");
}

#[test]
fn a_sketch_on_a_face_follows_edges_of_another_kind() {
    let host = open();
    // A pipe with a flat side, cut at a slant, and at last level.
    built(
        &host,
        "rod(0, 0, 1, 4); rod(0, 0, 0.4, 4, CUT); box(0.6, -2, 2, 2, 4, CUT)
        const s = sketch(XZ), P = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z)); return point(p.x, p.y, 0) }
        const a = line(s, P(-2, 2), P(2, 3.5)), b = line(s, a.endSketchPoint, P(2, 6)), c = line(s, b.endSketchPoint, P(-2, 6))
        line(s, c.endSketchPoint, a.startSketchPoint); s.geometricConstraints.addVertical(b)
        for (const p of [a.startSketchPoint, c.startSketchPoint, c.endSketchPoint]) p.isFixed = true
        const up = s.sketchDimensions.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, P(0, 1))
        up.parameter.name = 'up'; const i = root.features.extrudeFeatures.createInput(prof(s), CUT)
        i.setSymmetricExtent(value(6), true); root.features.extrudeFeatures.add(i)
        const on = root.sketches.add(flat(body(), 'z', true)); on.name = 'on'
        const hole = on.sketchCurves.toArray().find((c) => c.length < 3 && c.length > 2); on.geometricConstraints.addCoincident(on.sketchPoints.add(point(9, 9, 0)), hole)",
    );
    let at = |up: &str| {
        run(
            &host,
            &format!(
                "design.allParameters.itemByName('up').expression = '{up}'
                const k = root.sketches.itemByName('on'), face = root.bRepBodies.item(0).faces.toArray().sort((a, b) => b.centroid.z - a.centroid.z)[0]
                const curves = k.sketchCurves.toArray(), most = Math.max(...k.profiles.toArray().map((p) => p.areaProperties().area))
                return [curves.map((c) => [c.objectType.slice(20), c.length]), Math.abs(most - face.area) < 1e-9, k.sketchPoints.count, k.isFullyConstrained,
                  k.geometricConstraints.item(0).entity.length]"
            ),
        )
    };
    let whole = |out: &Json, kinds: [&str; 3], lengths: [f64; 3]| {
        let mut curves: Vec<(String, f64)> = serde_json::from_value(out[0].clone()).unwrap();
        curves.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(curves.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), kinds, "{out}");
        assert!(curves.iter().zip(lengths).all(|(c, l)| (c.1 - l).abs() < 1e-8), "{out}");
        assert_eq!((&out[1], &out[2]), (&json!(true), &json!(6)), "{out}");
        assert!((out[4].as_f64().unwrap() - lengths[1]).abs() < 1e-8, "what is on the hole is on it still: {out}");
    };
    let slanted = (["Line", "Ellipse", "EllipticalArc"], [1.6, 2.5994285412, 4.6129657289]);
    let level = (["Line", "Circle", "Arc"], [1.6, 2.5132741229, 4.4285948712]);
    for (up, (kinds, lengths)) in [("15 mm", slanted), ("0 mm", level), ("15 mm", slanted), ("-15 mm", slanted)] {
        whole(&at(up), kinds, lengths);
    }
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
        refused(script, code, says);
    }
}

#[track_caller]
fn refused(script: &str, code: &str, says: &str) {
    let host: Arc<dyn Host> = open();
    let script = format!("{}\n{script}", include_str!("../../../parity/lib.js"));
    let report = execute(&host, Job::Script(&script), &Options::default());
    assert_eq!(report["error"]["code"], code, "{report}");
    assert!(report["error"]["message"].as_str().unwrap().contains(says), "{report}");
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
    let in_a_part = built(
        &open(),
        r#"
        const part = root.occurrences.addNewComponent(C.Matrix3D.create()), own = part.component, s = own.sketches.add(own.xYConstructionPlane)
        rect(s, 0, 0, 2, 2); const e = own.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW)
        const top = part.bRepBodies.item(0).vertices.toArray().filter((v) => v.geometry.z > 0.5)[0]
        e.extentOne.distance.expression = "30 mm"
        return top.geometry.z"#,
    );
    assert!((in_a_part.as_f64().unwrap() - 3.0).abs() < 1e-12);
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

/// Parts and rigid joints for the tests below: a box with its corner in its origin, the face that looks along `n`,
/// and the bottom of one part on the top of another.
const JOINTED: &str = r#"
    const CENTRE = F.JointKeyPointTypes.CenterKeyPoint, round = (x) => Math.round(x * 1e7) / 1e7 + 0
    const put = (x, y = 0, z = 0, axis, deg) => { const m = C.Matrix3D.create(); if (axis) m.setToRotation(deg * Math.PI / 180, vector(...axis), point(0, 0, 0)); m.translation = vector(x, y, z); return m }
    const part = (m, to = root, [x, y, z] = [3, 2, 1]) => {
      const o = to.occurrences.addNewComponent(m), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
      rect(s, 0, 0, x, y); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(z), NEW); return o }
    const side = (o, n) => o.bRepBodies.item(0).faces.toArray().map((f) => F.JointGeometry.createByPlanarFace(f, null, CENTRE))
      .find((g) => { const z = g.primaryAxisVector; return Math.hypot(z.x - n[0], z.y - n[1], z.z - n[2]) < 1e-6 })
    const joined = (one, two, set = (i) => i.setAsRigidJointMotion()) => { const i = root.joints.createInput(one, two); set(i); return root.joints.add(i) }
    const onto = (one, two) => joined(side(one, [0, 0, -1]), side(two, [0, 0, 1]))
    const at = (o) => { const t = o.transform2.translation; return [t.x, t.y, t.z].map(round) }
    const rows = (o) => o.transform2.asArray().slice(0, 12).map(round)
"#;

fn jointed(host: &Arc<Headless>, script: &str) -> Json {
    built(host, &format!("{JOINTED}\n{script}"))
}

fn near(got: &Json, want: &[f64]) -> bool {
    let got: Vec<f64> = got.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6)
}

/// The x axis that Fusion 2707.1.38 gives a joint on something that looks along z.
#[test]
fn a_joint_on_a_slope_lies_as_in_fusion() {
    for (z, x) in [
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.6, 0.8], [1.0, 0.0, 0.0]),
        ([1e-12, 0.6, 0.8], [1.0, 0.0, 0.0]),
        ([0.9999500037496877, 0.009999500037496877, 0.0], [-0.009999500037496877, 0.9999500037496877, 0.0]),
        ([0.99999999995, 0.0, 9.9999999995e-06], [-9.9999999995e-06, 0.0, 0.99999999995]),
        (
            [0.009999500037496875, 0.5999700022498125, 0.79996000299975],
            [-0.99995000374, 0.0059997000225, 0.0079996000300],
        ),
        ([-0.21398024625545645, 0.8559209850218258, 0.4707565417620042], [-0.9768379877, -0.1874928959, -0.1031210928]),
    ] {
        let [z, x] = [z, x].map(|[x, y, z]| mahito_kernel::v3(x, y, z));
        let frame = mahito_model::eval::joint_frame(mahito_kernel::V3::ZERO, z);
        assert!(frame.x.dist(x) < 1e-9 && frame.y.dist(z.cross(x)) < 1e-9, "{z:?}: {frame:?}");
    }
    let wedge = jointed(
        &open(),
        r#"const w = root.occurrences.addNewComponent(put(10)), own = w.component, s = own.sketches.add(own.xZConstructionPlane)
        const p = [[0, 0], [3, 0], [3, -1], [0, -2]].map(([x, y]) => point(x, y, 0)), a = line(s, p[0], p[1]), b = line(s, a.endSketchPoint, p[2])
        const c = line(s, b.endSketchPoint, p[3]); line(s, c.endSketchPoint, a.startSketchPoint)
        own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(2), NEW)
        const base = part(put(0)); w.isGroundToParent = false
        joined(side(w, [0.1 ** 0.5, 0, 0.9 ** 0.5]), side(base, [0, 0, 1])); return rows(w)"#,
    );
    let there = [-0.9486833, 0.0, 0.3162278, 2.4486833, 0.0, -1.0, 0.0, 2.0, 0.3162278, 0.0, 0.9486833, -0.8973666];
    assert!(near(&wedge, &there), "{wedge}");
}

/// Where Fusion 2707.1.38 has the part, with the joint driven to 28.6 degrees or 7 mm.
#[test]
fn the_offset_of_a_joint_goes_along_with_its_motion() {
    let revolve = |axis: &str| {
        format!(
            "(i) => i.setAsRevoluteJointMotion(F.JointDirections.{axis}AxisJointDirection), 'rotationValue', 28.6 * Math.PI / 180"
        )
    };
    let slide = "(i) => i.setAsSliderJointMotion(F.JointDirections.XAxisJointDirection), 'slideValue', 0.7".to_owned();
    let rows = |x: [f64; 4], y: [f64; 4], z: [f64; 4]| [x, y, z].concat();
    for (how, turned, want) in [
        (
            revolve("X"),
            true,
            rows(
                [0.3717595, 0.6381564, 0.6742042, 0.0480286],
                [-0.5105697, -0.4659957, 0.7226109, 2.3743865],
                [0.775315, -0.6128657, 0.152585, -0.0080923],
            ),
        ),
        (
            revolve("Y"),
            true,
            rows(
                [0.6530083, 0.6454094, 0.3962661, -0.3379247],
                [0.1046977, -0.5951332, 0.7967778, 1.46827],
                [0.750079, -0.4788144, -0.4561998, 0.083943],
            ),
        ),
        (
            revolve("Z"),
            true,
            rows(
                [0.2459759, 0.9579177, 0.1479511, 0.1410247],
                [-0.0727957, -0.1339527, 0.9883104, 1.3584909],
                [0.9665385, -0.2538707, 0.0367831, -0.5543457],
            ),
        ),
        (
            slide.clone(),
            true,
            rows(
                [0.2459759, 0.7702124, 0.588446, 0.81078],
                [-0.0727957, -0.5907043, 0.8035976, 1.9937959],
                [0.9665385, -0.2405019, -0.0892309, -0.6769442],
            ),
        ),
        (
            slide,
            false,
            rows(
                [-0.2459759, -0.3254638, 0.9130001, 2.4369118],
                [0.0727957, 0.933077, 0.352233, 0.7017367],
                [-0.9665385, 0.1531033, -0.2058221, 2.5365383],
            ),
        ),
    ] {
        let more = if turned { "i.offset = value('4 mm'); i.angle = value('33 deg')" } else { "i.isFlipped = true" };
        let got = jointed(
            &open(),
            &format!(
                "const two = part(put(0, 0, 0, [1, 2, 3], 25)), one = part(put(8, 3, 0, [3, 1, 1], 70), root, [2, 1.5, 0.5])
                 const [set, name, to] = [{how}]
                 const j = joined(side(one, [1, 0, 0]), side(two, [0, 0, 1]), (i) => {{ set(i); {more} }})
                 j.jointMotion[name] = to; return rows(one)"
            ),
        );
        assert!(near(&got, &want), "{how}: {got}");
    }
}

/// As Fusion 2707.1.38 has it. Pinned is a step in the timeline there, and grounded is not.
#[test]
fn what_holds_the_parts_of_a_joint_says_which_one_moves() {
    let host = open();
    let hold = r#"const HOLD = { free: () => {}, parent: (o) => { o.isGroundToParent = true }, pinned: (o) => { o.isGrounded = true } }
        part(put(-9)); let y = 0
        const pair = () => [part(put(8, y += 10)), part(put(0, y))], here = (o) => { const [x, , z] = at(o); return [x, z] }
    "#;
    let table = jointed(
        &host,
        &format!(
            "{hold} const out = {{}}
            for (const a in HOLD) for (const b in HOLD) {{
              const [one, two] = pair(); HOLD[a](one); HOLD[b](two)
              let how; try {{ how = onto(one, two).healthState }} catch (e) {{ how = e.code }}
              out[`${{a}} on ${{b}}`] = [here(one), here(two), how]
            }}
            return out"
        ),
    );
    let moves = json!([[0, 1], [0, 0], 0]);
    let refused = json!([[8, 0], [0, 0], "MODEL_ERROR"]);
    let stay = json!([[8, 0], [0, 0], 1]);
    assert_eq!(
        table,
        json!({
            "free on free": moves, "free on parent": moves, "free on pinned": moves,
            "parent on free": [[8, 0], [8, 1], 0], "parent on parent": stay, "parent on pinned": stay,
            "pinned on free": refused, "pinned on parent": refused, "pinned on pinned": refused,
        })
    );
    let later = jointed(
        &open(),
        &format!(
            "{hold} const out = [], go = (hold) => {{
              const parts = pair(), j = onto(...parts); hold(...parts)
              for (const offset of ['0 mm', '20 mm']) {{ j.offset.expression = offset; out.push([...parts.map(here), j.healthState]) }}
              return parts
            }}
            const [one, two] = go(HOLD.pinned); go(HOLD.parent); go((a, b) => {{ HOLD.parent(a); HOLD.parent(b) }})
            // For the next joint it does hold.
            const third = part(put(20, y)); try {{ onto(one, third) }} catch (e) {{ out.push(e.message) }}
            root.joints.item(0).deleteMe(); out.push(here(one)); return out"
        ),
    );
    assert_eq!(later[0], json!([[0, 1], [0, 0], 0]));
    assert_eq!(later[1], json!([[0, 3], [0, 0], 0]));
    assert_eq!(later[2], json!([[8, 0], [8, 1], 0]));
    assert_eq!(later[3], json!([[8, 0], [8, 3], 0]));
    assert_eq!((&later[4], &later[5]), (&stay, &stay));
    assert!(later[6].as_str().unwrap().contains("Component2:1 is pinned"), "{later}");
    assert_eq!(later[7], json!([8, 0]));
}

/// As Fusion 2707.1.38 has it: letting go of a pin is a step after the joint, which stays as it was.
#[test]
fn a_joint_keeps_what_held_its_parts() {
    let host = open();
    let seen = jointed(
        &host,
        "part(put(-9)); const a = part(put(0, 50)), b = part(put(5, 50)); b.isGroundToParent = true; a.isGrounded = true
         const j = onto(b, a), h = j.healthState; a.isGrounded = false; return [at(b), at(a), h, j.healthState, a.isGrounded]",
    );
    assert_eq!(seen, json!([[5, 50, 0], [0, 50, 0], 1, 1, false]));
    let on = "const [, a, b] = root.occurrences.toArray(), j = root.joints.item(0)";
    let (back, _) = Model::from_outline(&host.model().outline()).expect("it comes back");
    for doc in [back.doc, Document::from_json(&host.model().doc.to_json()).unwrap()] {
        let host = Arc::new(Headless::new(Model::new(doc).unwrap(), false));
        assert_eq!(
            jointed(&host, &format!("{on}; return [at(b), at(a), j.healthState]")),
            json!([seen[0], seen[1], 1])
        );
        // For the next joint it is free. The first one then has it before that, but does not change by itself. Let go
        // before the first one, that moves it.
        let later = jointed(
            &host,
            &format!(
                "{on}; const c = part(put(9, 50)); onto(a, c); const out = [at(a)]; root.joints.item(1).deleteMe()
                 out.push([true, false].map((before) => {{ j.timelineObject.rollTo(before); return a.isGrounded }}))
                 j.timelineObject.rollTo(true); a.isGrounded = false; design.timeline.moveToEnd()
                 out.push(at(a), j.healthState, a.isGrounded); return out"
            ),
        );
        assert_eq!(later, json!([[5, 52, 1], [true, false], [5, 52, 1], 0, false]), "{later}");
    }
    // What the warning says to do helps.
    let again = "j.deleteMe(); return [onto(b, a).healthState, at(a), at(b)]";
    assert_eq!(jointed(&host, &format!("{on}; {again}")), json!([0, [5, 52, 1], [5, 50, 0]]));
}

/// The first Mahitos would forget it, and grounded the part would stay where it is.
#[test]
fn a_document_keeps_where_a_part_was_before() {
    let host = open();
    jointed(&host, "part(put(0)); part(put(1)).transform2 = put(4)");
    let text = host.model().doc.to_json();
    assert!(text.contains("\"mahito\": 2"), "{text}");
    let host = Arc::new(Headless::new(Model::new(Document::from_json(&text).unwrap()).unwrap(), false));
    let back = "const o = root.occurrences.item(1), was = at(o); o.isGroundToParent = true; return [was, at(o)]";
    assert_eq!(jointed(&host, back), json!([[4, 0, 0], [1, 0, 0]]));
    assert!(host.model().doc.to_json().contains("\"mahito\": 1"));
}

/// A pull reads such a design feature by feature, and the first Mahitos would move the wrong part.
#[test]
fn a_document_keeps_when_a_part_was_pinned() {
    let host = open();
    jointed(&host, "const one = part(put(8)), two = part(put(0)); one.isGroundToParent = false");
    let format = |doc: &Document| serde_json::from_str::<Json>(&doc.to_json()).unwrap()["mahito"].clone();
    assert_eq!(format(&host.model().doc), 1);
    jointed(&host, "root.occurrences.item(1).isGrounded = true");
    let stood = jointed(
        &host,
        "const [one, two] = root.occurrences.toArray(); onto(one, two); one.isGrounded = true; return at(one)",
    );
    assert_eq!(stood, json!([0, 2, 1]));
    let (back, _) = Model::from_outline(&host.model().outline()).expect("it comes back");
    for doc in [back.doc, Document::from_json(&host.model().doc.to_json()).unwrap()] {
        assert_eq!(format(&doc), 2);
        let host = Arc::new(Headless::new(Model::new(doc).unwrap(), false));
        let now = jointed(&host, "return [at(root.occurrences.item(0)), root.joints.item(0).healthState]");
        assert_eq!(now, json!([[0, 2, 1], 0]));
    }
}

/// The first format does not say since when a part is pinned. Fusion takes only one order.
#[test]
fn an_older_document_has_its_pins_after_the_joints_they_would_forbid() {
    let host = open();
    let script = "part(put(-9)); const a = part(put(0, 20)), b = part(put(8, 20)), c = part(put(0, 30)), d = part(put(8, 30)); onto(b, a); onto(d, c)
         const nest = root.occurrences.addNewComponent(put(0, 50)).component; part(put(0), nest); part(put(5), nest)";
    jointed(&host, script);
    let mut json: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
    let parts: Vec<_> =
        json["timeline"].as_array_mut().unwrap().iter_mut().filter(|f| f["type"] == "occurrence").collect();
    let [_, _, b, c, _, _, _, nested] = &mut parts.into_iter().collect::<Vec<_>>()[..] else { panic!("eight parts") };
    for part in [b, c, nested] {
        part["pinned"] = json!(true);
    }
    let doc = Document::from_json(&json.to_string()).expect("it reads");
    let host = Arc::new(Headless::new(Model::new(doc).expect("it opens"), false));
    let seen = jointed(
        &host,
        "const all = root.occurrences.toArray(), [, a, b, c, d, nest] = all, j = root.joints.item(0)
         const out = [...[a, b, c, d].map(at), nest.component.occurrences.toArray().map((o) => o.isGroundToParent), root.joints.toArray().map((j) => j.healthState), [a, b, c, d].map((o) => o.isGrounded)]
         j.timelineObject.rollTo(false); out.push([b, c].map((o) => o.isGrounded)); j.timelineObject.rollTo(true); out.push([b, c].map((o) => o.isGrounded))
         return out",
    );
    let wanted = json!([
        [0, 20, 0],
        [0, 22, 1],
        [0, 30, 0],
        [0, 32, 1],
        [true, true],
        [0, 0],
        [false, true, true, false],
        [true, true],
        [false, true]
    ]);
    assert_eq!(seen, wanted, "{seen}");
}

/// Round parts, as Fusion 2707.1.38 was asked with them. A joint that only warned has its part before the next one.
#[test]
fn a_part_that_is_let_go_moves_with_the_next_joint() {
    let seen = jointed(
        &open(),
        "part(put(-50)); const disc = (x, y) => { const o = root.occurrences.addNewComponent(put(x, y)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
           s.sketchCurves.sketchCircles.addByCenterRadius(point(0, 0, 0), 1); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW); return o }
         const rim = (o, i) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().sort((p, q) => p.boundingBox.minPoint.z - q.boundingBox.minPoint.z)[i], CENTRE)
         const on = (one, two, set) => joined(rim(one, 0), rim(two, 1), set), out = []
         const stuck = (y, set) => { const a = disc(0, y), b = disc(5, y); b.isGroundToParent = true; a.isGrounded = true; return [a, b, on(b, a, set)] }
         const now = ([a, b, j]) => [at(b), at(a), j.healthState]
         const first = stuck(10); first[0].isGrounded = false; first[2].offset.expression = '5 mm'; out.push(now(first))
         const next = stuck(50), c = disc(10, 50); next[0].isGrounded = false; const k = on(next[0], c); out.push([...now(next), at(c), k.healthState])
         const turned = stuck(80, (i) => i.setAsRevoluteJointMotion(2)); turned[2].jointMotion.rotationValue = 0.5
         out.push([...now(turned), turned[2].jointMotion.rotationValue]); return out",
    );
    assert_eq!(
        seen,
        json!([
            [[5, 10, 0], [0, 10, 0], 1],
            [[5, 50, 0], [5, 50, -1], 1, [5, 50, -2], 0],
            [[5, 80, 0], [0, 80, 0], 1, 0]
        ])
    );
}

/// As Fusion 2707.1.38 has it: a pin has a place of its own in the timeline, and only parts in the root have one.
#[test]
fn a_pin_counts_from_where_it_is_in_the_timeline() {
    let seen = jointed(
        &open(),
        "part(put(-50)); const a = part(put(0, 40)), b = part(put(8, 40)), j = onto(b, a); root.sketches.add(root.xYConstructionPlane); b.isGrounded = true
         j.timelineObject.rollTo(false); const out = [b.isGrounded]; design.timeline.moveToEnd(); out.push(b.isGrounded)
         const inner = part(put(0), a.component); for (const f of [() => inner.isGrounded, () => { inner.isGrounded = true }]) try { f() } catch (e) { out.push(e.message.includes('sub component')) }
         return [...out, inner.isGroundToParent]",
    );
    assert_eq!(seen, json!([false, true, true, true, true]));
}

/// As Fusion 2707.1.38 has it.
#[test]
fn a_joint_does_not_move_a_pinned_part() {
    let seen = jointed(
        &open(),
        "part(put(-50)); const a = part(put(0)), b = part(put(5)); b.isGrounded = true
         try { onto(b, a) } catch (e) { return [e.message, root.joints.count, at(a), at(b)] }",
    );
    assert!(seen[0].as_str().unwrap().contains("Component3:1 is pinned"), "{seen}");
    assert_eq!((&seen[1], &seen[2], &seen[3]), (&json!(0), &json!([0, 0, 0]), &json!([5, 0, 0])));
    // With the timeline rolled back, one can come before a joint that is there. Then the other part comes to it, and
    // both stay when it is let go. For a next joint they are tied as any others.
    let seen = jointed(
        &open(),
        "part(put(-50)); const a = part(put(0, 30)), b = part(put(5, 30)), c = part(put(9, 30)), out = []
         const j = joined(side(b, [0, 0, -1]), side(a, [0, 0, 1]), (i) => i.setAsRevoluteJointMotion(2)), now = () => out.push([at(a), at(b), j.healthState, b.isGrounded])
         j.jointMotion.rotationValue = 28.6 * Math.PI / 180; now(); j.timelineObject.rollTo(true); b.isGrounded = true; design.timeline.moveToEnd(); now()
         out.push(j.jointMotion.rotationValue); b.isGrounded = false; now(); onto(b, c); now(); b.isGrounded = true; j.jointMotion.rotationValue = 28.6 * Math.PI / 180
         return [...out.slice(1), Math.abs(rows(a)[1]), at(b)]",
    );
    let stay = |pinned: bool| json!([[5, 32, 1], [5, 30, 0], 0, pinned]);
    assert_eq!(seen, json!([stay(true), 0, stay(false), [[9, 30, 0], [9, 32, 1], 0, false], 0.4786919, [9, 32, 1]]));
    // If neither can move, none does.
    let seen = jointed(
        &open(),
        "part(put(-50)); const a = part(put(0, 30)), b = part(put(5, 30)), j = onto(b, a); j.timelineObject.rollTo(true)
         a.isGrounded = b.isGrounded = true; design.timeline.moveToEnd(); return [at(a), at(b), j.healthState]",
    );
    assert_eq!(seen, json!([[0, 30, 0], [5, 30, 0], 1]));
}

/// As Fusion 2707.1.38 has it, with one decimal for angles in its preferences, as it comes.
#[test]
fn a_joint_is_turned_by_tenths_of_a_degree() {
    let seen = jointed(
        &open(),
        "const deg = Math.PI / 180, parts = [part(put(0)), part(put(5)), part(put(10))], pair = (o) => [side(o, [0, 0, -1]), side(o, [0, 0, 1])]
         const hinge = joined(pair(parts[1])[0], pair(parts[0])[1], (i) => i.setAsRevoluteJointMotion(2)).jointMotion
         const rail = joined(pair(parts[2])[0], pair(parts[0])[1], (i) => i.setAsSliderJointMotion(2)).jointMotion
         rail.slideValue = 0.123456789
         return [...[0.5 / deg, 28.65, -28.65, 0.04, 400.123].map((d) => { hinge.rotationValue = d * deg; return round(hinge.rotationValue / deg) }), rail.slideValue]",
    );
    assert_eq!(seen, json!([28.6, 28.7, -28.7, 0, 400.1, 0.123456789]));
}

/// As Fusion 2707.1.38 has it.
#[test]
fn parts_are_grounded_without_being_asked() {
    let seen = jointed(
        &open(),
        "const grounded = (o) => o.isGroundToParent, first = part(put(0)), later = part(put(1)), nest = root.occurrences.addNewComponent(put(2)).component
         const out = [[first, later, part(put(0), nest), part(put(5), nest)].map(grounded)]
         const copy = (o) => grounded(root.occurrences.addExistingComponent(o.component, put(9)))
         out.push([copy(first), copy(later)]); first.isGroundToParent = false; out.push(copy(first))
         later.transform2 = put(4, 5, 6); out.push([at(later), later.initialTransform.translation.x])
         later.isGroundToParent = true; out.push(at(later)); later.transform2 = put(7); later.isGroundToParent = false; out.push(at(later))
         return out",
    );
    let wanted = json!([[true, false, true, false], [true, false], false, [[4, 5, 6], 1], [1, 0, 0], [7, 0, 0]]);
    assert_eq!(seen, wanted);
}

/// As Fusion 2707.1.38 has it: only a new part is grounded for being the first in its component.
#[test]
fn a_copy_is_grounded_as_its_source() {
    let seen = jointed(
        &open(),
        "part(put(-50)); return [false, true].map((on) => { const a = part(put(0, 40)); a.isGroundToParent = on
           const nest = root.occurrences.addNewComponent(put(0, 45)).component
           return nest.occurrences.addExistingComponent(a.component, put(0)).isGroundToParent })",
    );
    assert_eq!(seen, json!([false, true]));
}

/// As Fusion 2707.1.38 has it.
#[test]
fn where_a_part_was_put_can_be_changed_from_just_after_it() {
    let seen = jointed(
        &open(),
        "const a = part(put(3)), b = root.occurrences.addExistingComponent(a.component, put(1, 1, 1)), out = []
         const now = () => [at(b), at({ transform2: b.initialTransform })]
         for (const to of [put(0), put(2, 2, 2)]) { b.timelineObject.rollTo(false); b.initialTransform = to; design.timeline.moveToEnd(); out.push(now()) }
         part(put(9)); try { b.initialTransform = put(5) } catch (e) { out.push(e.code) }
         return [...out, now()]",
    );
    let there = json!([[2, 2, 2], [2, 2, 2]]);
    assert_eq!(seen, json!([[[0, 0, 0], [0, 0, 0]], there, "MODEL_ERROR", there]));
}

/// As Fusion 2707.1.38 has it: an identity matrix says nothing of where a copy goes.
#[test]
fn a_copy_without_a_place_is_where_the_first_one_is() {
    let seen = jointed(
        &open(),
        "const way = (o) => [...at(o), ...rows(o).filter((_, i) => i === 0 || i === 4)], first = put(1, 2, 3, [0, 0, 1], 0.7 * 180 / Math.PI)
         const nest = root.occurrences.addNewComponent(put(0)).component
         return [root, nest].map((to) => { const own = part(first, to).component
           return [put(0), put(5, 0, 1, [0, 0, 1], -0.4 * 180 / Math.PI)].map((m) => to.occurrences.addExistingComponent(own, m)).map((o) => [way(o), way({ transform2: o.initialTransform })]) })",
    );
    for copies in seen.as_array().unwrap() {
        for (i, there) in
            [[1.0, 2.0, 3.0, 0.7648422, 0.6442177], [5.0, 0.0, 1.0, 0.921061, -0.3894183]].iter().enumerate()
        {
            assert!(near(&copies[i][0], there) && near(&copies[i][1], there), "{seen}");
        }
    }
    // Where it is seen from the root, with all that is above it.
    let seen = jointed(
        &open(),
        "const nest = root.occurrences.addNewComponent(put(0, 80, 0, [0, 0, 1], 90)).component, first = part(put(3), nest)
         const o = root.occurrences.addExistingComponent(first.component, put(0)); return [...at(o), ...rows(o).slice(0, 2)]",
    );
    assert_eq!(seen, json!([0, 83, 0, 0, -1]));
    let seen = jointed(
        &open(),
        "const way = (o) => [...at(o), ...rows(o).slice(0, 2)], nest = (...m) => root.occurrences.addNewComponent(put(...m)).component, Z = [0, 0, 1]
         const copy = (o, to = root) => way(to.occurrences.addExistingComponent(o.component, put(0)))
         const a = part(put(3, 70)), n = nest(0, 80, 0, Z, 90), into = copy(a, n)
         const m = nest(20, 95, 1), b = part(put(3), nest(0, 90, 0, Z, 90)), across = copy(b, m)
         a.timelineObject.isSuppressed = true; let why; try { copy(a) } catch (e) { why = e.message }
         return [into, across, why]",
    );
    assert_eq!((&seen[0], &seen[1]), (&json!([-10, -3, 0, 0, 1]), &json!([-20, -2, -1, 0, -1])));
    assert!(seen[2].as_str().unwrap().contains("suppressed"), "{seen}");
}

/// As Fusion 2707.1.38 has it: in a component that is turned, a copy goes somewhere else than its matrix says. The
/// numbers are from `W⁻¹·S·W·S⁻¹·M`, as `docs/design.md` has it.
#[test]
fn a_copy_in_a_turned_component_is_where_fusion_puts_it() {
    let copies = |arrange: &str| {
        let script = "const Z = [0, 0, 1], M = put(5, 6, 0, Z, 10), A = put(1, 2, 0, Z, 40)
            const nest = (to = root, m = put(0, -20, 0, Z, 90)) => to.occurrences.addNewComponent(m), Q = put(30, 3, 0, Z, 25)
            const way = (o) => { const a = o.transform2.asArray(); return [Math.atan2(a[4], a[0]) * 180 / Math.PI, a[3], a[7]] }
            const copies = (to, from) => [M, put(0)].map((m) => to.occurrences.addExistingComponent(from.component, m))
            const set = (o, m = M) => { root.sketches.add(root.xYConstructionPlane); o.timelineObject.rollTo(false); o.initialTransform = m; design.timeline.moveToEnd(); return way(o) }
            const wrong = (go) => { try { return go() } catch (e) { return e.message } }";
        jointed(&open(), &format!("{script}\n{arrange}"))
    };
    let check = |arrange: &str, want: &[[f64; 3]]| {
        let seen = copies(arrange);
        let well = want.iter().enumerate().all(|(i, want)| near(&seen[i], want));
        assert!(well && seen.as_array().unwrap().len() == want.len(), "{arrange}: {seen}, wanted {want:?}");
    };
    let own = [40.0, 1.0, 2.0];
    check(
        "const n = nest().component, [p, q] = copies(n, part(A, n)); return [way(p), way(q), set(p)]",
        &[[10.0, 20.855752, 11.679111], own, [-80.0, 26.0, -5.0]],
    );
    check(
        "const n = nest(nest().component, Q).component, [p, q] = copies(n, part(A, n)); return [way(p), way(q), set(p)]",
        &[[10.0, 2.509224, 3.67101], own, [-105.0, -7.006177, -5.559989]],
    );
    check(
        "const a = part(A), [p, q] = copies(nest().component, a); return [way(p), way(q), set(p)]",
        &[[10.0, 10.679111, -9.855752], [-50.0, 22.0, -1.0], [-80.0, 26.0, -5.0]],
    );
    check(
        "const [p, q] = copies(root, part(A, nest().component)); return [way(p), way(q)]",
        &[[10.0, 5.0, 6.0], [130.0, -2.0, -19.0]],
    );
    check(
        "const o = nest(), a = part(A, o.component); o.isGroundToParent = false; o.transform2 = Q; return copies(o.component, a).map(way)",
        &[[10.0, -3.008101, 24.346528], own],
    );
    check(
        "const n = nest().component; return [way(nest(n, M))]", // a new one goes where the matrix says
        &[[10.0, 5.0, 6.0]],
    );
    // One that is there twice: the first use counts, and to put it elsewhere one has to be told.
    let seen = copies(
        "const o = nest(), n = o.component, second = root.occurrences.addExistingComponent(n, Q), [p] = copies(n, part(A, n))
         const out = [way(p), wrong(() => set(p))]; design.timeline.moveToEnd()
         for (const use of [o, second]) { set(p.createForAssemblyContext(use)); out.push(way(p)) }
         out.push(way(p.createForAssemblyContext(second)))
         o.timelineObject.isSuppressed = true; out.push(wrong(() => copies(n, p))); return out",
    );
    for (i, want) in [
        (0, [10.0, 20.855752, 11.679111]),
        (2, [-80.0, 26.0, -5.0]),
        (3, [-15.0, -21.38984, 13.28438]),
        (4, [10.0, 5.0, 6.0]),
    ] {
        assert!(near(&seen[i], &want), "{i}: {seen}");
    }
    assert_eq!(
        (&seen[1], &seen[5]),
        (&json!("Failed to find the occurrence path to edit."), &json!("Component is not in this design."))
    );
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
    let change = render::Change { added: parts.clone(), removed: Vec::new() };
    let plain = render::Scene { parts, sketches, change: None };
    let changed = render::Scene { parts: Vec::new(), sketches: plain.sketches.clone(), change: Some(change) };
    for (scene, perspective) in [(&plain, false), (&plain, true), (&changed, false), (&changed, true)] {
        let camera = Camera { perspective, ..state.camera };
        let view = render::View { camera, all: !perspective, width: 400, height: 300, units: Units::Millimetres };
        let whole = render::png(scene, &view, 600);
        for strip in [2, 14, 256] {
            assert!(render::png(scene, &view, strip) == whole, "in strips of {strip}");
        }
    }
}

/// A feature is made from exactly the profiles that were picked, whatever the sketch looks like.
#[test]
fn a_feature_takes_what_was_picked() {
    let rows = built(
        &open(),
        r#"
        const rows = [], volume = (f) => f.healthState ? f.errorOrWarningMessage : f.bodies.toArray().reduce((sum, b) => sum + b.volume, 0)
        const grid = (s, n) => { rect(s, 0, 0, n, n); for (let i = 1; i < n; i++) { line(s, point(i, 0, 0), point(i, n, 0)); line(s, point(0, i, 0), point(n, i, 0)) } }
        const mid = (p) => p.areaProperties().centroid
        const three = (s) => s.profiles.toArray().filter((p) => mid(p).x > 1 || mid(p).y > 1)
        { const s = sketch(XZ); grid(s, 2) // turned all the way round
          const i = root.features.revolveFeatures.createInput(collection(three(s)), root.zConstructionAxis, NEW); i.setAngleExtent(false, value("360 deg"))
          rows.push(["revolved", 7 * Math.PI, volume(root.features.revolveFeatures.add(i))]) }
        { const s = sketch(), n = 2; grid(s, n) // cut out of the plate below it
          const plate = sketch(); rect(plate, 0, 0, 2, 2); const body = extrude(prof(plate), "10 mm").bodies.item(0)
          const i = root.features.extrudeFeatures.createInput(collection(three(s)), CUT); i.setDistanceExtent(false, value("10 mm")); i.participantBodies = [body]
          root.features.extrudeFeatures.add(i); rows.push(["cut", 1, body.volume]) }
        { const s = sketch(); circle(s, 0, 0, 1); line(s, point(0.3, -2, 0), point(0.3, 2, 0)) // the same one twice
          const p = smallest(s); rows.push(["twice", area(p), volume(extrude(collection([p, p]), "10 mm"))]) }
        { const s = sketch(); rect(s, 0, 0, 3.91, 5.22); circle(s, 1.6, 1.5, 1.25) // a line joins the hole to the edge
          line(s, point(1.48, 3.17, 0), point(6.2, 3.68, 0)); line(s, point(1.41, 2.59, 0), point(4.76, 4.1, 0))
          const p = s.profiles.toArray().sort((p, q) => area(q) - area(p))[0]; rows.push(["joined", area(p), volume(extrude(p, "10 mm"))]) }
        let seed = 7; const next = (a, b) => { seed = (seed * 48271) % 2147483647; return a + (b - a) * seed / 2147483647 }
        for (let n = 0; n < 60; n++) {
          const s = sketch(); if (n % 3) rect(s, 0, 0, next(3, 6), next(3, 6)); else grid(s, 3)
          for (let k = next(1, 4); k > 0; k--) next(0, 1) < 0.5 ? circle(s, next(0, 6), next(0, 6), next(0.3, 2)) : line(s, point(next(-1, 7), next(-1, 7), 0), point(next(-1, 7), next(-1, 7), 0))
          const took = s.profiles.toArray().filter(() => next(0, 1) < 0.7); if (took.length < 1) continue
          let f; try { f = extrude(collection(took), "10 mm") } catch (e) { if (e.message.includes("touch itself")) continue; throw e }
          const wanted = took.reduce((sum, p) => sum + area(p), 0), l = line(s, point(-1, next(0, 3), 0), point(7, next(0, 3), 0))
          rows.push([n, wanted, volume(f)]); l.deleteMe(); rows.push([n, wanted, volume(f)])
        }
        return rows"#,
    );
    let rows = rows.as_array().unwrap();
    let near = |r: &Json| r[1].as_f64().zip(r[2].as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-5);
    let wrong: Vec<&Json> = rows.iter().filter(|r| !near(r)).collect();
    assert!(wrong.is_empty() && rows.len() > 60, "{} rows, {wrong:#?}", rows.len());
}

/// A feature made from several profiles follows each of them for itself. Fusion's volumes, 10 mm high:
/// all cells but the lower left one of a square, all but the middle one of nine, and a plate without
/// the lens of two circles on it.
#[test]
fn picked_profiles_are_followed_one_by_one() {
    let rows = built(
        &open(),
        r#"
        const L = (s, a, b, c, d) => line(s, point(a, b, 0), point(c, d, 0))
        const shapes = {
          ell: (s) => { rect(s, 0, 0, 4, 4); return { v: L(s, 2, 0, 2, 4), h: L(s, 0, 2, 4, 2), pick: ([x, y]) => !(x < 2 && y < 2) } },
          ring: (s) => { rect(s, 0, 0, 3, 3); const v = L(s, 1, 0, 1, 3); L(s, 2, 0, 2, 3); const h = L(s, 0, 1, 3, 1); L(s, 0, 2, 3, 2); return { v, h, pick: ([x, y]) => Math.hypot(x - 1.5, y - 1.5) > 0.4 } },
          lens: (s) => { rect(s, 0, 0, 6, 4); const c = circle(s, 2.5, 2, 1); circle(s, 3.5, 2, 1); return { c, pick: ([x, y], a) => !(Math.abs(x - 3) < 0.05 && a < 2) } },
        }
        const shift = (l, x, y) => { for (const p of [l.startSketchPoint, l.endSketchPoint]) p.move(vector(x, y, 0)) }
        const v = (by) => (s, g) => shift(g.v, by, 0), h = (by) => (s, g) => shift(g.h, 0, by), c = (by) => (s, g) => g.c.centerSketchPoint.move(vector(by, 0, 0))
        const both = (one, two) => (s, g) => { one(s, g); two(s, g) }
        const lines = [(s) => L(s, 1, -1, 1, 5), (s) => L(s, 2.6, -1, 2.6, 5), (s) => L(s, -1, 0.5, 7, 1.5)]
        const table = {
          ell: [...lines.map((l) => [l, 12]), [v(-0.4), 12.8], [v(1), 10], [both(v(-0.4), h(1)), 11.2], [(s, g) => g.v.endSketchPoint.move(vector(0, -0.5, 0)), 12],
            [v(2.5), 16], [(s, g) => g.v.deleteMe(), 16], [both(v(2.5), h(2.5)), 16]],
          ring: [...lines.map((l) => [l, 8]), [v(-0.5), 7.5], [v(0.8), 8.8], [v(1.2), 8.8], [both(v(-0.5), h(1.2)), 8.7], [v(-1.5), 9], [(s, g) => g.v.deleteMe(), 9]],
          lens: [...lines.map((l) => [l, 22.7716]), [c(0.6), 21.653], [(s, g) => g.c.radius = 0.4, 23.7701], [c(1), 20.8584], [c(-1.3), 17.7168], [c(-2), 18.331],
            [c(-6), 20.8584], [(s, g) => g.c.deleteMe(), 20.8584]],
        }
        const first = { ell: 12, ring: 8, lens: 22.7716 }, rows = []
        for (const [name, edits] of Object.entries(table)) for (const [i, [edit, wanted]] of edits.entries()) {
          const s = sketch(), g = shapes[name](s), at = (p) => { const c = p.areaProperties().centroid; return [c.x, c.y] }
          const took = s.profiles.toArray().filter((p) => g.pick(at(p), area(p))), f = extrude(collection(took), "10 mm")
          const volume = () => f.healthState ? f.errorOrWarningMessage : f.bodies.toArray().reduce((sum, b) => sum + b.volume, 0)
          const before = volume(); edit(s, g)
          rows.push([`${name} ${i}`, before, first[name], volume(), wanted])
          f.deleteMe(); s.deleteMe()
        }
        return rows"#,
    );
    let near = |a: &Json, b: &Json| a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-4);
    let wrong: Vec<&Json> =
        rows.as_array().unwrap().iter().filter(|r| !near(&r[1], &r[2]) || !near(&r[3], &r[4])).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The arcs round the ends of an extrusion all turn the way the sketch faces, also where several profiles are picked,
/// but for those of holes, and at the far end those that go inward. Two circles of radius 10 that overlap by as much,
/// with a hole of radius 2 where they do. The sums are what Fusion gave for this script.
#[test]
fn arcs_of_an_outline_turn_one_way() {
    let sums = built(
        &open(),
        r#"
        const sums = []
        for (const pick of [[3], [1], [0, 1], [1, 2, 3], [0, 1, 2, 3]]) {
          const s = sketch(); circle(s, 0, 0, 1); circle(s, 1, 0, 1); circle(s, 0.5, 0, 0.2)
          const all = s.profiles.toArray().sort((p, q) => area(p) - area(q))
          const f = extrude(collection(pick.map((i) => all[i])), "10 mm"); let sum = 0
          for (const e of f.bodies.item(0).edges.toArray()) if (e.geometry.curveType !== C.Curve3DTypes.Line3DCurveType) sum += e.geometry.normal.z * e.length
          sums.push([f.bodies.count, sum / Math.PI])
        }
        return sums"#,
    );
    // In thirds of a turn at both ends: an outer arc is two, one between the circles is one, or none if it goes inward.
    let third = 4.0 / 3.0;
    let wanted = [2.0 * third, 2.0 * third - 0.8, 2.0 * third, 4.0 * third - 0.8, 4.0 * third];
    for (i, wanted) in wanted.into_iter().enumerate() {
        assert_eq!(sums[i][0], 1, "{sums}");
        assert!((sums[i][1].as_f64().unwrap() - wanted).abs() < 1e-6, "{i}: {sums}");
    }
}

/// What Fusion makes of a feature when the curves of its profiles move, 10 mm high.
#[test]
fn a_feature_takes_what_its_curves_still_bound() {
    let builders = r#"
        const s = sketch(), level = F.DimensionOrientations.HorizontalDimensionOrientation, L = s.sketchCurves.sketchLines
        const plate = (w = 4, h = 3) => rect(s, 0, 0, w, h)
        const by = (c, x, y = 0) => c.centerSketchPoint.move(vector(x, y, 0))
        // An upright line, which `at` moves.
        const across = (x, y0, y1) => {
          const l = line(s, point(x, y0, 0), point(x, y1, 0)); s.geometricConstraints.addVertical(l)
          const d = s.sketchDimensions.addDistanceDimension(s.originPoint, l.startSketchPoint, level, point(x / 2, y0 - 1, 0)).parameter
          return { line: l, at: (x) => { d.expression = `${x * 10} mm` } }
        }
        const all = () => s.profiles.toArray(), by_area = () => all().sort((p, q) => area(p) - area(q))
        const at = (p) => p.areaProperties().centroid.x, by_x = () => all().sort((p, q) => at(p) - at(q))
        const now = (f) => { if (f.healthState !== 0) return f.errorOrWarningMessage; return f.bodies.toArray().map((b) => b.volume).sort() }
        const made = (...profiles) => extrude(collection(profiles), "10 mm")
    "#;
    let disc = std::f64::consts::PI;
    let (hole, full) = (disc / 4.0, 12.0);
    let rows: [(&str, &str, Vec<Vec<f64>>); 19] = [
        (
            "a plate round a hole, a line across it, the hole off",
            r#"plate(); const c = circle(s, 2, 1.5, 0.5), f = made(by_area().at(-1)), out = [now(f)]
               line(s, point(3, -1, 0), point(3, 4, 0)); by(c, 10); return [...out, now(f)]"#,
            vec![vec![full - hole], vec![full]],
        ),
        (
            "the same, the hole deleted",
            r#"plate(); const c = circle(s, 2, 1.5, 0.5), f = made(by_area().at(-1))
               line(s, point(3, -1, 0), point(3, 4, 0)); c.deleteMe(); return [now(f)]"#,
            vec![vec![full]],
        ),
        (
            "the larger piece of a circle, the line away, another through it",
            r#"circle(s, 0, 0, 1); const l = across(0.2, -2, 2), f = made(by_area().at(-1)), out = [now(f)]
               l.at(5); out.push(now(f)); line(s, point(-2, 0.3, 0), point(2, 0.3, 0)); return [...out, now(f)]"#,
            vec![vec![1.968_11], vec![disc], vec![disc]],
        ),
        (
            "the lens of a plate and a circle on its edge, in and off",
            r#"plate(); const c = circle(s, 4, 1.5, 0.5), f = made(by_x().filter((p) => area(p) < 1)[0]), out = [now(f)]
               by(c, -2); out.push(now(f)); by(c, 8); return [...out, now(f)]"#,
            vec![vec![hole / 2.0], vec![hole], vec![hole]],
        ),
        (
            "the plate without that lens",
            r#"plate(); const c = circle(s, 4, 1.5, 0.5), f = made(by_area().at(-1)), out = [now(f)]
               by(c, -2); out.push(now(f)); by(c, 8); return [...out, now(f)]"#,
            vec![vec![full - hole / 2.0], vec![full - hole], vec![full]],
        ),
        (
            "the part of a circle outside the plate",
            r#"plate(); const c = circle(s, 4.1, 1.5, 0.5), f = made(by_x().at(-1)), out = [now(f)]
               by(c, -2); out.push(now(f)); by(c, 8); return [...out, now(f)]"#,
            vec![vec![0.492_03], vec![hole], vec![hole]],
        ),
        (
            "a plate round a hole that moves over the edge",
            r#"plate(); const c = circle(s, 2, 1.5, 0.5), f = made(by_area().at(-1)); by(c, 2); return [now(f)]"#,
            vec![vec![full - hole / 2.0]],
        ),
        (
            "the disc of that hole, over the edge and off",
            r#"plate(); const c = circle(s, 2, 1.5, 0.5), f = made(by_area()[0]); by(c, 2)
               const out = [now(f)]; by(c, 5); return [...out, now(f)]"#,
            vec![vec![hole], vec![hole]],
        ),
        (
            "one circle without another, that one away",
            r#"circle(s, 0, 0, 1); const b = circle(s, 1, 0, 0.8), f = made(by_x()[0]), out = [now(f)]
               by(b, 5); return [...out, now(f)]"#,
            vec![vec![2.309_83], vec![disc]],
        ),
        (
            "one circle without another, that one in it",
            r#"circle(s, 0, 0, 1); const b = circle(s, 1, 0, 0.8), f = made(by_x()[0]); by(b, -0.9); return [now(f)]"#,
            vec![vec![0.36 * disc]],
        ),
        (
            "two circles that overlap, all of them, moved and apart",
            r#"circle(s, 0, 0, 1); const b = circle(s, 1, 0, 1), f = made(...all()), out = [now(f)]
               by(b, 0.5); out.push(now(f)); by(b, 2); return [...out, now(f)]"#,
            vec![vec![5.054_82], vec![5.829_87], vec![disc, disc]],
        ),
        (
            "two circles apart, moved until they overlap",
            r#"circle(s, 0, 0, 1); const b = circle(s, 4, 0, 1), f = made(...all()), out = [now(f)]
               by(b, -3); return [...out, now(f)]"#,
            vec![vec![disc, disc], vec![5.054_82]],
        ),
        (
            "two of three fields, the line after them moved",
            r#"plate(3, 1); line(s, point(1, 0, 0), point(1, 1, 0)); const l = across(2, 0, 1)
               const f = made(...by_x().slice(0, 2)), out = [now(f)]; l.at(2.5); return [...out, now(f)]"#,
            vec![vec![2.0], vec![2.5]],
        ),
        (
            "a plate and its hole, the hole over the edge and off",
            r#"plate(); const c = circle(s, 2, 1.5, 0.5), f = made(...all()), out = [now(f)]
               by(c, 2); out.push(now(f)); by(c, 5); return [...out, now(f)]"#,
            vec![vec![full], vec![full], vec![full]],
        ),
        (
            "the left leg of a cross, the upright one moved and off",
            r#"plate(4, 1); const r = rect(s, 1.5, -1, 2.5, 2), k = s.geometricConstraints
               for (const l of r.toArray()) Math.abs(l.startSketchPoint.geometry.y - l.endSketchPoint.geometry.y) < 1e-9 ? k.addHorizontal(l) : k.addVertical(l)
               const [a, b] = [r.item(0).startSketchPoint, r.item(0).endSketchPoint].sort((p, q) => p.geometry.x - q.geometry.x)
               s.sketchDimensions.addDistanceDimension(a, b, level, point(2, -3, 0))
               const x = s.sketchDimensions.addDistanceDimension(s.originPoint, a, level, point(1, -2, 0)).parameter
               const f = made(by_x()[0]), out = [now(f)]
               for (const to of ["20 mm", "35 mm", "60 mm"]) { x.expression = to; out.push(now(f)) }
               return out"#,
            vec![vec![1.5], vec![2.0], vec![3.5], vec![4.0]],
        ),
        (
            "both ends of a bar that sticks out of a circle, moved far",
            r#"const c = circle(s, 0, 0, 1); rect(s, -2, -0.1, 2, 0.1)
               const f = made(by_x()[0], by_x().at(-1)), out = [now(f).length]; by(c, 0.9); return [[...out, now(f).length]]"#,
            vec![vec![2.0, 2.0]],
        ),
        (
            "what is over of a plate under two circles, and not the pocket between them",
            r#"plate(); circle(s, 1.4, 0.5, 0.7); circle(s, 2.6, 0.5, 0.7); const f = made(by_area().at(-1)), out = [now(f)]
               return [[Math.abs(out[0][0] - by_area().at(-1).areaProperties().area) < 1e-9 ? 1 : 0]]"#,
            vec![vec![1.0]],
        ),
        (
            "a circle that a line divides, as both of its pieces",
            r#"circle(s, 0, 0, 1); const l = across(0.2, -2, 2), f = made(...all()), out = [now(f), [f.profile.count]]
               l.at(5); return [...out, now(f)]"#,
            vec![vec![disc], vec![2.0], vec![disc]],
        ),
        (
            "a circle that a line divides, as two features",
            r#"circle(s, 0, 0, 1); const l = across(0.2, -2, 2), [p, q] = by_x(), f = made(p), g = made(by_x()[1]); l.at(-0.2)
               return [now(f), now(g)]"#,
            vec![vec![disc - 1.968_11], vec![1.968_11]],
        ),
    ];
    let mut wrong = String::new();
    for (what, script, wanted) in rows {
        let got = built(&open(), &format!("{builders}{script}"));
        let near = got.as_array().is_some_and(|steps| {
            steps.len() == wanted.len()
                && steps.iter().zip(&wanted).all(|(step, wanted)| {
                    let step: Vec<f64> = step.as_array().into_iter().flatten().filter_map(Json::as_f64).collect();
                    step.len() == wanted.len() && step.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-5)
                })
        });
        if !near {
            wrong += &format!("{what}: {got}, wanted {wanted:?}\n");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// A profile that is flush with the edge of the face it is drawn on is cut when that edge moves, and is
/// itself again once the edge is past it. In Fusion too.
#[test]
fn a_profile_on_an_edge_is_cut_with_it() {
    let volumes = built(
        &open(),
        r#"
        const w = design.userParameters.add("w", value("30 mm"), "mm", ""), s = sketch(), r = rect(s, 0, 0, 3, 3).toArray()
        s.geometricConstraints.addCoincident(r[0].startSketchPoint, s.originPoint)
        for (const l of r) Math.abs(l.startSketchPoint.geometry.y - l.endSketchPoint.geometry.y) < 1e-9 ? s.geometricConstraints.addHorizontal(l) : s.geometricConstraints.addVertical(l)
        s.sketchDimensions.addDistanceDimension(r[0].startSketchPoint, r[0].endSketchPoint, F.DimensionOrientations.HorizontalDimensionOrientation, point(1, -1, 0)).parameter.expression = "w"
        const top = sketch(extrude(prof(s), "8 mm").endFaces.item(0)), at = (x, y) => top.modelToSketchSpace(point(x, y, 0.8))
        top.sketchCurves.sketchLines.addTwoPointRectangle(at(2, 1), at(3, 2))
        const f = extrude(smallest(top), "5 mm")
        return [30, 29, 25, 19].map((to) => { w.expression = `${to} mm`; return Math.round(f.bodies.item(0).volume * 1e6) / 1e6 })"#,
    );
    assert_eq!(volumes, json!([0.5, 0.45, 0.25, 0.5]));
}

/// How Fusion numbers names that are taken, asked of 2707.1.38.
#[test]
fn a_taken_name_gets_a_number() {
    let names = built(
        &open(),
        r#"
        const cube = (i) => box(2 * i, 0, 2 * i + 1, 1, "5 mm"), [a, b, c, d, e] = [0, 1, 2, 3, 4].map(cube)
        const call = (thing, name) => { thing.name = name; return thing.name }
        const plane = root.constructionPlanes.createInput(); plane.setByOffset(XY, value("5 mm"))
        const p = root.constructionPlanes.add(plane), s = root.sketches.toArray(), bodies = root.bRepBodies.toArray()
        const out = {
          features: [call(a, "x"), call(b, "x"), call(b, "x"), call(c, "x (5)"), call(d, "x"), call(e, "x (1)"), call(e, "X"), call(e, " x ")],
          sketches: [call(s[0], "x"), call(s[1], "x"), call(s[2], "y"), call(e, "y")],
          planes: [call(p, "x"), call(e, "x")],
          bodies: [call(bodies[0], "x"), call(bodies[1], "x")],
        }
        call(e, "Extrude6"); call(s[4], "Sketch6")
        out.given = [cube(5).name, root.sketches.item(5).name, cube(6).name, root.sketches.item(6).name]
        const part = () => root.occurrences.addNewComponent(adsk.core.Matrix3D.create())
        const one = part(), two = part()
        out.parts = [call(one.component, "lid"), call(two.component, "lid"), two.name]
        const inside = two.component.sketches.add(two.component.xYConstructionPlane)
        out.parts.push(call(inside, "x"), call(two.component, root.name), call(a, "lid"))
        call(bodies[2], "Body8")
        out.own = [cube(7).bodies.item(0).name, cube(8).bodies.item(0).name]
        for (const [i, o] of [one, two].entries()) { const t = o.component.sketches.add(o.component.xYConstructionPlane); rect(t, 0, 0, 1, 1); o.component.features.extrudeFeatures.addSimple(prof(t), value(`${i + 1} cm`), NEW) }
        const joint = () => {
          const top = (o) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), "z", true), null, F.JointKeyPointTypes.CenterKeyPoint)
          const input = root.joints.createInput(top(two), top(one)); input.setAsRigidJointMotion(); return root.joints.add(input)
        }
        const j = joint(), k = joint()
        out.joints = [call(j, "X"), call(j, "x"), call(k, "x"), call(b, "hinge"), call(j, "hinge"), call(k, "hinge"), call(c, "hinge (1)"), call(s[3], "hinge")]
        // These can be there twice, and keep the name when they are given it again.
        call(j, "Rigid 3"); call(p, "Plane2"); call(a, "Extrude12")
        out.twice = [joint(), root.constructionPlanes.add(plane), cube(9)].map((it) => [it.name, call(it, it.name)])
        try { a.name = "" } catch (e) { out.empty = e.code }
        return out"#,
    );
    assert_eq!(names["features"], json!(["x", "x (1)", "x (1)", "x (5)", "x (2)", "x (1) (1)", "X", " x "]));
    assert_eq!(names["sketches"], json!(["x", "x (1)", "y", "y (1)"]));
    assert_eq!(names["planes"], json!(["x", "x (3)"]));
    assert_eq!(names["bodies"], json!(["x", "x (1)"]));
    assert_eq!(names["given"], json!(["Extrude6", "Sketch6 (1)", "Extrude7", "Sketch7"]));
    assert_eq!(names["parts"], json!(["lid", "lid (1)", "lid (1):1", "x", "test (1)", "lid"]));
    assert_eq!(names["own"], json!(["Body8 (1)", "Body9"]));
    let joints = ["X", "x", "x (1)", "hinge", "hinge", "hinge (1)", "hinge (1) (1)", "hinge"];
    assert_eq!(names["joints"], json!(joints));
    assert_eq!(names["twice"], json!([["Rigid 3", "Rigid 3"], ["Plane2", "Plane2"], ["Extrude12", "Extrude12"]]));
    assert_eq!(names["empty"], "TYPE_ERROR");
}

/// A mirror says what is the matter with the feature it repeats, by the name that has.
#[test]
fn nothing_to_repeat_says_why() {
    let says = built(
        &open(),
        r#"
        box(1, 0, 2, 1, "5 mm").name = "Base"
        const boss = box(1.5, 0, 2.5, 1, "9 mm", JOIN), mirrors = root.features.mirrorFeatures; boss.name = "Boss"
        const mirror = (what) => mirrors.add(mirrors.createInput(collection([what]), YZ))
        const m = mirror(boss), out = []
        const say = () => out.push(m.errorOrWarningMessage)
        boss.isSuppressed = true; say(); boss.isSuppressed = false; say()
        const drawing = root.sketches.item(1).timelineObject
        drawing.isSuppressed = true; say(); drawing.isSuppressed = false
        const round = fillet(body().edges.toArray().filter(along("z")).slice(0, 1), "1 mm"); round.name = "Round"
        try { mirror(round) } catch (e) { out.push(e.message) }
        boss.deleteMe(); say()
        return out"#,
    );
    assert_eq!(says[1], "", "{says}");
    let wanted = [
        "'Boss' is suppressed, so there is nothing of it to repeat.",
        "",
        "'Boss' could not be worked out itself, so there is nothing of it to repeat.",
        "'Round' is done to something that is not repeated with it. Repeat 'Boss' too, in the same feature.",
        "A feature it repeats is no longer there.",
    ];
    for (i, wanted) in wanted.into_iter().enumerate() {
        assert!(says[i].as_str().unwrap().ends_with(wanted), "{says}");
    }
}

/// No turn at all is refused, and an angle beyond a full one is kept as it is written.
#[test]
fn a_revolution_needs_an_angle() {
    let says = built(
        &open(),
        r#"
        const s = sketch(XZ); rect(s, 1, 0, 2, 1)
        const turn = (angle) => { const i = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, NEW); i.setAngleExtent(false, value(angle)); return root.features.revolveFeatures.add(i) }
        const f = turn("400 deg"), out = [f.extentDefinition.angle.expression, f.healthState]
        try { turn("0 deg") } catch (e) { out.push(e.code) }
        return out"#,
    );
    assert_eq!(says, json!(["400 deg", 0, "MODEL_ERROR"]));
}

/// What Fusion does not make either, and what only Fusion can.
#[test]
fn a_sweep_says_what_it_cannot_do() {
    let disc =
        "const s = sketch(), disc = prof(facing((s, at) => circle(s, ...at(0, 0), 0.5))), P = (x, y) => point(x, y, 0)";
    let set = |text: &str| format!("return sweep(disc, elbow(), NEW, (input) => {{ {text} }})");
    for (script, code, says) in [
        ("const a = line(s, P(0, 0), P(3, 0)); turning(s, P(3, 0.4), a.endSketchPoint, 1); return sweep(disc, a)".into(), "MODEL_ERROR", "too tight"),
        ("const a = line(s, P(0, 0), P(3, 0)); line(s, a.endSketchPoint, P(1, 0)); return sweep(disc, a)".into(), "MODEL_ERROR", "folds back"),
        ("const a = line(s, P(0, 0), P(3, 0)); turning(s, P(3.5, 2), a.endSketchPoint, 1); return sweep(disc, a)".into(), "NEEDS_FUSION", "corner between an arc"),
        ("const a = line(s, P(0, 0), P(3, 0)); line(s, a.endSketchPoint, P(6, 0.05)); return sweep(disc, a)".into(), "NEEDS_FUSION", "corner of less than 1 degree"),
        ("return sweep(disc, line(s, P(0, 0), P(3, 1)))".into(), "NEEDS_FUSION", "not perpendicular"),
        ("return root.features.createPath(collection([line(s, P(0, 0), P(3, 0)), line(s, P(4, 0), P(5, 0))]), false)".into(), "MODEL_ERROR", "not connected"),
        ("return sweep(disc, turning(s, P(1, 5), P(1, 0), 1))".into(), "NEEDS_FUSION", "begins past a profile"),
        (set("input.distanceOne = value(\"0\")"), "MODEL_ERROR", "above 0 and at most 1"),
        (set("input.twistAngle = value(\"10 deg\")"), "NEEDS_FUSION", "twist"),
        (set("input.taperAngle = value(\"10 deg\")"), "NEEDS_FUSION", "taper"),
        (set("input.orientation = F.SweepOrientationTypes.ParallelOrientationType"), "NEEDS_FUSION", "parallel orientation"),
        (set("input.guideRail = input.path"), "NEEDS_FUSION", "guide rail"),
        (set("input.guideSurfaces = [disc]"), "NEEDS_FUSION", "guide surface"),
        // The edge where two rods as wide cross is an ellipse.
        (
            "rod(20, 0, 1, \"60 mm\"); const t = sketch(YZ), m = t.modelToSketchSpace(point(0, 0, 3)); circle(t, m.x, m.y, 1); extrude(prof(t), \"300 mm\", JOIN)
             return root.features.createPath(body().edges.toArray().find((e) => ![0, 1, 2].includes(e.geometry.curveType)), false)".into(),
            "NEEDS_FUSION",
            "not a line or an arc",
        ),
    ] {
        refused(&format!("{disc}\n{script}"), code, says);
    }
}

/// A chain is all that follows on a curve, and one curve is only that.
#[test]
fn a_path_is_what_it_was_made_of() {
    let seen = built(
        &open(),
        r#"
        const first = elbow(), paths = [true, false].map((chain) => root.features.createPath(first, chain))
        const last = first.parentSketch.sketchCurves.sketchLines.item(1), lone = root.features.createPath(last, true)
        const plate = box(20, 0, 24, 3, "10 mm")
        fillet(body().edges.toArray().filter(along("z")), "5 mm")
        const rim = root.features.createPath(body().edges.toArray().find((e) => isLine(e) && e.pointOnEdge.z > 0.9), true)
        const disc = prof(facing((s, at) => circle(s, ...at(0, 0), 0.5)))
        const pipe = sweep(disc, first), kept = pipe.path
        const whole = [pipe.startFaces.count, pipe.endFaces.count, pipe.sideFaces.count, pipe.distanceOne.value]
        pipe.distanceOne.expression = "0.5"
        return [
          paths.map((p) => p.count), lone.toArray().map((e) => e.entity.equals(last)), [rim.count, rim.isClosed, paths[0].isClosed],
          kept.toArray().map((e) => e.entity.objectType), whole, pipe.bodies.item(0).volume / (Math.PI / 4 * (6 + Math.PI)),
        ]"#,
    );
    assert_eq!(seen[0], json!([3, 1]));
    assert_eq!(seen[1], json!([false, false, true]));
    assert_eq!(seen[2], json!([8, true, false]));
    assert_eq!(seen[3], json!(["adsk::fusion::SketchLine", "adsk::fusion::SketchArc", "adsk::fusion::SketchLine"]));
    assert_eq!(seen[4], json!([1, 1, 3, 1]));
    assert!((seen[5].as_f64().unwrap() - 0.5).abs() < 1e-9, "{seen}");
}

/// Curves follow on each other where they share a point, until more than one goes on. A collection is
/// taken as it is, whatever is asked for.
#[test]
fn a_chain_stops_where_it_branches() {
    let counts = built(
        &open(),
        r#"
        const P = (x, y) => point(x, y, 0), long = (curve) => root.features.createPath(curve, true).count
        const s = sketch(), a = line(s, P(0, 0), P(3, 0)), b = line(s, a.endSketchPoint, P(3, 3)); line(s, b.endSketchPoint, P(5, 3))
        const out = [long(a)]
        line(s, a.endSketchPoint, P(5, 0)); out.push(long(a), long(b))
        // In the same place, but not the same point.
        const t = sketch(), c = line(t, P(0, 0), P(3, 0)), d = line(t, P(3, 0), P(3, 3))
        t.geometricConstraints.addCoincident(d.startSketchPoint, c.endSketchPoint)
        const given = [undefined, true, false].map((chain) => root.features.createPath(collection([a, b]), chain).count)
        given.push(root.features.createPath(collection([a]), true).count)
        // A loop with a tail, and with another loop, at one corner.
        const u = sketch(), sides = rect(u, 0, 0, 4, 3).toArray(), corner = sides[0].endSketchPoint, at = corner.geometry
        const both = (curve) => { const p = root.features.createPath(curve, true); return [p.count, p.isClosed] }
        const tail = line(u, corner, P(at.x + 2, at.y + 2)), loops = [sides.map(both), both(tail)]
        const next = line(u, tail.endSketchPoint, P(at.x + 3, at.y + 1)); line(u, next.endSketchPoint, corner); loops.push(both(sides[2]), both(next))
        // Construction lines count as well.
        const w = sketch(), e = line(w, P(0, 0), P(3, 0)), f = line(w, e.endSketchPoint, P(3, 3)); f.isConstruction = true
        return [[...out, long(c), long(e)], given, loops]"#,
    );
    let four = json!([4, true]);
    assert_eq!(counts, json!([[3, 1, 2, 1, 2], [2, 2, 2, 1], [[four, four, four, four], [1, false], four, [3, true]]]));
}

/// Fusion uses up six numbers for a sweep, and not all of them have a parameter.
#[test]
fn a_sweep_has_the_parameters_fusion_gives_it() {
    let told = built(
        &open(),
        r#"
        const go = (r, from) => sweep(prof(facing((s, at) => circle(s, ...at(0, 0), r))), line(sketch(), point(from, 0, 0), point(9, 0, 0)))
        const all = () => design.allParameters.toArray().map((p) => `${p.name} ${p.role} ${p.expression}`)
        const f = go(0.5, 0), g = go(0.6, -1), out = [all(), f.distanceTwo, g.twistAngle.name]
        g.taperAngle.expression = "5 deg"; out.push(g.errorOrWarningMessage)
        // At the end of the path, where another distance is ignored whatever it is.
        const h = sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.7))), line(sketch(), point(-9, 0, 0), point(0, 0, 0)), NEW, (i) => { i.distanceOne = value("0.5"); i.distanceTwo = value("7") })
        return [...out, all().slice(7), h.distanceTwo, h.bodies.item(0).boundingBox.minPoint.x]"#,
    );
    let wanted = [
        "d1 AlongDistance 1",
        "d5 TwistAngle 0 deg",
        "d6 TaperAngle 0 deg",
        "d7 AlongDistance 1",
        "d8 AgainstDistance 1",
        "d11 TwistAngle 0 deg",
        "d12 TaperAngle 0 deg",
    ];
    assert_eq!(told[0], json!(wanted));
    assert_eq!((&told[1], &told[2]), (&Json::Null, &json!("d11")));
    assert!(told[3].as_str().unwrap().contains("a taper"), "{told}");
    assert_eq!(told[4], json!(["d14 AgainstDistance 0.5", "d17 TwistAngle 0 deg", "d18 TaperAngle 0 deg"]));
    assert_eq!(told[5], Json::Null);
    assert!((told[6].as_f64().unwrap() + 4.5).abs() < 1e-6, "{told}");
}

/// The edges of a mirrored sweep run as those of the first do in the mirror, those of its hole too. The
/// sums are what Fusion gave for this script.
#[test]
fn a_mirrored_sweep_runs_as_in_a_mirror() {
    let sums = built(
        &open(),
        r#"
        const s = facing((s, at) => { circle(s, ...at(1, 0), 0.4); circle(s, ...at(1, 0), 0.3) })
        const pipe = sweep(s.profiles.toArray().find((p) => p.profileLoops.count === 2), elbow(0, 1))
        const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([pipe]), XZ))
        const round = (r) => (b) => b.edges.toArray().filter((e) => Math.abs(e.geometry.radius - r) < 1e-9 && e.faces.toArray().some(isPlane))
        const run = (edges) => ["x", "y"].map((k) => Math.round(edges.reduce((sum, e) => sum + e.geometry.normal[k], 0)))
        return root.bRepBodies.toArray().map((b) => [run(round(0.4)(b)), run(round(0.3)(b))])"#,
    );
    assert_eq!(sums, json!([[[1, 1], [1, -1]], [[-1, 1], [-1, -1]]]));
}

/// The round edges of a mirrored feature run as those of the first do in the mirror. The first pin over YZ and
/// the ring over XY are as Fusion 2707.1.38 has them.
#[test]
fn mirrored_edges_run_as_in_a_mirror() {
    let said = built(
        &open(),
        r#"
        const leaning = (r, d, deg) => { const s = sketch(); circle(s, 3, 2, r); const i = root.features.extrudeFeatures.createInput(prof(s), NEW)
          i.setOneSideExtent(F.DistanceExtentDefinition.create(value(d)), F.ExtentDirections.PositiveExtentDirection, value(deg)); return root.features.extrudeFeatures.add(i) }
        const turned = (deg) => { const s = sketch(XZ), a = s.modelToSketchSpace(point(3, 0, 5)), b = s.modelToSketchSpace(point(4, 0, 6)); rect(s, a.x, a.y, b.x, b.y)
          const i = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, NEW); i.setAngleExtent(false, value(deg)); return root.features.revolveFeatures.add(i) }
        const makes = { pin: () => rod(3, 2, 0.5, "5 mm"), down: () => rod(3, 2, 0.5, "-5 mm"), leaning: () => leaning(0.5, "5 mm", "10 deg"), part: () => turned("90 deg"), ring: () => turned("360 deg") }
        const out = {}, near = (v) => v.map((x) => Math.round(x * 1e6) / 1e6 + 0)
        for (const [name, make] of Object.entries(makes)) for (const [axis, plane] of [YZ, XZ, XY].entries()) {
          const one = make(), m = mirrors(one, plane), [a, b] = [one, m].map((f) => turns(f.bodies.item(0)))
          out[`${name} ${axis}`] = [near(a.map((v, i) => i === axis ? v : -v)), near(b), near(a)]
          m.deleteMe(); one.deleteMe()
        }
        function mirrors(f, plane) { const list = root.features.mirrorFeatures; return list.add(list.createInput(collection([f]), plane)) }
        return out"#,
    );
    let said = said.as_object().unwrap();
    assert_eq!(said.len(), 15);
    for (what, ways) in said {
        assert_eq!(ways[0], ways[1], "{what}");
    }
    let round = (std::f64::consts::TAU * 1e6).round() / 1e6;
    assert_eq!(said["pin 0"][1], json!([0, 0, -round]));
    assert_eq!(said["part 2"][1], json!([0, 0, 21.991149]));
}

/// The edges a sweep went along can be gone, by itself or by what came after it. Its path stays what
/// it was, until the sweep has none to go along.
#[test]
fn the_path_of_a_sweep_outlives_its_edges() {
    let plate = r#"
        box(-3, 0, 3, 4, "10 mm"); const plate = root.features.extrudeFeatures.item(0)
        fillet(body().edges.toArray().filter(along("z")), "10 mm")
        const edge = body().edges.toArray().find((e) => isLine(e) && e.pointOnEdge.z > 0.9 && Math.abs(e.pointOnEdge.y) < 1e-6)
        const rim = root.features.createPath(edge, true), tube = prof(facing((s, at) => circle(s, ...at(0, 1), 0.2)))
        const go = (operation) => { const list = root.features.sweepFeatures; return list.add(list.createInput(tube, rim, operation)) }
        const told = (path) => [path.isClosed, path.count]
    "#;
    let cut = built(&open(), &format!("{plate} const before = told(rim), f = go(CUT); return [before, told(f.path)]"));
    assert_eq!(cut, json!([[true, 8], [true, 8]]));
    let later = built(
        &open(),
        &format!(
            r#"{plate} const f = go(NEW), before = told(f.path), edges = body().edges.count
            fillet([edge], "1 mm"); return [before, told(f.path), body().edges.count > edges]"#
        ),
    );
    assert_eq!(later, json!([[true, 8], [true, 8], true]));
    refused(&format!("{plate} const f = go(NEW); plate.isSuppressed = true; return f.path"), "LOST_REFERENCE", "edge");
}

/// Round a closed path one of the distances can be 0. Volumes as Fusion has them.
#[test]
fn a_sweep_goes_round_a_closed_path_either_way() {
    let volumes = built(
        &open(),
        r#"
        const go = (one, two) => {
          const s = sketch(); const a = rect(s, -5, 0, 5, 10).toArray().find((l) => Math.abs(l.startSketchPoint.geometry.y) + Math.abs(l.endSketchPoint.geometry.y) < 1e-9)
          const f = sweep(prof(facing((s, at) => circle(s, ...at(0, 0), 0.3))), a, NEW, (i) => { i.distanceOne = value(one); i.distanceTwo = value(two) })
          return [f.bodies.item(0).volume, f.bodies.item(0).boundingBox.maxPoint.x > 1]
        }
        let says; try { go("0", "0") } catch (e) { says = e.message }
        return [go("0", "1"), go("1", "0"), go("0", "0.3"), go("0.3", "0"), says]"#,
    );
    let area = std::f64::consts::PI * 0.09;
    for (i, long, right) in [(0, 40.0, true), (1, 40.0, true), (2, 12.0, false), (3, 12.0, true)] {
        assert!((volumes[i][0].as_f64().unwrap() - area * long).abs() < 1e-6, "{volumes}");
        assert_eq!(volumes[i][1], right, "{volumes}");
    }
    assert!(volumes[4].as_str().unwrap().contains("not both 0"), "{volumes}");
}

/// Fusion goes the way the first curve of a closed path runs, which is not known of every edge.
#[test]
fn a_path_whose_way_is_not_known_is_refused() {
    let rim = |one: &str| {
        format!(
            r#"box(-3, 0, 3, 4, "10 mm"); fillet(body().edges.toArray().filter(along("z")), "10 mm")
            const edge = body().edges.toArray().find((e) => !isLine(e) && e.pointOnEdge.z > 0.9)
            return sweep(prof(facing((s, at) => circle(s, ...at(0, 1), 0.2))), edge, NEW, (i) => {{ i.distanceOne = value("{one}") }}).bodies.item(0).faces.count"#
        )
    };
    assert_eq!(built(&open(), &rim("1")), json!(8));
    refused(&rim("0.2"), "NEEDS_FUSION", "goes round this path");

    // One that comes to that later needs the fifth format, as an older Mahito would make it.
    let host = open();
    let part = r#"design.userParameters.add("part", value("1"), "", "");"#;
    built(
        &host,
        &format!("{part}{}", rim("part").replace("value(\"part\")", "value(\"part\"); i.distanceTwo = value(\"0\")")),
    );
    let format = || serde_json::from_str::<Json>(&host.model().doc.to_json()).unwrap()["mahito"].clone();
    assert_eq!(format(), 1);
    let sweep = "root.features.sweepFeatures.item(0)";
    run(&host, r#"design.userParameters.itemByName("part").expression = "0.2""#);
    assert_eq!((host.model().first_issue().map(|why| why.code), format()), (Some("NEEDS_FUSION"), json!(5)));
    run(&host, &format!("{sweep}.isSuppressed = true"));
    assert_eq!((host.model().first_issue().is_none(), format()), (true, json!(5)));
    run(&host, "root.features.filletFeatures.item(0).isSuppressed = true");
    assert_eq!(format(), 5);
    run(&host, r#"design.userParameters.itemByName("part").expression = "1""#);
    assert_eq!(format(), 1);
}

/// As Fusion does, where the whole path is none the worse for it.
#[test]
fn a_part_of_a_closed_path_cannot_set_off_along_its_profile() {
    let corner = |y: f64, one: &str, two: &str| {
        format!(
            r#"const s = sketch(), P = [[0, 0], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))), sides = P.map((p, i) => line(s, p, P[(i + 1) % 4]))
            const list = root.features.sweepFeatures, i = list.createInput(prof(facing((s, at) => circle(s, ...at({y}, 0), 0.15))), root.features.createPath(collection(sides), false), NEW)
            i.distanceOne = value("{one}"); i.distanceTwo = value("{two}"); return list.add(i).bodies.item(0).boundingBox.maxPoint.x"#
        )
    };
    for (y, one, two, x) in [(4.0, "0", "0.2", 4.0), (0.0, "0.2", "0", 4.0), (4.0, "1", "0", 6.15)] {
        assert!((built(&open(), &corner(y, one, two)).as_f64().unwrap() - x).abs() < 1e-9, "{y} {one} {two}");
    }
    for (y, one, two) in [(4.0, "0.2", "0"), (0.0, "0", "0.2"), (4.0, "0.1", "0.1")] {
        refused(&corner(y, one, two), "MODEL_ERROR", "set off along the plane");
    }
}

#[test]
fn a_path_of_curves_that_are_not_in_its_order_is_refused() {
    let order = "const sides = rect(sketch(), 0, 0, 4, 3).toArray(); return root.features.createPath(collection([sides[0], sides[2], sides[1]]), false)";
    refused(order, "MODEL_ERROR", "not in its order");
}

/// The profile counts from its middle, here to the start of the path and to its last side, which lies
/// in the plane of the profile. Fusion changes over at the same place.
#[test]
fn a_side_in_the_plane_of_the_profile_has_to_be_farther_than_the_start() {
    let circle = |y: f64| {
        format!(
            r#"const s = root.sketches.add(root.xZConstructionPlane), at = (x, z) => s.modelToSketchSpace(point(x, 0, z))
            const a = line(s, at(0, 0), at(5, 0)); let l = a
            for (const [x, z] of [[5, 3], [0, 3], [0, 1]]) l = line(s, l.endSketchPoint, at(x, z))
            return sweep(prof(facing((s, at) => circle(s, ...at(0, {y}), 0.2))), a).bodies.item(0).volume"#
        )
    };
    let volume = built(&open(), &circle(0.49)).as_f64().unwrap();
    assert!((volume - 1.515504).abs() < 1e-6, "{volume}");
    refused(&circle(0.51), "NEEDS_FUSION", "perpendicular");
}

/// The numbers Fusion 2707.1.38 gives the dimensions of a countersunk hole.
#[test]
fn a_countersink_counts_its_diameter_before_its_angle() {
    let said = built(
        &open(),
        r#"
        box(0, 0, 4, 4, "20 mm"); const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
        const input = holes.createCountersinkInput(value("8.5 mm"), value("16 mm"), value("90 deg"))
        input.setPositionBySketchPoint(s.originPoint); input.setDistanceExtent(value("16 mm")); holes.add(input)
        return design.allParameters.toArray().filter((p) => p.createdBy.name === "Hole1").map((p) => p.role)"#,
    );
    assert_eq!(said, json!(["HoleDepth", "HoleDiameter", "TipAngle", "CSDiameter", "CSAngle"]));
}

/// What a script can ask of threads and change on them.
#[test]
fn threads_are_read_and_changed() {
    let host = open();
    let said = built(
        &host,
        r#"
        const near = (v) => Number(v.toFixed(4)), wide = (faces) => near(faces.item(0).geometry.radius * 20)
        const shaft = rod(0, 0, 0.5, "30 mm"), on = shaft.sideFaces.item(0), { threadFeatures: threads, holeFeatures: holes } = root.features
        const query = F.ThreadDataQuery.create(), type = query.defaultMetricThreadType, out = { wide: [] }
        out.lists = [query.allThreadTypes, query.allDesignations(type, "10.0"), query.allClasses(false, type, "M10x1.5"), query.allClasses(true, type, "M10x1.5"), query.allSizes("Whitworth")]
        const t = thread(on, threads.createThreadInfo(false, type, "M10x1.5", "6g")), look = () => out.wide.push(wide(t.faces))
        look(); out.whole = [t.name, t.isFullLength, t.threadLength, t.threadOffset, t.threadLocation, t.isModeled, t.hole, t.timelineObject.index]
        const { threadInfo: info } = t
        out.info = [info.threadSize, info.threadAngle, near(info.threadPitch), near(info.majorDiameter), near(info.minorDiameter), info.isInternal]
        info.threadDesignation = "M10x1"; look()
        info.redefine(false, false, "ANSI Unified Screw Threads", "3/8-16 UNC", "2A", false); look()
        out.left = [t.isRightHanded, t.threadInfo.threadDesignation]
        t.isSuppressed = true; out.wide.push(wide(shaft.sideFaces)); out.off = ma.threads()[0].suppressed; t.isSuppressed = false; look()

        const s = sketch(flat(body(), "z", true)), input = holes.createSimpleInput(value("4.2 mm"))
        input.setPositionBySketchPoint(s.originPoint); input.setDistanceExtent(value("12 mm")); input.setToTappedHole(screw("M5x0.8", "6H", true)); input.setLengthAndOffset(value("8 mm"), value("1 mm"))
        const hole = holes.add(input), own = hole.thread
        out.hole = [own.name, own.hole.equals(hole), own.timelineObject, own.threadLocation, threads.count, threads.item(1).equals(own), root.features.count, hole.holeTapType, hole.holeDiameter.expression, wide(own.faces)]
        out.roles = ["threadOffset", "threadLength"].map((name) => own[name].role)
        own.threadLength.expression = "13 mm"
        out.long = hole.errorOrWarningMessage
        hole.isSuppressed = true; out.offs = ma.threads().map((it) => it.suppressed ?? false); hole.isSuppressed = false
        own.threadLength.expression = "11 mm"
        try { own.name = "x" } catch (e) { out.named = e.message }
        return { ...out, last: hole.errorOrWarningMessage, inspected: ma.inspect("threads").threads.items }"#,
    );
    let ten = ["M10x1.5", "M10x1.25", "M10x1", "M10x0.75"];
    let types = ["ISO Metric profile", "ANSI Unified Screw Threads"];
    assert_eq!(said["lists"], json!([types, ten, ["4g6g", "6g"], ["6H"], []]));
    assert_eq!(said["wide"], json!([9.85, 9.884, 9.3726, 10, 9.3726]));
    assert_eq!(said["whole"], json!(["Thread1", true, null, null, 0, false, null, 2]));
    assert_eq!(said["info"], json!(["10.0", 60, 0.15, 0.985, 0.8141, false]));
    assert_eq!((&said["off"], &said["offs"]), (&json!(true), &json!([false, true])));
    assert_eq!(said["left"], json!([false, "3/8-16 UNC"]));
    assert_eq!(said["hole"], json!(["Hole1-Thread2", true, null, 1, 2, true, 3, 2, "4.2 mm", 4.234]));
    assert_eq!(said["roles"], json!(["ThreadOffset", "ThreadDepth"]));
    let long = "The thread ends at 14 mm, and what it is on at 12 mm. Make it shorter, or as long as the cylinder: \
                `isFullLength = true`.";
    assert_eq!((&said["long"], &said["last"]), (&json!(long), &json!("")));
    assert_eq!(said["named"], "The thread of a tapped hole goes by its hole: name, suppress or delete that.");
    let (thread, hole) = (&said["inspected"][0], &said["inspected"][1]);
    assert_eq!((&thread["designation"], &thread["hand"]), (&json!("3/8-16 UNC"), &json!("left")));
    assert_eq!((&hole["hole"], &hole["length"], &hole["offset"]), (&json!("Hole1"), &json!(1.1), &json!(0.1)));
}

/// A mirror turns the axis of a rod over, and leaves the ends of a thread where they are, as in Fusion.
#[test]
fn a_thread_on_a_mirrored_rod_begins_at_the_same_end() {
    let script = r#"
        const list = root.features.mirrorFeatures, over = (b, ...planes) => planes.reduce((b, plane) => list.add(list.createInput(collection([b]), plane)).bodies.item(0), b)
        const shafts = [["20 mm"], ["-20 mm"], ["20 mm", YZ], ["-20 mm", YZ], ["20 mm", XY], ["20 mm", YZ, XZ]].map(([long, ...planes], n) => over(rod(5, 10 * n + 5, 0.5, long).bodies.item(0), ...planes))
        const walls = shafts.map((b) => barrel(b, 0.5)), ways = walls.map((wall) => wall.geometry.axis.z)
        const begins = [false, true].map((low) => { const made = walls.map((wall) => thread(wall, screw("M10x1.5", "6g", false), "5 mm", "0 mm", low)); const said = ma.threads().map((t) => t.from[2]); made.forEach((t) => t.deleteMe()); return said })
        return [ways, ...begins]"#;
    let high = [1, -1, 1, -1, -1, 1];
    assert_eq!(built(&open(), script), json!([[1, -1, -1, 1, 1, 1], high, high.map(|z| -z)]));
}

/// In Fusion the input of a thread feature says which way it turns, whatever its ThreadInfo says. A hole has
/// only the info.
#[test]
fn a_thread_turns_the_way_its_input_says() {
    let said = built(
        &open(),
        r#"
        const { threadFeatures: threads, holeFeatures: holes } = root.features, info = screw("M10x1.5", "6g", false, false)
        const made = (x, set) => {
          const input = threads.createInput(rod(x, 0, 0.5, "30 mm").sideFaces.item(0), info), first = input.isRightHanded
          set(input); const t = threads.add(input); return [first, t.isRightHanded, t.threadInfo.isRightHanded]
        }
        const out = [made(0, () => {}), made(3, (input) => { input.isRightHanded = false })]
        const s = sketch(flat(body(), "z", true)), input = holes.createSimpleInput(value("4.2 mm"))
        input.setPositionBySketchPoint(s.originPoint); input.setDistanceExtent(value("12 mm"))
        try { input.setLengthAndOffset(value("8 mm"), value("0 mm")) } catch (e) { out.push([e.code, e.message]) }
        input.setToTappedHole(screw("M5x0.8", "6H", true, false))
        return [...out, holes.add(input).thread.isRightHanded]"#,
    );
    let plain = ["MODEL_ERROR", "The hole has no thread that could have a length."];
    assert_eq!(said, json!([[true, true, true], [true, false, false], plain, false]));
}

/// The first Mahitos read a tapped hole as a plain one and lose where a sketch lies on a face, so they have to
/// refuse the document. They refuse a thread feature by themselves.
#[test]
fn a_document_needs_the_format_of_what_is_in_it() {
    let host = open();
    let format = || {
        let text = host.model().doc.to_json();
        assert!(Document::from_json(&text).is_ok());
        serde_json::from_str::<Json>(&text).unwrap()["mahito"].clone()
    };
    built(
        &host,
        r#"const post = rod(0, 0, 0.5, "30 mm"); thread(post.sideFaces.item(0), screw("M10x1.5", "6g", false))"#,
    );
    assert_eq!(format(), 1);
    let hole = r#"
        const planes = root.constructionPlanes, top = planes.createInput(); top.setByOffset(root.xYConstructionPlane, value("30 mm"))
        const s = sketch(planes.add(top)), input = root.features.holeFeatures.createSimpleInput(value("4.2 mm"))
        input.setPositionBySketchPoint(s.originPoint); input.setDistanceExtent(value("12 mm")); input.setToTappedHole(screw("M5x0.8", "6H", true))
        root.features.holeFeatures.add(input)"#;
    built(&host, hole);
    // Its list of bodies needs the third. The first documents with a tapped hole have none.
    assert_eq!(format(), 3);
    let mut doc = host.model().doc;
    let hole = doc.timeline.iter_mut().find_map(|f| f.what.participants_mut()).unwrap();
    *hole = None;
    assert!(doc.to_json().starts_with("{\n  \"mahito\": 2,"));
    built(&host, "root.features.holeFeatures.item(0).deleteMe()");
    assert_eq!(format(), 1);
    built(&host, r#"sketch(flat(body(), "z", true))"#);
    assert_eq!(format(), 5);
}

/// As Fusion 2707.1.38 measured them: the axes of a sketch are settled when it is made. A face that turns
/// takes the sketch along to its middle, and it does not go back when the face does.
#[test]
fn a_sketch_on_a_face_goes_along_with_it() {
    let host = open();
    built(
        &host,
        r#"
        const lean = (d, taper) => { design.userParameters.add(d, value("20 mm"), "mm", ""); design.userParameters.add(taper, value("0 deg"), "deg", "") }
        lean("high", "taper")
        const drawn = (points) => { const s = sketch(), first = line(s, point(...points[0]), point(...points[1])); let last = first
          for (const p of points.slice(2)) last = line(s, last.endSketchPoint, point(...p))
          line(s, last.endSketchPoint, first.startSketchPoint); return prof(s) }
        const made = (points, taper) => { const input = root.features.extrudeFeatures.createInput(drawn(points), NEW)
          input.setOneSideExtent(F.DistanceExtentDefinition.create(value(taper ? "20 mm" : "high")), F.ExtentDirections.PositiveExtentDirection, value(taper ? "taper" : "0 deg"))
          return root.features.extrudeFeatures.add(input).bodies.item(0) }
        const on = (b, x, y, z) => root.sketches.addWithoutEdges(b.faces.toArray().find((f) => f.centroid.distanceTo(point(x, y, z)) < 1e-6))
        on(made([[1, 1, 0], [5, 2, 0], [2, 4, 0]], true), 3, 1.5, 1).name = "slope"
        on(made([[10, 0, 0], [14, 0, 0], [14, 3, 0], [10, 3, 0]], false), 12, 0, 1).name = "side""#,
    );
    let seen = |host: &Arc<Headless>, change: &str| {
        run(host, &format!("{change}; const r = (p) => [p.x, p.y, p.z].map((v) => Math.round(v * 1e6) / 1e6 + 0)
            return ['slope', 'side'].map((n) => {{ const s = root.sketches.itemByName(n); return [r(s.xDirection), r(s.yDirection), r(s.origin)] }})"))
    };
    let set = |name: &str, to: &str| format!("design.userParameters.itemByName('{name}').expression = '{to}'");
    let (along, side) = (json!([0.970143, 0.242536, 0]), json!([[1, 0, 0], [0, 0, 1], [0, 0, 0]]));
    let slope = |seen: &Json, origin: Json| {
        assert_eq!((&seen[0][0], &seen[0][2]), (&along, &origin));
        assert_eq!(seen[1], side);
    };
    slope(&seen(&host, ""), json!([-0.176471, 0.705882, 0]));
    slope(&seen(&host, &set("taper", "15 deg")), json!([3.179073, 1.268573, 1]));
    // Read back from its text it is where it was left.
    let text = host.model().doc.to_json();
    let host = Arc::new(Headless::new(Model::new(Document::from_json(&text).unwrap()).unwrap(), false));
    slope(&seen(&host, ""), json!([3.179073, 1.268573, 1]));
    slope(&seen(&host, &set("taper", "0 deg")), json!([3, 1.5, 1]));
    // A new sketch on this side would have its x the other way now.
    slope(&seen(&host, &set("high", "-20 mm")), json!([3, 1.5, 1]));
}

/// Which way round Fusion lays it then depends on the turns it made on the way there, which a document cannot
/// tell. The side of a copy here, that turns by the angle of its pattern. An upright one keeps the y of its sketch,
/// and then it is known.
#[test]
fn a_sketch_whose_face_turns_nearly_right_over_is_refused() {
    for (taper, y) in [("5 deg", json!(0.996195)), ("0 deg", json!(1))] {
        let host = open();
        built(
        &host,
        &r#"
        design.userParameters.add("turn", value("10 deg"), "deg", "")
        const s = sketch(); rect(s, 5, 0, 6, 1); const input = root.features.extrudeFeatures.createInput(prof(s), NEW), list = root.features.circularPatternFeatures
        input.setOneSideExtent(F.DistanceExtentDefinition.create(value("10 mm")), F.ExtentDirections.PositiveExtentDirection, value("TAPER"))
        const copies = list.createInput(collection([root.features.extrudeFeatures.add(input).bodies.item(0)]), root.zConstructionAxis)
        copies.quantity = value("2"); copies.totalAngle = value("turn"); list.add(copies)
        root.sketches.addWithoutEdges(root.bRepBodies.item(1).faces.toArray().find((f) => isPlane(f) && f.geometry.normal.x > 0.9))"#.replace("TAPER", taper),
    );
        let turned = |to: &str| {
            let script = "const s = root.sketches.item(1); return [s.xDirection.z, s.yDirection.z].map((v) => Math.round(v * 1e6) / 1e6 + 0)";
            let set = format!(
                "design.userParameters.itemByName('turn').expression = '{to}'; const [issue] = ma.issues(); if (issue) return issue.message; {script}"
            );
            run(&host, &set)
        };
        let known = json!([0, y]);
        assert_eq!(turned("160 deg"), known);
        let refused =
            json!("A sketch on a face that has turned nearly right over is not something Mahito's own kernel can do.");
        assert_eq!(turned("-30 deg"), if taper == "5 deg" { refused } else { known.clone() }, "{taper}");
        assert_eq!(turned("60 deg"), known);
    }
}

/// Edges of a partial revolve run the other way when it turns to the other side. Lines that were projected from them
/// one by one still have each end where it was on the body, for what is drawn from there, and still close.
#[test]
fn a_line_on_an_edge_that_turns_round_keeps_its_ends() {
    let host = open();
    built(
        &host,
        r#"const s = sketch(), a = turning(s, point(3, 0, 0), point(3.5, 0, 0), Math.PI); line(s, a.endSketchPoint, a.startSketchPoint); rect(s, 2, 2, 3, 3)
        for (const p of s.profiles.toArray()) {
          const input = root.features.revolveFeatures.createInput(p, root.yConstructionAxis, NEW); input.setAngleExtent(false, value("130 deg"))
          for (const f of root.features.revolveFeatures.add(input).bodies.item(0).faces.toArray().filter(isPlane)) {
            const on = root.sketches.addWithoutEdges(f); f.edges.toArray().forEach((e) => on.project(e)); extrude(prof(on), "2 mm")
            // Two arcs of the first ring lie between the same two faces, and are taken for each other.
            on.name = (root.features.revolveFeatures.count === 1 && f.edges.count === 4 ? "closed" : "kept") + root.sketches.count
          }
        }"#,
    );
    // How far each end is from the axis, how high, and whether it is at the start of the revolve.
    let turned_to = |to: &str| {
        run(
            &host,
            &format!(
                "for (const f of root.features.revolveFeatures.toArray()) f.extentDefinition.angle.expression = '{to}'
                const r = (v) => Math.round(v * 1e6) / 1e6 + 0, at = (p) => {{ const {{ x, y, z }} = p.worldGeometry; return [r(Math.hypot(x, z)), r(y), r(z) === 0 && x > 0] }}
                const lines = root.sketches.toArray().filter((s) => s.name.startsWith('kept')).flatMap((s) => s.sketchCurves.sketchLines.toArray())
                return [ma.issues().map((i) => i.name), lines.map((l) => [at(l.startSketchPoint), at(l.endSketchPoint)]), root.bRepBodies.toArray().map((b) => r(b.volume))]"
            ),
        )
    };
    let first = turned_to("130 deg");
    assert_eq!((&first[0], first[2].as_array().unwrap().len()), (&json!([]), 9));
    for to in ["-130 deg", "130 deg", "20 deg", "-20 deg"] {
        let now = turned_to(to);
        assert_eq!((&now[0], &now[1]), (&first[0], &first[1]), "{to}");
    }
}

/// How the lines of all sketches that came with a face run, as measured in Fusion: with the face on their left, seen
/// from outside. `sides` counts those that do and those that do not, and `ends` has the ends of the lines
/// that came with something, and where any other begins.
const AROUND: &str = r#"
const r = (v) => Math.round(v * 1e6) / 1e6 + 0, at = (p) => [p.x, p.y, p.z].map(r), sides = [0, 0], ends = {}
for (const s of root.sketches.toArray()) for (const l of s.sketchCurves.sketchLines.toArray()) {
  const [a, b] = [l.startSketchPoint.worldGeometry, l.endSketchPoint.worldGeometry], f = l.referencedEntity;
  (ends[s.name] ??= []).push(f ? [at(a), at(b)] : [at(a)])
  if (f?.objectType !== "adsk::fusion::BRepFace") continue
  const n = f.evaluator.getNormalAtPoint(f.pointOnFace)[1], left = n.crossProduct(a.vectorTo(b)), inside = (v) => v > 0.9 && v < 2.1
  // The two faces with a hole have it from 1 to 2 cm each way.
  const hole = f.loops.count === 2 && [a.x, a.y, b.x, b.y].every(inside), middle = hole ? point(1.5, 1.5, a.z) : f.centroid
  sides[left.dotProduct(a.vectorTo(middle)) > 0 !== hole ? 0 : 1]++
}
const own = { sides, ends, issues: ma.issues().map((i) => i.name), bodies: root.bRepBodies.toArray().map((b) => r(b.volume)) }"#;

/// A block with a square hole and a partial revolve, with a sketch on each of their flat faces, and a block whose
/// ends are projected onto a plane above it. `spoke` is drawn from where a line begins, and `apart` follows single edges.
const OUTLINES: &str = r#"
const s = sketch(); rect(s, 0, 0, 4, 3); rect(s, 1, 1, 2, 2)
const block = extrude(s.profiles.toArray().find((p) => p.profileLoops.count === 2), "5 mm"), flats = (f) => f.bodies.item(0).faces.toArray().filter(isPlane)
const s2 = sketch(); rect(s2, 12, 1, 13, 2)
const input = root.features.revolveFeatures.createInput(prof(s2), root.yConstructionAxis, NEW); input.setAngleExtent(false, value("130 deg"))
const turn = root.features.revolveFeatures.add(input), above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm"))
const high = root.constructionPlanes.add(above), level = flats(block).filter((f) => Math.abs(f.centroid.z) < 1e-6 || Math.abs(f.centroid.z - 0.5) < 1e-6)
for (const f of [...flats(block), ...flats(turn)]) sketch(f)
for (const f of level) { const on = sketch(high); on.project(f); on.name = "cast" + root.sketches.count }
for (const f of level) { const on = sketch(high); f.edges.toArray().forEach((e) => on.project(e)); on.name = "apart" + root.sketches.count }
for (const on of root.sketches.toArray().slice(2)) {
  if (on.name.startsWith("apart")) continue
  const l = on.sketchCurves.sketchLines.item(0), m = on.modelToSketchSpace(point(0.5, 0.5, 0.2)), to = on.sketchPoints.add(point(m.x, m.y, 0)); to.isFixed = true
  line(on, l.startSketchPoint, to)
}"#;

const TURN_ROUND: &str = r#"const both = [root.features.extrudeFeatures.item(0).extentOne.distance, root.features.revolveFeatures.item(0).extentDefinition.angle]
const turn = (...to) => both.forEach((p, i) => (p.expression = to[i]))"#;

#[test]
fn an_outline_runs_round_its_face() {
    let host = open();
    built(&host, OUTLINES);
    let now = |to: &str| run(&host, &format!("{TURN_ROUND}\n{to}\n{}\nreturn own", AROUND.trim_start()));
    let first = now("");
    // 32 on the walls, 16 on the ends and 16 of those above, and 12 on the revolve, which has 4 arcs as well.
    assert_eq!((&first["sides"], &first["issues"]), (&json!([76, 0]), &json!([])));
    let turned = now("turn('-5 mm', '-130 deg')");
    assert_eq!((&turned["sides"], &turned["issues"]), (&json!([76, 0]), &json!([])));
    let (was, is) = (first["ends"].as_object().unwrap(), turned["ends"].as_object().unwrap());
    for (name, was) in was {
        let is = is[name].as_array().unwrap();
        for (was, is) in was.as_array().unwrap().iter().zip(is) {
            if name.starts_with("cast") {
                // The spoke goes along to the corner where its line begins now.
                let spoke = was[1].is_null();
                assert!(spoke || (&is[0], &is[1]) == (&was[1], &was[0]), "{name}: {was} {is}");
                assert_ne!(is[0], was[0], "{name}");
            } else if name.starts_with("apart") {
                assert_eq!(is, was, "{name}");
            }
        }
    }
    assert_eq!(now("turn('5 mm', '130 deg')"), first);
}

/// The numbers are Fusion's.
#[test]
fn what_hangs_on_an_outline_goes_as_in_fusion_when_the_face_turns_over() {
    let found = built(&open(), include_str!("hanging.js"));
    let turned = json!({
        "offset": [1, 1, 3], "offset on it": [1, -1, -0.5],
        "parallel": [[1, 0.5, 3], [1, 2, 3]], "parallel on it": [[1, -0.5, -0.5], [1, -2, -0.5]],
        "angle": [[1, 1, 3], [2, 1.5, 3]], "angle on it": [[1, -1, -0.5], [2, -1.5, -0.5]],
        "ring": [13.308], "ring on it": [13.308],
        // Half a circle on an edge is the other half after that, and next to the face on its own plane it is all of it.
        "half": [[0.3142, 4.4244]], "half on it": [[0.6283, 4]],
        "triangle": [[0.3, [0.3333, 1.4, 3.1]]], "triangle on it": [[0.3, [0.3333, 0.6, -0.6]]],
    });
    assert_eq!(found, json!([turned, true, []]));
}

/// The outline of a body that only turns in its own plane takes along what is measured from it, however far it turns.
#[test]
fn what_is_measured_from_an_outline_turns_along_with_it() {
    // All lines of the outline are there, or only one of them.
    for lost in ["[]", "[1, 2, 3]", "[0, 2, 3]"] {
        measured(lost);
    }
}

fn measured(lost: &str) {
    let host = open();
    built(
        &host,
        &r#"const s = sketch(), a = line(s, point(0, 0, 0), point(4, 0, 0)), b = line(s, a.endSketchPoint, point(4, 3, 0)), c = line(s, b.endSketchPoint, point(0, 3, 0)), d = line(s, c.endSketchPoint, a.startSketchPoint), base = line(s, a.startSketchPoint, point(0, -5, 0)), G = s.geometricConstraints
        a.startSketchPoint.isFixed = base.endSketchPoint.isFixed = true; G.addPerpendicular(a, b); G.addPerpendicular(b, c); G.addPerpendicular(c, d)
        const D = s.sketchDimensions, A = F.DimensionOrientations.AlignedDimensionOrientation; D.addDistanceDimension(a.startSketchPoint, a.endSketchPoint, A, point(2, -1, 0)); D.addDistanceDimension(b.startSketchPoint, b.endSketchPoint, A, point(5, 1, 0))
        D.addAngularDimension(base, a, point(1, -1, 0)).parameter.expression = "150 deg"
        const block = extrude(prof(s), "5 mm"), above = root.constructionPlanes.createInput(); above.setByOffset(XY, value("30 mm")); const on = sketch(root.constructionPlanes.add(above)); on.project(flat(block.bodies.item(0), "z", true)); const lines = on.sketchCurves.sketchLines.toArray(); LOST.forEach((i) => lines[i].deleteMe())
        const l = on.sketchCurves.sketchLines.item(0), [p, q] = [l.startSketchPoint.geometry, l.endSketchPoint.geometry], [x, y] = [(q.x - p.x) / l.length, (q.y - p.y) / l.length], hung = on.sketchCurves.sketchCircles.addByCenterRadius(point(p.x + x - y, p.y + y + x, 0), 0.2)
        on.sketchDimensions.addOffsetDimension(l, hung.centerSketchPoint, point(p.x, p.y, 0))"#
            .replace("LOST", lost),
    );
    let left = |angle: &str, high: &str| {
        let script = r#"const [s, on] = [root.sketches.item(0), root.sketches.item(1)]; s.sketchDimensions.item(2).parameter.expression = "ANGLE"; root.features.extrudeFeatures.item(0).extentOne.distance.expression = "HIGH"
            const l = on.sketchCurves.sketchLines.item(0), [p, q] = [l.startSketchPoint.geometry, l.endSketchPoint.geometry], c = on.sketchCurves.sketchCircles.item(0).centerSketchPoint.geometry
            return [ma.issues(), Math.round((((q.x - p.x) * (c.y - p.y) - (q.y - p.y) * (c.x - p.x)) / l.length) * 1e6) / 1e6]"#;
        run(&host, &script.replace("ANGLE", angle).replace("HIGH", high))
    };
    for angle in ["150 deg", "30 deg", "150 deg"] {
        assert_eq!(left(angle, "5 mm"), json!([[], 1]), "{lost} {angle}");
    }
    // When the face looks down the line runs the other way, and what is measured from it stays.
    for (high, side) in [("-5 mm", -1), ("5 mm", 1)] {
        assert_eq!(left("150 deg", high), json!([[], side]), "{lost} {high}");
    }
}

/// A torus that lies in a face crosses it in a curve without a formula. A new sketch there lacks that, and a feature
/// that takes what is round it would fill the groove again. What is beside it can be taken.
#[test]
fn a_profile_over_an_edge_without_a_formula_is_refused() {
    let got = built(
        &open(),
        r#"
        box(-5, -5, 5, 5, "20 mm"); const s = sketch(XZ), axis = line(s, point(-1, -2.5, 0), point(1, -2.5, 0)); circle(s, 0, -1.5, 0.3)
        const i = root.features.revolveFeatures.createInput(prof(s), axis, CUT); i.setAngleExtent(false, value("360 deg")); root.features.revolveFeatures.add(i)
        const top = () => flat(body(), "z", true), says = (f) => { try { return f().bodies.item(0).volume } catch (e) { return `${e.code}: ${e.message}` } }
        const whole = sketch(top()), beside = sketch(top()); circle(beside, 3, 3, 1); const round = sketch(top()); circle(round, 0, 0, 3)
        const across = sketch(top()); rect(across, -0.1, -4, 0.1, 4); const drawn = root.sketches.addWithoutEdges(top()); rect(drawn, -5, -5, 5, 5)
        const less = sketch(top()); less.sketchCurves.item(0).deleteMe(); line(less, point(-5, -5, 0), point(5, -5, 0)); line(less, point(5, -5, 0), point(5, 5, 0)); line(less, point(5, 5, 0), point(-5, 5, 0)); line(less, point(-5, 5, 0), point(-5, -5, 0))
        return [area(prof(whole)) - top().area > 0.1, says(() => extrude(smallest(beside), "10 mm")), ...[prof(whole), smallest(round), smallest(across), prof(less)].map((p) => says(() => extrude(p, "10 mm"))), says(() => extrude(prof(drawn), "10 mm"))]"#,
    );
    let why = "NEEDS_FUSION: Extrude3: A profile over an edge without a formula, which its sketch lacks, is not something Mahito's own kernel can do.";
    let near = |i: usize, want: f64| (got[i].as_f64().unwrap() - want).abs() < 1e-9;
    assert!(got[0] == true && near(1, std::f64::consts::PI) && near(6, 100.0), "{got}");
    assert_eq!(got.as_array().unwrap()[2..6], [why; 4]);
}

/// The rim of a rod under a cut that comes to slant has no circle in a level sketch any more. The one that was brought
/// there would stay as it was while the rod grows, and so would what was made of it.
#[test]
fn a_sketch_whose_curve_lost_its_formula_is_left_out_until_it_is_back() {
    let got = built(
        &open(),
        r#"
        const s = sketch(), c = circle(s, 0, 0, 1), wide = s.sketchDimensions.addRadialDimension(c, point(3, 3, 0)).parameter; extrude(prof(s), "40 mm")
        const i = sketch(XZ), low = line(i, point(-9, -2, 0), point(9, -2, 0)), up = line(i, low.endSketchPoint, point(9, -9, 0)), high = line(i, up.endSketchPoint, point(-9, -9, 0)); line(i, high.endSketchPoint, low.startSketchPoint)
        const input = root.features.extrudeFeatures.createInput(prof(i), CUT); input.setSymmetricExtent(value("400 mm"), true); root.features.extrudeFeatures.add(input)
        const t = sketch(); t.project(body().edges.toArray().find((e) => Math.abs(e.pointOnEdge.z - 2) < 1e-6)); extrude(prof(t), "-10 mm")
        const now = () => [ma.issues().map((i) => `${i.name}: ${i.message}`), root.bRepBodies.toArray().map((b) => Math.round(b.volume / Math.PI * 1e6) / 1e6)], was = now()
        low.endSketchPoint.move(vector(0, -0.1, 0)); wide.value = 2; const slanted = now(); low.endSketchPoint.move(vector(0, 0.1, 0)); return [was, slanted, now()]"#,
    );
    let issues = [
        "Sketch3: A sketch with a curve from an edge that has no formula any more is not something Mahito's own kernel can do.",
        "Extrude3: 'Sketch3' is left out itself, or comes later.",
    ];
    assert_eq!(got, json!([[[], [2, 1]], [issues, [8.2]], [[], [8, 4]]]));
}

/// A groove through a face, and that face the other way round, in every order. The outline goes on with the piece that
/// its first line begins on, and what hangs on a corner that is gone goes to the groove.
#[test]
fn an_outline_goes_on_with_one_piece_of_its_face_when_a_groove_divides_it() {
    let shapes = [
        ("rect(s, 0, 0, 4, 3)", "1.5, -1, 2, 5", 4),
        (
            "const a = line(s, point(0, 0, 0), point(4, 0, 0)), e = turning(s, point(4, 1.5, 0), a.endSketchPoint, Math.PI), b = line(s, e.endSketchPoint, point(0, 3, 0)), l = turning(s, point(0, 1.5, 0), b.endSketchPoint, Math.PI); if (!l.endSketchPoint.equals(a.startSketchPoint)) l.endSketchPoint.merge(a.startSketchPoint)",
            "-3, 1.4, 9, 1.6",
            4,
        ),
        // Two of its lines are on the same side of the block.
        (
            "const p = [[0, 0], [1, 0], [1, 0.4], [1.4, 0.4], [1.4, 0], [4, 0], [4, 3], [0, 3]].map(([x, y]) => point(x, y, 0)), first = line(s, p[0], p[1]); let l = first; for (const q of p.slice(2)) l = line(s, l.endSketchPoint, q); line(s, l.endSketchPoint, first.startSketchPoint)",
            "2, -1, 2.5, 5",
            8,
        ),
    ];
    for (shape, groove, corners) in shapes {
        let script = r#"const r = (v) => Math.round(v * 1e6) / 1e6 + 0, s = sketch(); { SHAPE }
            const f = extrude(prof(s), "5 mm"), w = sketch(); rect(w, GROOVE); const i = root.features.extrudeFeatures.createInput(prof(w), CUT); i.setSymmetricExtent(value("40 mm"), true); const cut = root.features.extrudeFeatures.add(i); cut.isSuppressed = true
            const on = sketch(flat(f.bodies.item(0), "z", true)), curves = on.sketchCurves.toArray().filter((c) => c.startSketchPoint), m = on.modelToSketchSpace(point(1.1, 1.2, 0.5)), to = on.sketchPoints.add(point(m.x, m.y, 0)); to.isFixed = true
            const spokes = curves.map((c) => line(on, on.sketchCurves.sketchArcs.toArray().some((a) => a.equals(c)) ? on.sketchCurves.sketchLines.toArray().find((l) => [c.startSketchPoint, c.endSketchPoint].some((p) => p.equals(l.endSketchPoint))).endSketchPoint : c.startSketchPoint, to))
            const place = (p) => [p.worldGeometry.x, p.worldGeometry.y].map(r).join(), hung = () => spokes.map((l) => place(l.startSketchPoint)), look = () => JSON.stringify([hung(), curves.map((c) => [place(c.startSketchPoint), place(c.endSketchPoint)]), on.sketchPoints.count, ma.issues()])
            const [turn, divide] = [(to) => (f.extentOne.distance.expression = to), (to) => (cut.isSuppressed = !to)], first = look(), was = hung(), points = on.sketchPoints.count, out = [new Set(was).size]
            divide(true); out.push(hung().filter((p, i) => p !== was[i]).length, on.sketchPoints.count - points); const divided = look()
            divide(false); out.push(look() === first); turn("-5 mm"); const turned = look(); out.push(turned !== first)
            divide(true); divide(false); out.push(look() === turned); divide(true); turn("5 mm"); out.push(look() === divided)
            turn("-5 mm"); divide(false); out.push(look() === turned); turn("5 mm"); out.push(look() === first); return out"#;
        let found = built(&open(), &script.replace("SHAPE", shape).replace("GROOVE", groove));
        assert_eq!(found, json!([corners, 2, 0, true, true, true, true, true, true]), "{shape}");
    }
}

/// The numbers are Fusion's. Its sketch has the lines of the other piece as well.
#[test]
fn a_profile_goes_on_with_one_piece_of_a_divided_face_as_in_fusion() {
    let found = built(
        &open(),
        r#"const r = (v) => Math.round(v * 1e4) / 1e4 + 0, spot = (p) => [p.worldGeometry.x, p.worldGeometry.y].map(r).join()
        const seen = (list) => list.map((f) => f.bodies.toArray().map((b) => { const c = b.physicalProperties.centerOfMass; return [b.volume, c.x, c.y].map(r) })[0] ?? null)
        const top = (f) => flat(f.bodies.item(0), "z", true), groove = (x) => { const s = sketch(); rect(s, x + 1.5, -1, x + 2, 5); const i = root.features.extrudeFeatures.createInput(prof(s), CUT); i.setSymmetricExtent(value("40 mm"), true); const g = root.features.extrudeFeatures.add(i); g.isSuppressed = true; return g }
        const spokes = (f) => { const s = sketch(top(f)), m = s.modelToSketchSpace(point(f.bodies.item(0).boundingBox.minPoint.x + 1, 1.2, 0.5)), to = s.sketchPoints.add(point(m.x, m.y, 0)); to.isFixed = true; const all = s.sketchCurves.sketchLines.toArray().map((l) => line(s, l.startSketchPoint, to)); return [all, s.profiles.toArray().map((p) => extrude(p, "2 mm"))] }
        const f = box(0, 0, 4, 3, "5 mm"), g = groove(0), whole = extrude(prof(sketch(top(f))), "2 mm"), f2 = box(20, 0, 24, 3, "5 mm"), g2 = groove(20), [lines, parts] = spokes(f2), f3 = box(40, 0, 44, 3, "5 mm"), [, turned] = spokes(f3)
        const look = () => [seen([whole]), seen(parts), lines.map((l) => spot(l.startSketchPoint))], out = [look()]
        for (const to of [false, true]) { g.isSuppressed = g2.isSuppressed = to; out.push(look()) }
        const up = seen(turned); f3.extentOne.distance.expression = "-5 mm"; const over = [seen(turned), ma.issues().length]; f3.extentOne.distance.expression = "5 mm"
        return { cut: out[1], back: JSON.stringify(out[2]) === JSON.stringify(out[0]), over, up: JSON.stringify(seen(turned)) === JSON.stringify(up), issues: ma.issues() }"#,
    );
    let parts = json!([[0.3, 20.3333, 1.4], [0.18, 20.8333, 0.4], [0.15, 21.3333, 1.4], [0.27, 20.8333, 2.4]]);
    let cut = json!([[[0.9, 0.75, 1.5]], parts, ["20,3", "20,0", "21.5,0", "21.5,3"]]);
    // Turned over, Fusion has the line from the start of the second one at another corner, so the other three have
    // other shapes there. They are left out.
    let over = json!([[[0.3, 40.3333, 0.6], null, null, null], 3]);
    assert_eq!(found, json!({ "cut": cut, "back": true, "over": over, "up": true, "issues": [] }));
}

/// One to three outlines, which can have corners in common, with things hung on them, while their faces turn over, get
/// other sizes and are divided. Whatever the order, the same blocks have the same sketch.
#[test]
fn outlines_go_the_same_way_whatever_happened_before() {
    let next = std::sync::atomic::AtomicU32::new(1);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let work = || {
            let mut wrong = Vec::new();
            loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if seed > 25 {
                    return wrong;
                }
                let found = built(&open(), &include_str!("outlines.js").replace("SEED", &seed.to_string()));
                if (&found["back"], &found["wrong"]) != (&json!(true), &json!([])) {
                    wrong.push(format!("{seed}: {found}"));
                }
            }
        };
        let running: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        running.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What was picked is there again when it can be.
#[test]
fn what_hangs_on_an_outline_is_not_lost_for_good() {
    let found = built(
        &open(),
        r#"const r = (v) => Math.round(v * 1e4) / 1e4 + 0, volumes = (list) => list.map((b) => r(b.volume)), top = (f) => flat(f.bodies.item(0), "z", true), out = {}
        // A hole at a corner that a groove makes.
        const f = box(0, 0, 6, 3, "5 mm"), g = box(4, -1, 4.4, 5, "5 mm", CUT); g.isSuppressed = true; const on = sketch(top(f)); g.isSuppressed = false
        const corner = on.sketchPoints.toArray().find((p) => p.worldGeometry.x === 4), H = root.features.holeFeatures, i = H.createSimpleInput(value("3 mm")); i.setPositionBySketchPoint(corner); i.setDistanceExtent(value("2 mm")); H.add(i)
        const all = () => r(volumes(root.bRepBodies.toArray()).reduce((s, v) => s + v, 0)); out.hole = [all()]; for (const to of [true, false]) { g.isSuppressed = to; out.hole.push(all()) }
        // A body along a line of the outline that is deleted.
        const b = box(20, 0, 24, 3, "5 mm"), s = sketch(top(b)), m = s.modelToSketchSpace(point(21, 1.2, 0.5)), to = s.sketchPoints.add(point(m.x, m.y, 0)); to.isFixed = true
        const spokes = s.sketchCurves.sketchLines.toArray().map((l) => line(s, l.startSketchPoint, to)), parts = s.profiles.toArray().map((p) => extrude(p, "2 mm")), look = () => volumes(parts.flatMap((p) => p.bodies.toArray()))
        spokes[1].deleteMe(); out.parts = [look()]; for (const high of ["-5 mm", "5 mm"]) { b.extentOne.distance.expression = high; if (high === "5 mm") out.parts.push(look()) }
        return [out, ma.issues()]"#,
    );
    let parts = [0.78, 0.78, 0.9, 0.72];
    assert_eq!(found, json!([{ "hole": [8.3959, 8.9959, 8.3959], "parts": [parts, parts] }, []]));
}

/// A side of two lines in one line is one edge of the outline, and a hole of two halves one circle. What Fusion makes of
/// the outline when such lines come apart or together later was not looked at. So nothing is made with it until they are
/// as they were, and then all of it is back.
#[test]
fn an_outline_has_one_line_along_a_side_of_several_lines() {
    let found = built(
        &open(),
        r#"const R = (v) => Math.round(v * 1e4) / 1e4 + 0, say = (p) => [p.worldGeometry.x, p.worldGeometry.y].map(R).join()
        const lines = (s) => s.sketchCurves.sketchLines.toArray(), seg = (l) => say(l.startSketchPoint) + ">" + say(l.endSketchPoint)
        const by = (s, k) => s.profiles.toArray().sort((a, b) => area(a) - area(b)).at(k), vol = (f) => f.bodies.toArray().map((b) => R(b.volume))
        const plate = (x, y) => {
          const s = sketch(), at = [[0, 0], [2, y], [6, 0], [6, 4], [0, 4]].map(([a, b]) => s.sketchPoints.add(point(x + a, b, 0)))
          at.forEach((p, i) => { if (i !== 1) p.isFixed = true; line(s, p, at[(i + 1) % 5]) })
          const D = s.sketchDimensions, O = F.DimensionOrientations, arcs = s.sketchCurves.sketchArcs
          D.addDistanceDimension(at[0], at[1], O.HorizontalDimensionOrientation, point(x + 1, -1, 0)); const deep = D.addDistanceDimension(at[1], at[3], O.VerticalDimensionOrientation, point(x + 7, 1, 0))
          const half = arcs.addByThreePoints(point(x + 5, 3, 0), point(x + 4.5, 3.5, 0), point(x + 4, 3, 0)); arcs.addByThreePoints(half.endSketchPoint, point(x + 4.5, 2.5, 0), half.startSketchPoint)
          const block = extrude(by(s, -1), "1 cm").bodies.item(0), top = flat(block, "z", true), on = sketch(top), own = lines(on)
          const again = sketch(plane); again.project(top)
          const free = sketch(top); circle(free, x + 3, 1, 0.5)
          const hung = sketch(top), l = lines(hung)[0], hub = hung.sketchPoints.add(hung.modelToSketchSpace(point(x + 3, 2, 1))); hub.isFixed = true
          line(hung, l.startSketchPoint, hub); line(hung, hub, l.endSketchPoint)
          const made = [extrude(by(on, -1), "1 cm"), extrude(by(free, 0), "1 cm"), extrude(by(hung, 1), "1 cm")]
          const look = () => [own.map(seg), made.map(vol), ma.issues().length > 0]
          return { deep, look, counts: [on, again].map((s) => [lines(s).length, s.sketchCurves.sketchCircles.count, s.sketchCurves.sketchArcs.count]) }
        }
        const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value(3)); const plane = root.constructionPlanes.add(input)
        const whole = plate(0, 0), first = whole.look()
        whole.deep.parameter.expression = "5 cm"; const apart = whole.look()
        whole.deep.parameter.expression = "4 cm"; const back = whole.look()
        const parted = plate(10, -1), was = parted.look()
        parted.deep.parameter.expression = "4 cm"; const joined = parted.look()
        parted.deep.parameter.expression = "5 cm"; const again = parted.look()
        const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
        return [whole.counts, first, apart.slice(1), same(first, back), parted.counts, was.slice(1), joined.slice(1), same(was, again)]"#,
    );
    let outline = json!(["0,4>0,0", "0,0>6,0", "6,0>6,4", "6,4>0,4"]);
    let hole = std::f64::consts::PI / 4.0;
    let [disc, whole, wide] = [hole, 24.0 - hole, 27.0 - hole].map(|v| (v * 1e4).round() / 1e4);
    let expected = json!([
        [[4, 1, 0], [4, 1, 0]],
        [outline, [[whole], [disc], [6]], false],
        [[[], [disc], []], true],
        true,
        [[5, 1, 0], [5, 1, 0]],
        [[[wide], [disc], [6]], false],
        [[[], [disc], []], true],
        true
    ]);
    assert_eq!(found, expected);
}

/// Without an outline a profile is found by all that is round it, also when its outer loop has nothing left of that.
#[test]
fn a_profile_without_an_outline_is_found_as_before() {
    let found = built(
        &open(),
        "const s = sketch(); rect(s, 0, 0, 4.45, 3.06); const cs = [[0.57, 1.97, 1.69], [3.13, 4.35, 2.18], [3.38, 1.17, 0.46], [1.99, 0.25, 2.83]].map((c) => circle(s, ...c))
        const all = s.profiles.toArray().map((p) => extrude(p, '2 mm')); cs[0].radius = 3.85; return all.map((f) => Math.round(f.bodies.item(0).volume * 1e4) / 1e4)",
    );
    assert_eq!(
        found,
        json!([
            1.9562, 1.038, 1.3599, 0.1497, 0.0457, 3.9204, 0.0932, 0.1375, 0.1375, 1.2079, 3.9134, 5.2226, 0.0011,
            0.038, 3.9152, 0.133
        ])
    );
}

/// A document from before has no word of the faces, and its lines keep their ends as they did.
#[test]
fn an_older_outline_keeps_its_ends() {
    let host = open();
    built(&host, OUTLINES);
    let mut doc: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
    let mut faces = 0;
    for feature in doc["timeline"].as_array_mut().unwrap() {
        for curve in feature["curves"].as_array_mut().into_iter().flatten() {
            faces += usize::from(curve.as_object_mut().unwrap().remove("face").is_some());
        }
    }
    assert_eq!(faces, 80);
    let old = Document::from_json(&doc.to_string()).unwrap();
    let host = Arc::new(Headless::new(Model::new(old).unwrap(), false));
    let now = |to: &str| run(&host, &format!("{TURN_ROUND}\n{to}\n{}\nreturn own", AROUND.trim_start()));
    let (first, turned) = (now(""), now("turn('-5 mm', '-130 deg')"));
    for (name, was) in first["ends"].as_object().unwrap().iter().filter(|(name, _)| name.starts_with("cast")) {
        assert_eq!(&turned["ends"][name], was, "{name}");
    }
    assert_eq!(now("turn('5 mm', '130 deg')"), first);
}

/// Mahito 0.1.4 had the edges round the start of a partial revolve run the other way. The document was made by it, with
/// what goes by the way they run: bodies on their outline, a row along one, copies about one, and a joint on a rim.
#[test]
fn an_older_document_keeps_what_stands_on_a_partial_revolve() {
    let old = Document::from_json(include_str!("older/partial_revolve.mahito")).unwrap();
    let host = Arc::new(Headless::new(Model::new(old).unwrap(), false));
    let said = run(
        &host,
        "const r = (n) => Math.round(n * 1e6) / 1e6 + 0, bodies = root.bRepBodies.toArray().map((b) => { const c = b.physicalProperties.centerOfMass; return [c.x, c.y, c.z].map(r) })
        return [ma.issues().length, bodies, root.occurrences.item(1).transform2.asArray().map(r)]",
    );
    let bodies = json!([
        [0.855314, 0.5, 1.834227],
        [2.5, 0.5, -0.1],
        [0.855314, 0.5, -1.834227],
        [2.5, 0.5, 0.1],
        [1.019906, 0.212207, -2.187195],
        [3, 0.212207, 0.1],
        [20.5, 0.5, 0.25],
        [17.5, 0.5, 0.25],
        [20.5, 0.5, 0.25],
        [14.083082, 0.5, -14.011125]
    ]);
    assert_eq!(said, json!([0, bodies, [1, 0, 0, 3, 0, -1, 0, 0, 0, 0, -1, 0, 0, 0, 0, 1]]));
    assert!(host.model().doc.to_json().starts_with("{\n  \"mahito\": 1,"));
}

/// Mahito 0.1.4 made a face of each piece where a side was drawn in two lines, or a circle in two halves. The document
/// was made by it, and `sides_in_pieces.json` is what it said of it at three heights. On such pieces there are sketches,
/// with and without their outline in use, a plane, a mirror, a thread, a fillet and a joint, and along the edge between
/// two of them a row, a ring and a revolve.
#[test]
fn an_older_document_keeps_what_stands_on_sides_in_pieces() {
    let old = Document::from_json(include_str!("older/sides_in_pieces.mahito")).unwrap();
    let host = Arc::new(Headless::new(Model::new(old).unwrap(), false));
    let said = run(
        &host,
        r#"const r = (n) => Math.round(n * 1e5) / 1e5 + 0, P = (p) => [p.x, p.y, p.z].map(r), out = []
        for (const h of ["20 mm", "15 mm", "30 mm"]) {
          design.userParameters.itemByName("h").expression = h
          const bodies = root.bRepBodies.toArray().map((b) => [b.name, r(b.volume), P(b.physicalProperties.centerOfMass), b.faces.count])
          const ends = (s) => s.sketchCurves.sketchLines.toArray().map((l) => [l.startSketchPoint, l.endSketchPoint].map((p) => P(s.sketchToModelSpace(p.geometry))))
          const sketches = root.sketches.toArray().map((s) => [s.name, ...[s.origin, s.xDirection, s.yDirection].map(P), ...ends(s)])
          out.push({ bodies, sketches, joined: root.occurrences.item(1).transform2.asArray().map(r), threads: ma.threads().length, issues: ma.issues().length })
        }
        return out"#,
    );
    let was: Json = serde_json::from_str(include_str!("older/sides_in_pieces.json")).unwrap();
    for (now, was) in said.as_array().unwrap().iter().zip(was.as_array().unwrap()) {
        was.as_object().unwrap().iter().for_each(|(what, was)| assert_eq!(&now[what], was, "{what}"));
    }
    assert!(host.model().doc.to_json().starts_with("{\n  \"mahito\": 3,"));
}

/// One that is new has its sides whole, also beside an older one, and the document says which is which.
#[test]
fn a_new_side_is_whole_beside_an_older_one_in_pieces() {
    let host = open();
    let outline = "const s = root.sketches.add(PLANE), at = [[0, 0], [2, 0], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
        at.forEach((p, i) => s.sketchCurves.sketchLines.addByTwoPoints(p, at[(i + 1) % 5]))
        root.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), adsk.fusion.FeatureOperations.HOW)";
    let faces = |host: &Arc<Headless>| run(host, "return root.bRepBodies.toArray().map((b) => b.faces.count)");
    run(&host, &outline.replace("PLANE", "root.xYConstructionPlane").replace("HOW", "NewBodyFeatureOperation"));
    let new = host.model().doc.to_json();
    assert!(new.starts_with("{\n  \"mahito\": 5,"), "{new}");
    assert_eq!(faces(&host), json!([6]));
    let host = Arc::new(Headless::new(Model::new(as_in_0_1_4(&new)).unwrap(), false));
    assert_eq!(faces(&host), json!([7]));
    let below = |down: u8| {
        format!(
            "(() => {{ const i = root.constructionPlanes.createInput(); i.setByOffset(root.xYConstructionPlane, value(-{down})); return root.constructionPlanes.add(i) }})()"
        )
    };
    run(&host, &outline.replace("PLANE", &below(9)).replace("HOW", "NewBodyFeatureOperation"));
    assert_eq!(faces(&host), json!([7, 6]));
    // Both in one body: what is flush after a join is one face there, as for any two bodies.
    run(&host, &outline.replace("PLANE", &below(1)).replace("HOW", "JoinFeatureOperation"));
    assert_eq!(faces(&host), json!([6, 6]));
    let both = host.model().doc.to_json();
    assert_eq!((both.matches("\"joined\": true").count(), both.contains("\"mahito\": 5")), (2, true));
    let again = Arc::new(Headless::new(Model::new(Document::from_json(&both).unwrap()).unwrap(), false));
    assert_eq!((faces(&again), again.model().doc.to_json()), (faces(&host), both));
}

/// Nor does a side of an older document become one when its lines come to lie in one line. The numbers are those
/// 0.1.4 gave.
#[test]
fn sides_of_an_older_document_do_not_become_one() {
    let host = open();
    built(
        &host,
        r#"design.userParameters.add("k", value("24 mm"), "mm", "")
        const s = sketch(), P = [[0, 0], [3, -0.4], [6, 0], [6, 2], [0, 2], [3, 2]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
        P.forEach((p, i) => { if (i !== 1) p.isFixed = true }); for (let i = 0; i < 5; i++) line(s, P[i], P[(i + 1) % 5])
        const O = F.DimensionOrientations, D = s.sketchDimensions
        D.addDistanceDimension(P[0], P[1], O.HorizontalDimensionOrientation, point(1, -1, 0)); D.addDistanceDimension(P[5], P[1], O.VerticalDimensionOrientation, point(4, 1, 0)).parameter.expression = "k"
        const b = extrude(prof(s), 1).bodies.item(0), [f] = b.faces.toArray().filter((f) => isPlane(f) && f.centroid.y < 0).sort((a, b) => b.centroid.x - a.centroid.x)
        extrude(prof(root.sketches.add(f)), 0.5)"#,
    );
    let at = |host: &Arc<Headless>, k: u8| {
        run(
            host,
            &format!(
                "design.userParameters.itemByName('k').expression = '{k} mm'
                return [root.bRepBodies.toArray().map((b) => Math.round(b.volume * 1e6) / 1e6), ma.issues().map((i) => i.name)]"
            ),
        )
    };
    let bent = json!([[13.2, 1.513275], []]);
    let old = Arc::new(Headless::new(Model::new(as_in_0_1_4(&host.model().doc.to_json())).unwrap(), false));
    assert_eq!([24, 20, 24].map(|k| at(&old, k)), [bent.clone(), json!([[12, 1.5], []]), bent.clone()]);
    // A new one has no edge there any more to draw along. Fusion loses the plane of such a sketch as well.
    assert_eq!([24, 20, 24].map(|k| at(&host, k)), [bent.clone(), json!([[12], ["Sketch2", "Extrude2"]]), bent]);
}

/// What was put on edges of an older document stays there, though they run the other way in a new one, as in Fusion.
/// The places are those 0.1.4 gave.
#[test]
fn what_is_on_an_edge_of_an_older_document_stays() {
    let host = open();
    built(
        &host,
        r#"const turn = (b, e) => { const l = root.features.circularPatternFeatures, i = l.createInput(collection([b]), e); i.quantity = value("2"); i.totalAngle = value("50 deg"); l.add(i) }
        const s = sketch(), P = [[0, 0], [0, 4], [4, 4], [4, 0]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))); P.forEach((p, i) => line(s, p, P[(i + 1) % 4]))
        const b = extrude(prof(s), 1).bodies.item(0)
        turn(box(5, 1, 6, 2, "5 mm").bodies.item(0), b.edges.toArray().find((e) => isLine(e) && ends(e).every((p) => p.x > 3.9 && p.z < 1e-6)))
        const put = (x, draw, make, rim) => {
          const place = (y) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, y, 0); return root.occurrences.addNewComponent(m) }
          const one = place(10), c = one.component, t = c.sketches.add(c.xYConstructionPlane); draw(t)
          make(c, t.profiles.toArray().sort((p, q) => q.profileLoops.count - p.profileLoops.count || area(q) - area(p))[0])
          const two = place(20), pin = two.component, u = pin.sketches.add(pin.xYConstructionPlane); circle(u, 0.3, 0, 0.2); pin.features.extrudeFeatures.addSimple(prof(u), value("4 mm"), NEW)
          const low = (o, r) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.toArray().find((e) => !isLine(e) && Math.abs(e.geometry.center.z) < 1e-6 && Math.abs(e.geometry.radius - r) < 1e-6), F.JointKeyPointTypes.CenterKeyPoint)
          const i = root.joints.createInput(low(two, 0.2), low(one, rim)); i.setAsRigidJointMotion(); root.joints.add(i)
        }
        const up = (taper) => (c, p) => { const l = c.features.extrudeFeatures, i = l.createInput(p, NEW); i.setDistanceExtent(false, value(1)); i.taperAngle = value(taper); l.add(i) }
        const pipe = (c, p) => { const t = c.sketches.add(c.xZConstructionPlane), at = (z) => t.modelToSketchSpace(point(0, 0, z)), l = c.features.sweepFeatures; l.add(l.createInput(p, c.features.createPath(line(t, at(0), at(3)), true), NEW)) }
        put(0, (s) => { rect(s, -2, -2, 2, 2); circle(s, 0, 0, 1) }, up("5 deg"), 1)
        put(10, (s) => { circle(s, 0, 0, 1); circle(s, 0, 0, 0.6) }, pipe, 0.6)
        put(20, (s) => { rect(s, -2, -2, 2, 2); circle(s, 2, 0, 0.7) }, up("0 deg"), 0.7)"#,
    );
    let at = |host: &Arc<Headless>| {
        run(
            host,
            "const z = (b) => Math.round(b.physicalProperties.centerOfMass.z * 1e5) / 1e5
            return [root.bRepBodies.toArray(), root.occurrences.toArray().map((o) => o.bRepBodies.item(0))].map((l) => l.map(z))",
        )
    };
    let text = host.model().doc.to_json();
    let old = Arc::new(Headless::new(Model::new(as_in_0_1_4(&text)).unwrap(), false));
    assert_eq!(at(&old), json!([[0.5, 0.25, -0.98837], [0.51178, -0.2, 1.5, 0.2, 0.5, -0.2]]));
    assert_eq!(at(&host), json!([[0.5, 0.25, 1.30976], [0.51178, 0.2, 1.5, -0.2, 0.5, 0.2]]));
    let text = old.model().doc.to_json();
    assert!(text.starts_with("{\n  \"mahito\": 1,") && !text.contains("\"forward\""));
}

/// Nor is what was put on edges of a mirror moved. The places are those 0.1.4 gave, and of a new one those of Fusion.
#[test]
fn what_is_on_an_edge_of_an_older_mirror_stays() {
    let host = open();
    built(
        &host,
        r#"const turn = (b, e) => { const l = root.features.circularPatternFeatures, i = l.createInput(collection([b]), e); i.quantity = value("2"); i.totalAngle = value("50 deg"); l.add(i) }
        const l = root.features.revolveFeatures, m = root.features.mirrorFeatures, s = sketch(); rect(s, 4, 30, 6, 31)
        const i = l.createInput(prof(s), root.yConstructionAxis, NEW); i.setAngleExtent(false, value("90 deg")); const arm = l.add(i), own = arm.bodies.item(0)
        const images = [[own], [arm]].map((it) => m.add(m.createInput(collection(it), XZ)).bodies.item(0)), block = box(5, 1, 6, 2, "5 mm").bodies.item(0)
        turn(block, images[0].edges.toArray().find((e) => !isLine(e) && e.pointOnEdge.y > -30.1 && Math.hypot(e.pointOnEdge.x, e.pointOnEdge.z) > 5))
        turn(block, images[1].edges.toArray().find((e) => along("y")(e) && ends(e).every((p) => Math.abs(p.x) < 1e-6 && p.z > 5)))"#,
    );
    let at = |host: &Arc<Headless>| {
        run(
            host,
            "return root.bRepBodies.toArray().slice(4).map((b) => Math.round(b.physicalProperties.centerOfMass.z * 1e5) / 1e5)",
        )
    };
    let old = Arc::new(Headless::new(Model::new(as_in_0_1_4(&host.model().doc.to_json())).unwrap(), false));
    assert_eq!((at(&old), at(&host)), (json!([-4.05255, -1.90927]), json!([4.37394, 6.51722])));
    let text = old.model().doc.to_json();
    assert!(text.starts_with("{\n  \"mahito\": 1,") && !text.contains("\"forward\""));
}

/// As in Fusion, where that was so for all edges of 38 bodies and of 12 parity cases. Here those that go by the order of the
/// sides, and the seam of a surface.
#[test]
fn a_mirrored_body_has_every_edge_as_in_the_mirror() {
    let found = built(
        &open(),
        r#"const s = sketch(XZ), one = line(s, point(5, 0, 0), point(5, -2, 0)); line(s, one.endSketchPoint, point(8, -2, 0))
        const bent = sweep(rectAt(0, 0.5, 0.5, 5, 5), one).bodies.item(0), sunk = box(3, 9, 7, 11, 1).bodies.item(0)
        const top = flat(sunk, "z", true).edges.toArray(); fillet(top, 0.2)
        const q = sketch(), wave = collection([point(4, 20, 0), point(6, 21, 0), point(8, 20.5, 0)]), c = q.sketchCurves.sketchFittedSplines.add(wave)
        const down = [[4, 18], [8, 18]].map(([x, y]) => q.sketchPoints.add(point(x, y, 0))); line(q, c.startSketchPoint, down[0]); line(q, down[0], down[1]); line(q, down[1], c.endSketchPoint)
        const list = root.features.revolveFeatures, i = list.createInput(prof(q), q.sketchCurves.sketchLines.item(1), NEW); i.setAngleExtent(false, value("360 deg"))
        const vase = list.add(i).bodies.item(0), P = (p) => [p.x, p.y, p.z].map((v) => Math.round(v * 1e4) / 1e4 + 0)
        const say = (by) => (e) => JSON.stringify([...ends(e).map((p) => P(by(p))), e.geometry && "normal" in e.geometry ? P(by(e.geometry.normal, true)) : null])
        const as = (p) => p, back = (p, turns) => turns ? point(p.x, -p.y, p.z) : point(-p.x, p.y, p.z)
        return [bent, sunk, vase].map((b) => {
          const m = root.features.mirrorFeatures, image = m.add(m.createInput(collection([b]), YZ)).bodies.item(0), own = new Set(b.edges.toArray().map(say(as)))
          return [b.edges.count, image.edges.toArray().filter((e) => own.has(say(back)(e))).length]
        })"#,
    );
    assert_eq!(found, json!([[18, 18], [20, 20], [3, 3]]));
}

/// Mahito 0.1.4 has the round edges between two sides of a mirrored body run as on the other side.
#[test]
fn only_a_mirror_that_turns_an_edge_needs_the_fifth_format() {
    let ring = "(() => { const s = sketch(); rect(s, 4, 3, 6, 4); const l = root.features.revolveFeatures, i = l.createInput(prof(s), root.yConstructionAxis, NEW); i.setAngleExtent(false, value('360 deg')); return l.add(i) })()";
    let (asleep, away) = ("image.timelineObject.isSuppressed = true", "made.timelineObject.isSuppressed = true");
    let (bodies, feature) = ("made.bodies", "collection([made])");
    let both = ring.replace("(false, value('360 deg'))", "(true, value('45 deg'))");
    let bent = "(() => { const s = sketch(XZ), one = line(s, point(5, 0, 0), point(5, -2, 0)); line(s, one.endSketchPoint, point(8, -2, 0)); return sweep(rectAt(0, 0.5, 0.5, 5, 5), one) })()";
    for (format, made, what, then) in [
        (1, "box(3, 3, 5, 5, 1)", bodies, ""),
        (1, "box(3, 3, 5, 5, 1)", bodies, asleep),
        (1, "rod(3, 3, 1, 1)", bodies, ""),
        (1, "rod(3, 3, 1, 1)", feature, ""),
        (1, ring, bodies, "image.deleteMe()"),
        (5, ring, bodies, ""),
        (5, ring, bodies, asleep),
        (5, ring, bodies, away),
        (1, ring, feature, ""),
        (1, &both, feature, "image.deleteMe()"),
        (5, &both, feature, ""),
        (5, &both, feature, asleep),
        (5, bent, bodies, ""),
    ] {
        let host = open();
        let mirror = format!("const m = root.features.mirrorFeatures, image = m.add(m.createInput({what}, XZ))");
        built(&host, &format!("const made = {made}; {mirror}; {then}"));
        let text = host.model().doc.to_json();
        assert!(text.starts_with(&format!("{{\n  \"mahito\": {format},")), "{made} {what} {then}: {}", &text[..20]);
    }
}

/// A circle that was a hole when the feature was made has its edge run as one where it comes over the rim, and one from
/// the rim as it was drawn where it becomes a hole. The numbers are Fusion's.
#[test]
fn an_edge_runs_on_when_its_curve_crosses_the_rim() {
    let said = built(
        &open(),
        r#"const out = []
        const ways = { up: (p) => extrude(p, 1), down: (p) => extrude(p, -1), sweep: (p) => { const t = sketch(XZ), at = (z) => t.modelToSketchSpace(point(0, 0, z)); return sweep(p, line(t, at(0), at(2))) } }
        for (const make of Object.values(ways)) for (const steps of [[2, 4, 2], [4, 2, 4]]) {
          const s = sketch(); rect(s, 0, 0, 4, 3); const c = circle(s, steps[0], 1.5, 0.5)
          const f = make(s.profiles.toArray().sort((p, q) => area(q) - area(p))[0])
          out.push(steps.map((x) => {
            c.centerSketchPoint.move(C.Vector3D.create(x - c.centerSketchPoint.geometry.x, 0, 0))
            return f.bodies.item(0).edges.toArray().filter((e) => !isLine(e) && Math.abs(e.geometry.center.z) < 1e-6).map((e) => e.geometry.normal.z)
          }))
        }
        return out"#,
    );
    let (hole, rim) = (json!([[-1.0], [-1.0], [-1.0]]), json!([[1.0], [1.0], [1.0]]));
    let said: Vec<Vec<Vec<f64>>> = serde_json::from_value(said).unwrap();
    assert_eq!(json!(said), json!([hole, rim, hole, rim, hole, rim]));
}

/// What needs the fifth format: edges that run another way than up to 0.1.4, sides that are one, or a name of such a
/// side. Not lines that only nearly go on, or that go on in the sketch but not round a profile that is used.
#[test]
fn what_needs_the_fifth_format() {
    let front = "const at = (bend, y) => { const s = sketch(), p = [[0, 0], [3, bend], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
          p.forEach((a, i) => line(s, a, p[(i + 1) % 5])); return [p[1], extrude(prof(s), 1).bodies.item(0)] }";
    let apart = "const [mid, b] = at(0), f = fillet(b.edges.toArray().filter((e) => ends(e).every((p) => p.y < 0.1 && p.z > 0.99)), 0.1)
        f.timelineObject.isSuppressed = true; mid.move(C.Vector3D.create(0, -0.3, 0))";
    let divided = "const s = sketch(); [[0, 0, 3, 0], [3, 0, 6, 0], [6, 0, 6, 4], [6, 4, 0, 4], [0, 4, 0, 0], [1, 0, 1, 4], [5, 4, 5, 0]].forEach(([a, b, c, d]) => line(s, point(a, b, 0), point(c, d, 0)))
        s.profiles.toArray().filter((p) => p.areaProperties().area < 5).forEach((p) => extrude(p, 1))";
    let clockwise =
        "const s = sketch(), p = [[0, 0], [0, 4], [6, 4], [6, 0]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
        p.forEach((a, i) => line(s, a, p[(i + 1) % 4])); extrude(prof(s), 1)";
    let hole = |taper: u8| {
        format!(
            "const s = sketch(); rect(s, 0, 0, 6, 4); circle(s, 3, 2, 1); const l = root.features.extrudeFeatures
            const i = l.createInput(s.profiles.toArray().sort((p, q) => area(q) - area(p))[0], NEW)
            i.setDistanceExtent(false, value(1)); i.taperAngle = value('{taper} deg'); l.add(i)"
        )
    };
    let to = |set: &str| {
        clockwise.replace(
            "extrude(prof(s), 1)",
            &format!("const l = root.features.extrudeFeatures, i = l.createInput(prof(s), NEW); {set}; l.add(i)"),
        )
    };
    let (symmetric, sides) =
        (to("i.setSymmetricExtent(value(1), true)"), to("i.setTwoSidesDistanceExtent(value(1), value(2))"));
    let cut = format!("box(-1, -1, 7, 5, 2); {}", clockwise.replace("extrude(prof(s), 1)", "extrude(prof(s), 1, CUT)"));
    let pipe = |path: &str| {
        format!(
            "const s = facing((s, at) => {{ circle(s, ...at(0, 0), 0.4); circle(s, ...at(0, 0), 0.3) }}), x = (a, b) => line(sketch(), point(a, 0, 0), point(b, 0, 0))
            sweep(s.profiles.toArray().find((p) => p.profileLoops.count === 2), {path})"
        )
    };
    let (along, against, through, bent) = (pipe("x(0, 3)"), pipe("x(0, -3)"), pipe("x(-2, 3)"), pipe("elbow()"));
    let turned = |both: bool, angle: &str| {
        format!(
            "const s = sketch(); rect(s, 1, 0, 3, 3); const l = root.features.revolveFeatures, i = l.createInput(prof(s), root.yConstructionAxis, NEW)
            i.setAngleExtent({both}, value('{angle} deg')); l.add(i)"
        )
    };
    let (part, full, both) = (turned(false, "90"), turned(false, "360"), turned(true, "50"));
    let down = "const s = sketch(); rect(s, 0, 0, 4, 3); const l = root.features.extrudeFeatures, i = l.createInput(prof(s), NEW)
        i.setDistanceExtent(false, value(-1)); i.taperAngle = value('5 deg'); l.add(i)";
    let flush = cut.replace("CUT", "INTERSECT");
    let edges = [
        // What is joined in one plane ran by the body it was joined to.
        (5, "box(0, 0, 4, 3, 2); box(3, 1, 6, 2, 1, JOIN)"),
        (3, "box(0, 0, 4, 3, 2); const s = layer(2); circle(s, 2, 1.5, 1); extrude(prof(s), 1, JOIN)"),
        (
            5,
            "box(0, 0, 4, 3, 2); box(3, 1, 6, 2, 1); const c = root.features.combineFeatures; c.add(c.createInput(body(0), collection([body(1)])))",
        ),
        (5, down),
        (3, &flush),
        (5, &part),
        (1, &full),
        (1, &both),
        (5, clockwise),
        (1, &symmetric),
        (1, &sides),
        (3, &cut),
        (1, &hole(0)),
        (5, &hole(5)),
        (5, &along),
        (1, &against),
        (1, &through),
        (1, &bent),
    ];
    for (format, script) in [(5, "at(0)"), (1, "at(1e-9)"), (5, apart), (1, divided)].into_iter().chain(edges) {
        let host = open();
        built(
            &host,
            &format!(
                "{front}
{script}"
            ),
        );
        let text = host.model().doc.to_json();
        assert!(text.starts_with(&format!("{{\n  \"mahito\": {format},")), "{script}: {}", &text[..20]);
    }
    // What is suppressed or fails needs it if it would when it is there. Of a join that is taken for granted.
    let suppressed = "design.timeline.item(design.timeline.count - 1).isSuppressed = true";
    let steep = |script: &str| {
        let given = script.replace("value('5 deg')", "value('t')");
        format!(
            "design.userParameters.add('t', value('5 deg'), 'deg', ''); {given}
            design.userParameters.itemByName('t').expression = '-85 deg'"
        )
    };
    let up = down.replace("value(-1)", "value(1)");
    let missed = format!("{cut}; design.timeline.item(1).isSuppressed = true");
    let gone = "const s = sketch(), c = circle(s, 0, 0, 1); extrude(prof(s), 1); c.deleteMe()";
    let (level, leaning) = (hole(0), hole(5));
    let asleep = [(1, "box(0, 0, 4, 3, 2)"), (5, clockwise), (1, &symmetric), (1, &sides), (3, &cut), (1, &level)];
    let asleep = asleep.into_iter().chain([(5, leaning.as_str()), (5, &part), (1, &full), (1, &both), (5, &along)]);
    let asleep = asleep.chain([(1, against.as_str()), (1, &bent), (5, edges[0].1), (5, down)]);
    let asleep = asleep.map(|(format, script)| (format, format!("{script}; {suppressed}")));
    let fails = [(5, steep(down)), (1, steep(&up)), (3, missed), (1, gone.to_owned())];
    for (format, script) in asleep.chain(fails) {
        let host = open();
        built(&host, &script);
        let text = host.model().doc.to_json();
        assert!(text.starts_with(&format!("{{\n  \"mahito\": {format},")), "{script}: {}", &text[..20]);
        let fails = host.model().first_issue().is_some();
        assert_eq!(fails, !script.ends_with(suppressed), "{script}");
    }
}

/// The pieces of a side can come together and apart when the sketch changes. A feature on any of them is on the
/// whole then, and one on the whole on all of them: the volumes are Fusion's.
#[test]
fn what_is_on_a_side_stays_when_its_pieces_join_or_part() {
    let host = open();
    let said = built(
        &host,
        r#"const out = {}, r = (v) => Math.round(v * 1e8) / 1e8
        const bent = (y) => { const s = sketch(), at = [[0, 0], [3, y], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))); at.forEach((p, i) => line(s, p, at[(i + 1) % 5])); return [at[1], extrude(prof(s), 1).bodies.item(0)] }
        const top = (b) => b.edges.toArray().filter((e) => isLine(e) && ends(e).every((p) => p.z > 0.99 && p.y < 1) && Math.abs(ends(e)[0].x - ends(e)[1].x) > 1)
        const front = (b) => b.faces.toArray().filter((f) => isPlane(f) && f.boundingBox.maxPoint.y < 0.1)
        const uses = { fillet: (b) => fillet(top(b), 0.1), chamfer: (b) => chamfer(top(b), 0.1), shell: (b) => { const l = root.features.shellFeatures, i = l.createInput(collection(front(b)), false); i.insideThickness = value(0.2); return l.add(i) } }
        for (const [from, to] of [[-0.5, 0], [0, -0.5], [0, 0.5]]) for (const [name, use] of Object.entries(uses)) for (const asleep of [false, true]) {
          const [mid, b] = bent(from), f = use(b)
          if (asleep) f.timelineObject.isSuppressed = true
          mid.move(C.Vector3D.create(0, to - from, 0))
          if (asleep) f.timelineObject.isSuppressed = false
          ;(out[`${name} ${from} > ${to}`] ??= []).push(ma.issues().map((i) => i.message)[0] ?? r(root.bRepBodies.item(0).volume))
          while (design.timeline.count) design.timeline.item(design.timeline.count - 1).entity.deleteMe()
        }
        return out"#,
    );
    let refused = "A blend that runs into something next to its edge is not something Mahito's own kernel can do.";
    let volumes = [
        ("-0.5 > 0", [json!(23.98712389), json!(23.97), json!(11.232)]),
        ("0 > -0.5", [json!(25.48694628), json!(25.46958619), json!(11.836)]),
        // The blends of a corner that goes in run into each other. Fusion makes them.
        ("0 > 0.5", [json!(refused), json!(refused), json!(10.628)]),
    ];
    for (moved, want) in volumes {
        for (name, want) in ["fillet", "chamfer", "shell"].iter().zip(want) {
            assert_eq!(said[format!("{name} {moved}")], json!([want, want]), "{name} {moved}");
        }
    }
}

/// Where a cut has divided the side before, only what was picked comes apart in more: the volumes are Fusion's. A flange
/// goes on with one part there, by a rule that is not known.
#[test]
fn what_is_on_a_part_of_a_side_stays_on_that_part() {
    let host = open();
    let said = built(
        &host,
        r#"const r = (v) => Math.round(v * 1e8) / 1e8, near = (v) => Math.abs(v) < 1e-6
        const outline = () => { const s = sketch(), at = [[0, 0], [3, 0], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0))); at.forEach((p, i) => line(s, p, at[(i + 1) % 5])); return [at[1], prof(s)] }
        const part = (deep) => { const [mid, p] = outline(), c = (extrude(p, 1), sketch()); rect(c, 2.5, -1, 3.5, deep); extrude(prof(c), 1, CUT)
          return [mid, root.bRepBodies.toArray().flatMap((b) => b.faces.toArray()).filter((f) => near(f.centroid.y)).sort((a, b) => a.centroid.x - b.centroid.x)[0]] }
        const top = (f) => f.edges.toArray().filter((e) => ends(e).every((p) => p.z > 0.99))
        const uses = { shell: (f) => { const l = root.features.shellFeatures, i = l.createInput(collection([f]), false); i.insideThickness = value(0.2); return l.add(i) }, fillet: (f) => fillet(top(f), 0.1), chamfer: (f) => chamfer(top(f), 0.1) }
        const moved = (mid) => { mid.move(C.Vector3D.create(0, -0.3, 0)); const said = [root.bRepBodies.toArray().map((b) => r(b.volume)).sort((a, b) => a - b), ma.issues().map((i) => i.message.slice(0, 40))]; while (design.timeline.count) design.timeline.item(design.timeline.count - 1).entity.deleteMe(); return said }
        const out = [5, 1].map((deep) => Object.values(uses).map((use) => { const [mid, f] = part(deep); use(f); return moved(mid) }))
        const [mid, p] = outline(), b = SM.flanges().add(SM.flanges().createBaseFlangeInput([p])).bodies.item(0)
        SM.edge(b.edges.toArray().find((e) => ends(e).every((p) => near(p.y) && near(p.z))), 1)
        return [...out, moved(mid)]"#,
    );
    let through = json!([[[5.367, 10.3125], []], [[10.3071082, 10.3125], []], [[10.29993766, 10.3125], []]]);
    let slot = json!([[[11.80325687], []], [[23.6196082], []], [[23.61243766], []]]);
    assert_eq!(said, json!([through, slot, [[6.225], ["The side at this edge has come apart, an"]]]));
}

/// A side that a script holds is another one once its lines have come together or apart, as in Fusion.
#[test]
fn a_side_that_joined_or_parted_is_not_the_one_held() {
    let host = open();
    let said = built(
        &host,
        r#"return [[-0.4, 0], [0, -0.4], [-0.4, -0.3]].map(([from, to], z) => {
          const s = sketch(), at = [[0, 0], [3, from], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x + 9 * z, y, 0))); at.forEach((p, i) => line(s, p, at[(i + 1) % 5]))
          const held = extrude(prof(s), 1).bodies.item(0).faces.toArray().filter((f) => isPlane(f) && f.boundingBox.maxPoint.y < 0.1)
          at[1].move(C.Vector3D.create(0, to - from, 0)); return held.map((f) => f.isValid) })"#,
    );
    assert_eq!(said, json!([[false, false], [false], [true, true]]));
}

/// Fusion takes arcs for one up to 1e-6 cm. What is next to them stays as straight and as round as it was.
#[test]
fn arcs_that_nearly_go_on_leave_their_neighbours_as_they_are() {
    let host = open();
    let said = built(
        &host,
        r#"const wrong = []
        for (const next of ["line", "arc"]) for (const d of [0, 1e-8, 2.1e-8, 1e-7, 5e-7, 9e-7]) for (const moved of [false, true]) for (const taper of next === "line" ? ["", "5 deg", "-5 deg"] : [""]) {
          const s = sketch(), arcs = s.sketchCurves.sketchArcs, R = moved ? 1 : 1 + d, x = moved ? d : 0
          arcs.addByCenterStartSweep(point(0, 0, 0), point(0, -1, 0), Math.PI / 2); arcs.addByCenterStartSweep(point(x, 0, 0), point(x + R, 0, 0), Math.PI / 2)
          if (next === "line") line(s, point(x, R, 0), point(-2, R, 0)); else arcs.addByCenterStartSweep(point(x - 1, R, 0), point(x, R, 0), Math.PI)
          line(s, point(-2, R, 0), point(-2, -1, 0)); line(s, point(-2, -1, 0), point(0, -1, 0))
          const i = root.features.extrudeFeatures.createInput(prof(s), NEW); i.setDistanceExtent(false, value(1)); if (taper) i.taperAngle = value(taper)
          let said = "no profile"
          try {
            const b = root.features.extrudeFeatures.add(i).bodies.item(0), edges = b.edges.toArray()
            said = [b.faces.count, ...new Set(edges.map((e) => CURVE[e.geometry.curveType]))].sort().join()
            if (next === "line") fillet(edges.filter((e) => isLine(e) && ends(e).every((p) => p.z > 0.99 && p.y > 0.5)), 0.1)
          } catch (e) { said = e.message }
          if (said !== "6,Arc3D,Line3D") wrong.push([next, d, moved, taper, said])
          while (design.timeline.count) design.timeline.item(design.timeline.count - 1).entity.deleteMe()
        }
        return wrong"#,
    );
    assert_eq!(said, json!([]));
}

/// The axis of a tapered extrusion points where it went, as measured in Fusion. Mahito 0.1.4 had it point away from
/// the tip, and what was turned about it then has to stay where it is.
#[test]
fn a_pattern_turns_about_a_tapered_face_as_in_fusion() {
    let host = open();
    let ways = built(
        &host,
        r#"
        return [["20 mm", "-10 deg"], ["20 mm", "10 deg"], ["-20 mm", "-10 deg"]].map(([height, taper], n) => {
          const s = sketch(); circle(s, 20 * n, 0, 1); const list = root.features.extrudeFeatures, i = list.createInput(prof(s), NEW)
          i.setOneSideExtent(F.DistanceExtentDefinition.create(value(height)), F.ExtentDirections.PositiveExtentDirection, value(taper))
          const wall = list.add(i).sideFaces.item(0), small = box(20 * n + 4, 0, 20 * n + 5, 1, "3 mm").bodies.item(0)
          const rings = root.features.circularPatternFeatures, turn = rings.createInput(collection([small]), wall); turn.quantity = value("2"); turn.totalAngle = value("90 deg"); rings.add(turn)
          return wall.geometry.axis.z
        })"#,
    );
    assert_eq!(ways, json!([1, 1, -1]));
    let mirrored = r#"
        const list = root.features.mirrorFeatures, up = (b, plane) => list.add(list.createInput(collection([b]), plane)).bodies.item(0).faces.toArray().find((f) => !isPlane(f)).geometry.axis.z
        return [up(rod(0, 6, 1, "20 mm").bodies.item(0), XY), up(rod(0, 6, 1, "20 mm").bodies.item(0), XZ)]"#;
    assert_eq!(built(&open(), mirrored), json!([1, -1]));
    let copies = "return [2, 5, 8].map((n) => Math.round(root.bRepBodies.item(n).boundingBox.minPoint.y))";
    assert_eq!(run(&host, copies), json!([4, 4, -5]));
    let text = host.model().doc.to_json();
    assert!(text.contains("\"forward\": true"));
    let older = Arc::new(Headless::new(Model::new(as_in_0_1_4(&text)).unwrap(), false));
    assert!(older.model().doc.to_json().starts_with("{\n  \"mahito\": 1,"));
    assert_eq!(run(&older, copies), json!([-5, 4, 4]));
}

/// Mahito 0.1.4 turns about a plain rod the way Fusion does, so it can go on with a pattern about one. That of a cone it
/// would turn the other way, also once one that is suppressed is there again.
#[test]
fn only_a_pattern_that_turned_otherwise_needs_the_fifth_format() {
    let about = |wall: &str, angle: &str| {
        format!(
            r#"
            const made = {wall}, face = made.sideFaces.item(0), rings = root.features.circularPatternFeatures
            const turn = rings.createInput(collection([box(4, 0, 5, 1, "3 mm").bodies.item(0)]), face)
            turn.quantity = value("4"); turn.totalAngle = value("{angle}"); const ring = rings.add(turn)"#
        )
    };
    let plain = r#"rod(0, 0, 1, "20 mm")"#;
    let cone = r#"(() => { const s = sketch(); circle(s, 0, 0, 1); const l = root.features.extrudeFeatures, i = l.createInput(prof(s), NEW); i.setDistanceExtent(false, value(1)); i.taperAngle = value("-5 deg"); return l.add(i) })()"#;
    let (asleep, away) = ("ring.timelineObject.isSuppressed = true", "made.timelineObject.isSuppressed = true");
    for (format, script) in [
        (1, about(plain, "360 deg")),
        (1, about(plain, "90 deg")),
        (1, format!("{}; {asleep}", about(plain, "90 deg"))),
        (5, about(cone, "90 deg")),
        // Its copies come in another order.
        (5, about(cone, "360 deg")),
        (5, format!("{}; {asleep}", about(cone, "90 deg"))),
        (5, format!("{}; {asleep}; {away}", about(cone, "90 deg"))),
        (5, format!("{}; {away}", about(cone, "90 deg"))),
    ] {
        let host = open();
        built(&host, &script);
        let text = host.model().doc.to_json();
        assert!(text.starts_with(&format!("{{\n  \"mahito\": {format},")), "{script}: {}", &text[..20]);
    }
}

/// As in Fusion, where a pattern goes about one.
#[test]
fn a_revolve_about_a_round_edge_is_refused() {
    let out = built(
        &open(),
        r#"
        const rim = rod(0, 0, 1, "20 mm").bodies.item(0).edges.item(0), s = sketch(XZ), list = root.features.revolveFeatures; rect(s, 4, 4, 5, 5)
        try { const i = list.createInput(prof(s), rim, NEW); i.setAngleExtent(false, value("90 deg")); list.add(i) } catch (e) { return [e.code, e.message, root.bRepBodies.count] }"#,
    );
    assert_eq!(out[0], "MODEL_ERROR", "{out}");
    assert!(out[1].as_str().is_some_and(|why| why.contains("round edge")) && out[2] == 1, "{out}");
}

/// Before the fifth format a joint on a flat face could be beside the middle that Fusion gives the face.
#[test]
fn an_older_document_keeps_its_joints_on_slanting_faces() {
    let host = open();
    let chamfer = built(
        &host,
        "const part = (draw, h) => { const o = root.occurrences.addNewComponent(C.Matrix3D.create()), c = o.component, s = c.sketches.add(c.xYConstructionPlane)
           draw(s); c.features.extrudeFeatures.addSimple(prof(s), value(h), NEW); return o }
         const a = 50 * Math.PI / 180, at = (x, y) => point(x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a), 0), y = Math.sqrt(3)
         // What a flat at 1 cm leaves of a rod.
         const bar = part((s) => { const arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(point(0, 0, 0), at(1, y), 4 * Math.PI / 3); line(s, arc.endSketchPoint, arc.startSketchPoint) }, '60 mm')
         const top = bar.component.bRepBodies.item(0).edges.toArray().filter(isLine).filter((e) => ends(e).every((p) => p.z > 5.9)), chamfers = bar.component.features.chamferFeatures, cut = chamfers.createInput2()
         cut.chamferEdgeSets.addEqualDistanceChamferEdgeSet(collection(top), value('7 mm'), false); chamfers.add(cut)
         const lid = part((s) => rect(s, -1, -1, 1, 1), '5 mm'), side = (o, up) => F.JointGeometry.createByPlanarFace(o.bRepBodies.item(0).faces.toArray().filter(isPlane).find((f) => up(f.geometry.normal.z)), null, F.JointKeyPointTypes.CenterKeyPoint)
         const joint = root.joints.createInput(side(lid, (z) => z < -0.9), side(bar, (z) => z > 0.1 && z < 0.9)); joint.setAsRigidJointMotion(); root.joints.add(joint)
         const { x, y: b, z } = side(bar, (z) => z > 0.1 && z < 0.9).origin; return [x, b, z]",
    );
    let place = |host: &Arc<Headless>| {
        let said = run(host, "const t = root.occurrences.item(1).transform2.translation; return [t.x, t.y, t.z]");
        said.as_array().unwrap().iter().map(|n| (n.as_f64().unwrap() * 1e4).round() / 1e4).collect::<Vec<_>>()
    };
    // Measured in Fusion.
    assert_eq!(place(&host), [0.3788, 0.4191, 5.7355], "{chamfer}");
    let mut old: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
    assert_eq!(old["mahito"], 5);
    let joint = old["timeline"].as_array_mut().unwrap().last_mut().unwrap();
    for end in ["one", "two"] {
        assert_eq!(joint[end].as_object_mut().unwrap().remove("centred"), Some(json!(true)));
    }
    let old = Document::from_json(&old.to_string()).unwrap();
    let host = Arc::new(Headless::new(Model::new(old).unwrap(), false));
    assert_eq!(place(&host), [0.3238, 0.4774, 5.7261]);
    assert_eq!(run(&host, "return Math.round(root.joints.item(0).geometryOrOriginTwo.origin.z * 1e4)"), json!(57261));
}

/// A document is for an older Mahito too if that has its joints at the same place. Of one that is suppressed that is
/// told as well.
#[test]
fn a_joint_beside_the_middle_takes_the_fifth_format() {
    let format = |draw: &str, and: &str| {
        let host = open();
        built(
            &host,
            &format!(
                "const part = (draw, h) => {{ const o = root.occurrences.addNewComponent(C.Matrix3D.create()), c = o.component, s = c.sketches.add(c.xYConstructionPlane)
                   draw(s); c.features.extrudeFeatures.addSimple(prof(s), value(h), NEW); return o }}
                 const on = part((s) => {{ {draw} }}, '9 mm'), lid = part((s) => rect(s, -1, -1, 1, 1), '5 mm'), side = (o, last) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), 'z', last), null, F.JointKeyPointTypes.CenterKeyPoint)
                 const input = root.joints.createInput(side(lid, false), side(on, true)); input.setAsRigidJointMotion(); const joint = root.joints.add(input); {and}"
            ),
        );
        let doc: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
        doc["mahito"].as_u64().unwrap()
    };
    let sector = "const arc = s.sketchCurves.sketchArcs.addByCenterStartSweep(point(0, 0, 0), point(3, 0, 0), 2.2), side = line(s, arc.endSketchPoint, point(0, 0, 0)); line(s, side.endSketchPoint, arc.startSketchPoint)";
    assert_eq!(format("rect(s, 0, 0, 3, 2)", ""), 1);
    assert_eq!([format(sector, ""), format(sector, "joint.isSuppressed = true")], [5, 5]);
}

/// Fusion has points of its own for what a cut leaves of a free-form face, and its middle is not even that of a circle.
#[test]
fn the_middle_of_a_cut_through_a_loft_is_refused() {
    let host = open();
    built(
        &host,
        "const b = loft([circleAt(0, 2), circleAt(3, 1), circleAt(6, 2)]).bodies.item(0), cut = (s, h) => { const i = root.features.extrudeFeatures.createInput(prof(s), CUT); i.setDistanceExtent(false, value(h)); root.features.extrudeFeatures.add(i) }
         const top = layer(4.4); rect(top, -5, -5, 5, 5); cut(top, '30 mm')",
    );
    let refused = "try { F.JointGeometry.createByPlanarFace(flat(body(), 'z', true), null, F.JointKeyPointTypes.CenterKeyPoint); return 'made' } catch (e) { return `${e.code}: ${e.message.slice(0, 73)}` }";
    let why = json!("NEEDS_FUSION: The middle of a face that is widest at a curve without a formula is not s");
    assert_eq!(built(&host, refused), why);
    built(&host, "const s = sketch(); rect(s, 0.5, -5, 5, 5); extrude(prof(s), '60 mm', CUT)");
    assert_eq!(built(&host, refused), why);
}

/// Before the fifth format Mahito laid out the axes on a face, and on a plane parallel to one, in its own
/// way, and a document of that time has to keep its shape.
#[test]
fn an_older_document_keeps_the_axes_it_had() {
    for (on, x) in [("side", 3.1), ("beside(side)", 3.6), ("beside(beside(side))", 4.1)] {
        let host = open();
        built(
            &host,
            &r#"const side = box(0, 0, 3, 2, "-10 mm").bodies.item(0).faces.toArray().find((f) => f.centroid.x > 2.9)
            const beside = (face) => { const i = root.constructionPlanes.createInput(); i.setByOffset(face, value("5 mm")); return root.constructionPlanes.add(i) }
            const s = root.sketches.addWithoutEdges(ON); circle(s, 0.3, 0.7, 0.1); extrude(prof(s), "2 mm")"#
                .replace("ON", on),
        );
        let pin = |host: &Arc<Headless>| {
            run(
                host,
                "const c = root.bRepBodies.item(1).physicalProperties.centerOfMass; return [c.x, c.y, c.z].map((v) => Math.round(v * 1e6) / 1e6)",
            )
        };
        assert_ne!(pin(&host), json!([x, 0.3, 0.7]), "{on}");
        let mut old: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
        old["mahito"] = json!(1);
        for feature in old["timeline"].as_array_mut().unwrap() {
            feature.as_object_mut().unwrap().remove("frame");
        }
        let old = Document::from_json(&old.to_string()).unwrap();
        let back = Arc::new(Headless::new(Model::new(old.clone()).unwrap(), false));
        assert_eq!(pin(&back), json!([x, 0.3, 0.7]), "{on}");
        assert_eq!(back.model().doc.to_json(), old.to_json());
        assert!(old.to_json().contains("\"mahito\": 1"));
    }
}

/// To the last bit: what lies on a plane parallel to a face was made with the axes of the face, only moved.
#[test]
fn an_older_document_is_the_same_bit_for_bit() {
    let host = open();
    built(
        &host,
        r#"const side = box(1, 1, 4, 3, "20 mm").bodies.item(0).faces.toArray().find((f) => f.centroid.y > 2.9)
        const beside = (from, by) => { const i = root.constructionPlanes.createInput(); i.setByOffset(from, value(by)); return root.constructionPlanes.add(i) }
        for (const on of [side, beside(side, "3 mm"), beside(side, "1.1 mm"), beside(side, "-7.3 mm")]) { const s = root.sketches.addWithoutEdges(on); circle(s, 0.3, 0.7, 0.1); extrude(prof(s), "2 mm") }"#,
    );
    let mut old: Json = serde_json::from_str(&host.model().doc.to_json()).unwrap();
    old["mahito"] = json!(1);
    for feature in old["timeline"].as_array_mut().unwrap() {
        feature.as_object_mut().unwrap().remove("frame");
    }
    let old = Document::from_json(&old.to_string()).unwrap();
    let back = Arc::new(Headless::new(Model::new(old).unwrap(), false));
    let areas = run(
        &back,
        "return root.bRepBodies.toArray().slice(1).map((b) => b.getPhysicalProperties(adsk.fusion.CalculationAccuracy.VeryHighCalculationAccuracy).area)",
    );
    let [first, others @ ..] = &areas.as_array().unwrap()[..] else { panic!("{areas}") };
    assert!(others.len() == 3 && others.iter().all(|area| area == first), "{areas}");
}

/// The first Mahitos cut all a hole meets, so one with a list of bodies needs a format they refuse.
#[test]
fn a_hole_keeps_its_bodies() {
    let host = open();
    let said = built(
        &host,
        r#"
        const low = box(0, 0, 4, 4, "10 mm").bodies.item(0); low.name = "low"
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
        const on = sketch(root.constructionPlanes.add(level)); rect(on, 0, 0, 4, 4)
        const high = extrude(prof(on), "10 mm").bodies.item(0); high.name = "high"
        // Not on the face, where a sketch needs a newer format by itself.
        const top = root.constructionPlanes.createInput(); top.setByOffset(XY, value("20 mm"))
        const s = sketch(root.constructionPlanes.add(top)), holes = root.features.holeFeatures
        const input = holes.createSimpleInput(value("10 mm"))
        input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(2, 2, 2))))
        input.setAllExtent(F.ExtentDirections.PositiveExtentDirection); input.participantBodies = [high]
        const hole = holes.add(input)
        return [...[low, high].map((b) => Number(b.volume.toFixed(6))), hole.participantBodies.toArray().map((b) => b.name)]"#,
    );
    assert_eq!(said, json!([16, 15.214602, ["high"]]));

    let format = |model: &Model| serde_json::from_str::<Json>(&model.doc.to_json()).unwrap()["mahito"].clone();
    let back = |model: &Model| Model::from_outline(&model.outline()).unwrap().0;
    let volumes = |model: &Model| model.bodies().iter().map(|b| b.brep().volume).collect::<Vec<_>>();
    let skips = back(&host.model());
    assert_eq!((format(&skips), volumes(&skips)), (json!(3), volumes(&host.model())));
    assert_eq!(skips.doc.to_json(), host.model().doc.to_json());

    // Suppressed it cuts nothing, and still has to say so for when it does again.
    built(&host, "root.features.holeFeatures.item(0).isSuppressed = true");
    assert_eq!(back(&host.model()).doc.to_json(), host.model().doc.to_json());
    built(&host, "root.features.holeFeatures.item(0).isSuppressed = false");

    // A list of all there are stays a list too.
    built(&host, "root.features.holeFeatures.item(0).deleteMe()");
    built(
        &host,
        r#"
        const s = root.sketches.item(2), input = root.features.holeFeatures.createSimpleInput(value("10 mm"))
        input.setPositionBySketchPoint(s.sketchPoints.item(1)); input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
        input.participantBodies = root.bRepBodies.toArray(); root.features.holeFeatures.add(input)"#,
    );
    assert_eq!(volumes(&host.model()).len(), 2);
    assert_eq!(back(&host.model()).doc.to_json(), host.model().doc.to_json());
}

/// A sketch across a curve lies askew. What is in it is not turned when it comes back into the same plane.
#[test]
fn points_of_a_sketch_across_a_curve_keep_their_numbers() {
    let host = open();
    built(
        &host,
        "const path = sketch(), i = root.constructionPlanes.createInput()
        i.setByDistanceOnPath(turning(path, point(-5, 0, 0), point(-3, 0, 0), Math.PI / 2), value(0.4))
        const on = sketch(root.constructionPlanes.add(i)); for (let k = 1; k < 40; k += 1) circle(on, k / 10, k * 0.7, 0.01)",
    );
    let back = Model::from_outline(&host.model().outline()).unwrap().0;
    assert_eq!(back.doc.to_json(), host.model().doc.to_json());
}

/// Measured in Fusion 2707.1.38: the bodies of a cut are chosen when it is made, those it changes.
#[test]
fn a_cut_keeps_to_the_bodies_it_was_made_on() {
    let plates = r#"
        const low = box(0, 0, 4, 4, "10 mm").bodies.item(0); low.name = "low"
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
        const on = sketch(root.constructionPlanes.add(level)); rect(on, 0, 0, 4, 4)
        const high = extrude(prof(on), "10 mm").bodies.item(0); high.name = "high"
        const s = sketch(flat(high, "z", true)), [x, y] = [2, 2]
        const volumes = () => [low, high].map((b) => Number(b.volume.toFixed(6)))
    "#;
    // Down to the lower plate or short of it, so that it is not changed, then into it.
    let hole = r#"
        const input = root.features.holeFeatures.createSimpleInput(value("10 mm"))
        input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, y, 2))))
        input.setDistanceExtent(value("6 mm"))
        const made = root.features.holeFeatures.add(input)
        const before = volumes()
        made.extentDefinition.distance.expression = "15 mm""#;
    let cut = r#"
        circle(s, ...[s.modelToSketchSpace(point(x, y, 2))].flatMap((p) => [p.x, p.y]), 0.5)
        const made = extrude(smallest(s), "-10 mm", CUT)
        const before = volumes()
        made.extentOne.distance.expression = "-15 mm""#;
    let lofted = r#"
        const depth = root.constructionPlanes.createInput(); depth.setByOffset(XY, value("14 mm"))
        const end = root.constructionPlanes.add(depth), low_s = sketch(end); circle(low_s, x, y, 0.5)
        circle(s, ...[s.modelToSketchSpace(point(x, y, 2))].flatMap((p) => [p.x, p.y]), 0.5)
        const made = loft([smallest(s), prof(low_s)], CUT)
        const before = volumes()
        end.definition.offset.expression = "5 mm""#;
    for (feature, at_first) in [(hole, 15.450109), (cut, 15.214602), (lofted, 15.528761)] {
        let host = open();
        let said = built(&host, &format!("{plates}{feature}\nreturn [before, volumes()]"));
        assert_eq!(said, json!([[16, at_first], [16, 15.214602]]));
        let back = Model::from_outline(&host.model().outline()).unwrap().0;
        assert_eq!(back.doc.to_json(), host.model().doc.to_json());
    }

    // Copies cut what the list holds. One that meets none of it is refused, as by Fusion.
    let row = r#"
        box(6, 0, 10, 4, "20 mm")
        const rows = root.features.rectangularPatternFeatures
        rows.add(rows.createInput(collection([made]), root.xConstructionAxis, value("2"), value("60 mm"), F.PatternDistanceType.SpacingPatternDistanceType))"#;
    refused(&format!("{plates}{hole}{row}"), "MODEL_ERROR", "None of the bodies it keeps to is there");

    // Without a list the copies still take no body that was added after the original.
    let later = r#"
        box(0, 0, 6, 4, "10 mm")
        const s = sketch(); circle(s, 1, 2, 0.5)
        const cut = extrude(prof(s), "10 mm", CUT), rows = root.features.rectangularPatternFeatures
        box(7, 0, 11, 4, "10 mm")
        const row = (count) => rows.add(rows.createInput(collection([cut]), root.xConstructionAxis, value(count), value("40 mm"), F.PatternDistanceType.SpacingPatternDistanceType))"#;
    let host = open();
    let said = built(
        &host,
        &format!("{later}\nrow(\"3\"); return root.bRepBodies.toArray().map((b) => Number(b.volume.toFixed(6)))"),
    );
    assert_eq!(said, json!([22.429204, 16]));
    let onto_it = later.replace("box(7, 0, 11, 4,", "box(0, 6, 4, 10,").replace(
        "root.xConstructionAxis, value(count), value(\"40 mm\")",
        "root.yConstructionAxis, value(count), value(\"60 mm\")",
    );
    refused(&format!("{onto_it}\nrow(\"2\")"), "MODEL_ERROR", "None of the bodies it keeps to is there");

    // A piece cut off a body of the list is still that body, for the copies too.
    let host = open();
    let said = built(
        &host,
        r#"
        box(0, 10, 1, 11, "10 mm"); box(0, 0, 10, 2, "10 mm")
        const s = sketch(); rect(s, 4, -1, 4.5, 3)
        const slot = extrude(prof(s), "10 mm", CUT), rows = root.features.rectangularPatternFeatures
        rows.add(rows.createInput(collection([slot]), root.xConstructionAxis, value("2"), value("-25 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        return root.bRepBodies.toArray().map((b) => Number(b.volume.toFixed(6))).sort((a, b) => a - b)"#,
    );
    assert_eq!(said, json!([1, 3, 4, 11]));

    // A join takes its list too: what it reaches when it gets longer stays apart.
    let host = open();
    let said = built(
        &host,
        r#"
        const low = box(0, 0, 4, 4, "10 mm").bodies.item(0)
        const level = (z) => { const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value(z)); return sketch(root.constructionPlanes.add(input)) }
        const on = level("20 mm"); rect(on, 0, 0, 4, 4)
        const high = extrude(prof(on), "10 mm").bodies.item(0)
        const s = level("25 mm"); circle(s, 2, 2, 1)
        const made = extrude(prof(s), "-10 mm", JOIN)
        made.extentOne.distance.expression = "-18 mm"
        return [Number(low.volume.toFixed(6)), Number(high.volume.toFixed(6)), made.participantBodies.toArray().map((b) => b.name)]"#,
    );
    assert_eq!(said, json!([16, 20.08407, ["Body2"]]));
}

/// Measured in Fusion 2707.1.38: an earlier feature that splits a body after a list named it puts the piece
/// on the list. A piece that was a body of its own when the list was made stays off it.
#[test]
fn a_list_takes_the_pieces_that_are_cut_off_later() {
    // The volume and middle along x of every body.
    let plate = r#"
        const bodies = () => root.bRepBodies.toArray().map((b) => [Number(b.volume.toFixed(6)), Number(((b.boundingBox.minPoint.x + b.boundingBox.maxPoint.x) / 2).toFixed(3))]).sort((a, b) => a[0] - b[0])
        box(20, 0, 21, 1, "10 mm"); box(0, 0, 10, 2, "10 mm")"#;
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        const slot = box(4, -1, 4.5, 3, "5 mm", CUT)
        box(1, 0.5, 2, 1.5, "10 mm", CUT); box(7, 0.5, 8, 1.5, "10 mm", CUT); box(0, 1.6, 10, 1.8, "3 mm", CUT)
        slot.extentOne.distance.expression = "10 mm"
        const split = bodies()
        slot.extentOne.distance.expression = "5 mm"
        const whole = bodies().length
        slot.extentOne.distance.expression = "10 mm"
        return [split, whole, bodies()]"#
        ),
    );
    let split = json!([[1, 20.5], [6.76, 2], [9.67, 7.25]]);
    assert_eq!(said, json!([split, 2, split]));
    assert!(host.model().first_issue().is_none());
    let back = Model::from_outline(&host.model().outline()).unwrap().0;
    assert_eq!(back.doc.to_json(), host.model().doc.to_json());

    // A list that was made while the split was gone takes the piece too when it is back.
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        const slot = box(4, -1, 4.5, 3, "10 mm", CUT)
        slot.extentOne.distance.expression = "5 mm"
        box(0, 1.6, 10, 1.8, "3 mm", CUT)
        slot.extentOne.distance.expression = "10 mm"
        return bodies()"#
        ),
    );
    assert_eq!(said, json!([[1, 20.5], [7.76, 2], [10.67, 7.25]]));

    // A half that was a body of its own stays off the list, however it is worked out again, also when the
    // split goes away in between.
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        const slot = box(4, -1, 4.5, 3, "10 mm", CUT)
        const s = sketch(); rect(s, 0, 1.6, 10, 1.8)
        const input = root.features.extrudeFeatures.createInput(prof(s), CUT); input.setDistanceExtent(false, value("3 mm"))
        input.participantBodies = [root.bRepBodies.toArray().sort((a, b) => b.volume - a.volume)[0]]
        root.features.extrudeFeatures.add(input)
        const made = bodies()
        slot.extentOne.distance.expression = "12 mm"
        const again = bodies()
        slot.extentOne.distance.expression = "5 mm"
        slot.extentOne.distance.expression = "10 mm"
        return [made, again, bodies()]"#
        ),
    );
    let one_half = json!([[1, 20.5], [8, 2], [10.67, 7.25]]);
    assert_eq!(said, json!([one_half, one_half, one_half]));
}

/// Measured in Fusion 2707.1.38: a piece on a list that is not cut off this time stands for the body it was
/// cut from, for as long as that lasts. One that something took away stands for nothing.
#[test]
fn a_piece_that_is_not_cut_off_stands_for_its_body() {
    // A block aside, and a plate that a slot cuts in two.
    let plate = r#"
        const volumes = () => root.bRepBodies.toArray().map((b) => Number(b.volume.toFixed(6))).sort((a, b) => a - b)
        const at = (x) => root.bRepBodies.toArray().find((b) => b.boundingBox.minPoint.x === x)
        const cut = (input, list) => { input.participantBodies = list; return root.features.extrudeFeatures.add(input) }
        const groove = (x0, x1, list) => {
            const s = sketch(); rect(s, x0, 1.6, x1, 1.8)
            const input = root.features.extrudeFeatures.createInput(prof(s), CUT); input.setDistanceExtent(false, value("3 mm"))
            return cut(input, list)
        }
        box(20, 0, 21, 1, "10 mm"); box(0, 0, 10, 2, "10 mm")"#;
    let halves = [(0.0, 4.0, json!([1, 7.76, 11]), 19.26, 19.76), (4.5, 10.0, json!([1, 8, 10.67]), 19.17, 19.67)];
    for (x0, x1, split, shallow, without) in halves {
        let host = open();
        let said = built(
            &host,
            &format!(
                r#"{plate}
            const slot = box(4, -1, 4.5, 3, "10 mm", CUT), made = groove({x0}, {x1}, [at({x0})])
            const depth = slot.extentOne.distance, seen = [volumes()]
            depth.expression = "5 mm"; seen.push(volumes())
            depth.expression = "10 mm"; seen.push(volumes())
            slot.isSuppressed = true; seen.push(volumes())
            slot.isSuppressed = false; seen.push(volumes())
            slot.deleteMe(); seen.push(volumes())
            return [seen, made.participantBodies.toArray().length]"#
            ),
        );
        let (whole, gone) = (json!([1, shallow]), json!([1, without]));
        assert_eq!(said, json!([[split, whole, split, gone, split, gone], 1]));
        assert!(host.model().first_issue().is_none());
    }

    // A piece of a piece, up both steps.
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        const one = box(3, -1, 3.5, 3, "10 mm", CUT), two = box(1, -1, 1.5, 3, "10 mm", CUT), seen = []
        groove(0, 10, [at(0)])
        seen.push(volumes())
        two.extentOne.distance.expression = "5 mm"; seen.push(volumes())
        one.extentOne.distance.expression = "5 mm"; seen.push(volumes())
        return seen"#
        ),
    );
    assert_eq!(said, json!([[1, 1.94, 3, 13], [1, 5.35, 13], [1, 18.46]]));

    // Taken away by a cut, the piece is gone, and what it was cut from stays as it is.
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        box(4, -1, 4.5, 3, "10 mm", CUT)
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
        const s = sketch(root.constructionPlanes.add(level)); rect(s, -1, -1, 4, 3)
        const away = extrude(prof(s), "-5 mm", CUT)
        groove(0, 10, [at(0)])
        away.extentOne.distance.expression = "-10 mm"
        return volumes()"#
        ),
    );
    assert_eq!(said, json!([1, 11]));
    assert_eq!(host.model().first_issue().and_then(|issue| issue.feature.as_deref()), Some("Extrude5"));

    // So is one that a join took into the other.
    let host = open();
    let said = built(
        &host,
        &format!(
            r#"{plate}
        box(4, -1, 4.5, 3, "10 mm", CUT)
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("15 mm"))
        const s = sketch(root.constructionPlanes.add(level)); rect(s, 4, 0, 4.5, 2)
        const filler = extrude(prof(s), "-15 mm", JOIN)
        filler.extentOne.distance.expression = "-2 mm"
        groove(0, 10, [at(0)])
        filler.extentOne.distance.expression = "-15 mm"
        return volumes()"#
        ),
    );
    assert_eq!(said, json!([1, 20.5]));
    assert_eq!(host.model().first_issue().and_then(|issue| issue.feature.as_deref()), Some("Extrude5"));

    // Holes, joins and intersections go by the same list: while the slot is shallow they take the plate.
    let hole = r#"
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
        const s = sketch(root.constructionPlanes.add(level)), input = root.features.holeFeatures.createSimpleInput(value("10 mm"))
        input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(2, 1, 1))))
        input.setAllExtent(F.ExtentDirections.PositiveExtentDirection); input.participantBodies = [at(0)]
        root.features.holeFeatures.add(input)"#;
    let join = r#"
        const level = root.constructionPlanes.createInput(); level.setByOffset(XY, value("10 mm"))
        const s = sketch(root.constructionPlanes.add(level)); circle(s, 2, 1, 0.5)
        const input = root.features.extrudeFeatures.createInput(prof(s), JOIN); input.setDistanceExtent(false, value("10 mm"))
        cut(input, [at(0)])"#;
    let intersect = r#"
        const s = sketch(); rect(s, -1, -1, 8, 3)
        const input = root.features.extrudeFeatures.createInput(prof(s), INTERSECT); input.setDistanceExtent(false, value("10 mm"))
        cut(input, [at(0)])"#;
    for (feature, split, shallow) in [
        (hole, json!([1, 7.214602, 11]), 18.714602),
        (join, json!([1, 8.785398, 11]), 20.285398),
        (intersect, json!([1, 8, 11]), 15.5),
    ] {
        let host = open();
        let said = built(
            &host,
            &format!(
                r#"{plate}
            const slot = box(4, -1, 4.5, 3, "10 mm", CUT){feature}
            const before = volumes()
            slot.extentOne.distance.expression = "5 mm"
            return [before, volumes()]"#
            ),
        );
        assert_eq!(said, json!([split, [1, shallow]]));
        assert!(host.model().first_issue().is_none());
    }
}

/// The volume of every body and what it is called, and the bodies that a feature keeps to.
const TOLD: &str = r#"
    const volumes = () => root.bRepBodies.toArray().map((b) => Number(b.volume.toFixed(4)))
    const list = (f) => f.participantBodies.toArray().map((b) => b.name)
    const level = (z) => { const input = root.constructionPlanes.createInput(); input.setByOffset(XY, value(z)); return sketch(root.constructionPlanes.add(input)) }
    const cut = (s, distance, bodies) => {
        const input = root.features.extrudeFeatures.createInput(smallest(s), CUT); input.setDistanceExtent(false, value(distance))
        if (bodies) input.participantBodies = bodies
        return root.features.extrudeFeatures.add(input)
    }
    const at = (x) => root.bRepBodies.toArray().find((b) => Math.abs(b.boundingBox.minPoint.x - x) < 1e-6)
"#;

/// Measured in Fusion 2707.1.38: the bodies given or chosen when a feature is made stay its list, whatever they
/// are and whatever it reaches later.
#[test]
fn a_list_of_bodies_stands() {
    let told = |script: &str| {
        let host = open();
        let said = built(&host, &format!("{TOLD}{script}"));
        assert!(host.model().first_issue().is_none());
        // It is the same after a change is taken back, and read from its text or an outline.
        let model = host.model();
        let volumes = |model: &Model| model.bodies().iter().map(|b| b.brep().volume).collect::<Vec<_>>();
        let read = Model::new(Document::from_json(&model.doc.to_json()).unwrap()).unwrap();
        assert_eq!((volumes(&read), read.doc.to_json()), (volumes(&model), model.doc.to_json()));
        assert_eq!(volumes(&Model::from_outline(&model.outline()).unwrap().0), volumes(&model));
        said
    };
    // A body that is suppressed when a cut is made is not on its list, whether that was given or not.
    for given in ["", ", [high.bodies.item(0)]"] {
        let said = told(&format!(
            r#"
            const low = box(0, 0, 4, 4, "10 mm"), high = box(6, 0, 10, 4, "10 mm")
            low.isSuppressed = true
            const s = sketch(); rect(s, 1, 1, 9, 2)
            const made = cut(s, "10 mm"{given}), before = volumes()
            low.isSuppressed = false
            return [before, volumes(), list(made)]"#
        ));
        assert_eq!(said, json!([[13], [16, 13], ["Body2"]]));
    }

    // A list of all there are is one too, also when the cut does not reach them all.
    for (given, first) in [(", [low, high]", "-5 mm"), ("", "-15 mm")] {
        let said = told(&format!(
            r#"
            const low = box(0, 0, 4, 4, "10 mm").bodies.item(0), on = level("10 mm"); rect(on, 0, 0, 4, 4)
            const high = extrude(prof(on), "10 mm").bodies.item(0), s = level("20 mm"); circle(s, 2, 2, 0.5)
            const made = cut(s, "{first}"{given})
            made.extentOne.distance.expression = "-5 mm"
            const before = [volumes(), list(made)]
            made.extentOne.distance.expression = "-15 mm"
            return [before, [volumes(), list(made)]]"#
        ));
        let both = ["Body1", "Body2"];
        assert_eq!(said, json!([[[16, 15.6073], both], [[15.6073, 15.2146], both]]));
    }

    // A join that met nothing keeps to nothing, and stays a body of its own. So do its copies.
    let pin = r#"
        box(0, 0, 4, 4, "10 mm"); box(8, 0, 9, 1, "10 mm")
        const s = level("30 mm"); circle(s, 2, 2, 1)
        const made = extrude(prof(s), "-10 mm", JOIN)"#;
    let said = told(&format!("{pin}\nmade.extentOne.distance.expression = '-25 mm'\nreturn [volumes(), list(made)]"));
    assert_eq!(said, json!([[16, 1, 7.854], []]));
    let said = told(&format!(
        r#"{pin}
        const rows = root.features.rectangularPatternFeatures
        rows.add(rows.createInput(collection([made]), root.zConstructionAxis, value("2"), value("-15 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        return volumes().map((v) => Number((v / 0.8).toFixed(3)))"#
    ));
    assert_eq!(said, json!([20, 1.25, 3.927, 3.927]));

    // An empty list is the same as none: the join takes what it touches.
    let said = told(
        r#"
        box(0, 0, 4, 4, "10 mm"); box(8, 0, 9, 1, "10 mm")
        const s = sketch(); circle(s, 2, 2, 1)
        const input = root.features.extrudeFeatures.createInput(prof(s), JOIN); input.setDistanceExtent(false, value("20 mm")); input.participantBodies = []
        const made = root.features.extrudeFeatures.add(input)
        return [volumes(), list(made)]"#,
    );
    assert_eq!(said, json!([[19.1416, 1], ["Body1"]]));

    // Two slots in one cut, of which only one goes through at first. A piece of the half that a groove was not
    // given stays off its list, and one of the half that it was given is on it.
    let slots = |half: &str| {
        format!(
            r#"
            box(20, 0, 21, 1, "10 mm"); box(0, 0, 10, 2, "10 mm"); box(0, 0, 3, 2, "13 mm", JOIN)
            const s = sketch(); rect(s, 4, -1, 4.5, 3); rect(s, 2, -1, 2.5, 3)
            const slots = extrude(collection(s.profiles.toArray()), "10 mm", CUT)
            const g = sketch(); rect(g, 0, 1.6, 10, 1.8)
            const made = cut(g, "3 mm", [at({half})]), seen = [volumes()]
            slots.extentOne.distance.expression = "13 mm"; seen.push(volumes())
            slots.extentOne.distance.expression = "10 mm"; seen.push(volumes())
            return seen.map((v) => v.sort((a, b) => a - b))"#
        )
    };
    let (once, apart) = (json!([1, 8.8, 10.67]), json!([1, 3.3, 5.2, 10.67]));
    assert_eq!(told(&slots("4.5")), json!([once, apart, once]));
    // Only what is above holds what Fusion measured.
    let (once, apart) = (json!([1, 8.59, 11]), json!([1, 3.21, 5.08, 11]));
    assert_eq!(told(&slots("0")), json!([once, apart, once]));
}

/// Measured in Fusion 2707.1.38, but for the halves: where a body is copied along with what was done to it, that
/// is done to its copy. Other bodies on the list are taken by every copy.
#[test]
fn a_copy_takes_the_copies_of_the_bodies_on_the_list() {
    let copies = r#"
        const row = (features, distance, count = "2") => {
            const rows = root.features.rectangularPatternFeatures
            return rows.add(rows.createInput(collection(features), root.xConstructionAxis, value(count), value(distance), F.PatternDistanceType.SpacingPatternDistanceType))
        }
        const mirror = (features) => { const all = root.features.mirrorFeatures; return all.add(all.createInput(collection(features), YZ)) }
        const aside = () => box(0, 20, 4, 24, "10 mm"), plate = () => box(0, 0, 4, 4, "10 mm"), hole = () => box(1, 1, 2, 2, "10 mm", CUT)
        // A plate that a slot cuts in two, and a groove in one half.
        const halves = (x) => {
            const all = [box(1, 0, 11, 2, "10 mm"), box(5, -1, 5.5, 3, "10 mm", CUT)], s = sketch()
            rect(s, 1, 1.6, 11, 1.8)
            return [...all, cut(s, "3 mm", [at(x)])]
        }
    "#;
    for (script, volumes) in [
        (r#"aside(); row([plate(), hole()], "60 mm")"#, json!([16, 15, 15])),
        // The copy of the hole is over the first plate too, and does not cut it.
        (r#"aside(); row([plate(), hole()], "20 mm")"#, json!([16, 15, 15])),
        (r#"aside(); row([plate(), box(1, 1, 2, 2, "20 mm", JOIN)], "60 mm")"#, json!([16, 17, 17])),
        (r#"aside(); row([plate(), box(1, 1, 2, 2, "20 mm", JOIN)], "20 mm")"#, json!([16, 17, 17])),
        (
            r#"const it = [box(1, 0, 4, 4, "10 mm"), box(2, 1, 3, 2, "10 mm", CUT)]; aside(); mirror(it)"#,
            json!([11, 16, 11]),
        ),
        (r#"aside(); mirror([row([plate(), hole()], "60 mm")])"#, json!([16, 15, 15, 15])),
        // A bar beside the plates, which the first and the copy cut.
        (
            r#"box(0, 4.5, 20, 6, "10 mm"); row([plate(), box(1, 1, 2, 5.5, "10 mm", CUT)], "60 mm")"#,
            json!([28, 13, 13]),
        ),
        // A block where the copy lands that was not there yet.
        (
            r#"aside(); const it = [plate(), hole()]; box(6, 0, 10, 4, "10 mm"); row(it, "60 mm")"#,
            json!([16, 15, 16, 15]),
        ),
        (r#"row([box(0, 0, 2, 2, "10 mm"), box(2, 0, 4, 2, "10 mm")], "60 mm")"#, json!([4, 4, 4, 4])),
        // Whatever order they are picked in.
        (r#"aside(); row([plate(), hole()].reverse(), "20 mm")"#, json!([16, 15, 15])),
        (r#"aside(); row(halves(1), "200 mm", "3")"#, json!([16, 11, 7.76, 11, 11, 7.76, 7.76])),
        (r#"aside(); row(halves(5.5), "200 mm")"#, json!([16, 10.67, 8, 10.67, 8])),
        (r#"aside(); const it = halves(5.5); mirror([row(it, "200 mm")])"#, json!([16, 10.67, 8, 10.67, 8, 10.67, 8])),
    ] {
        let host = open();
        assert_eq!(built(&host, &format!("{TOLD}{copies}{script}; return volumes()")), volumes, "{script}");
        let was = host.model().doc.to_json();
        let read = Model::new(Document::from_json(&was).unwrap()).unwrap();
        for again in [read, Model::from_outline(&host.model().outline()).unwrap().0] {
            assert_eq!(again.doc.to_json().lines().zip(was.lines()).find(|(a, b)| a != b), None, "{script}");
        }
    }
}

/// A body on a list can be away while it is suppressed. The list has it again with the body.
#[test]
fn a_list_keeps_a_body_that_is_suppressed() {
    let host = open();
    built(
        &host,
        &format!(
            r#"{TOLD}
        const low = box(0, 0, 4, 4, "10 mm"); box(6, 0, 10, 4, "10 mm")
        const s = sketch(); rect(s, 1, 1, 9, 2)
        cut(s, "10 mm", [low.bodies.item(0)]).isSuppressed = true
        low.isSuppressed = true"#
        ),
    );
    let back = Model::from_outline(&host.model().outline()).unwrap().0;
    let host = Arc::new(Headless::new(back, false));
    let said = built(
        &host,
        &format!(
            "{TOLD}for (const i of [2, 0]) root.features.extrudeFeatures.item(i).isSuppressed = false\nreturn volumes()"
        ),
    );
    assert_eq!(said, json!([13, 16]));
    // With the feature it is from it goes for good, and the cut has nothing left to do.
    built(&host, "root.features.extrudeFeatures.item(0).deleteMe()");
    assert_eq!(host.model().first_issue().and_then(|issue| issue.feature.as_deref()), Some("Extrude3"));
}

/// Up to 0.1.3 only an extrusion, revolution or sweep that was given bodies had a list. Without one a feature
/// takes all it meets, every time it is worked out, and so do its copies.
#[test]
fn an_older_document_keeps_its_shape() {
    let host = open();
    built(
        &host,
        &format!(
            r#"{TOLD}
        box(0, 0, 4, 4, "10 mm"); const on = level("10 mm"); rect(on, 0, 0, 4, 4)
        extrude(prof(on), "10 mm"); const s = level("20 mm"); circle(s, 2, 2, 0.5)
        const made = cut(s, "-5 mm"); box(5, 0, 9, 4, "20 mm"); box(11, 0, 15, 4, "10 mm")
        const rows = root.features.rectangularPatternFeatures
        rows.add(rows.createInput(collection([made]), YZ, value("2"), value("1 mm"), F.PatternDistanceType.SpacingPatternDistanceType))"#
        )
        .replace("collection([made]), YZ, value(\"2\"), value(\"1 mm\")", "collection([made]), root.xConstructionAxis, value(\"2\"), value(\"1 mm\")"),
    );
    let mut doc = host.model().doc;
    doc.timeline.iter_mut().filter_map(|f| f.what.participants_mut()).for_each(|bodies| *bodies = None);
    let text = doc.to_json();
    assert!(text.starts_with("{\n  \"mahito\": 1,"));
    let host = Arc::new(Headless::new(Model::new(Document::from_json(&text).unwrap()).unwrap(), false));
    assert_eq!(host.model().doc.to_json(), text);
    let said = built(
        &host,
        &format!(
            r#"{TOLD}
        const f = root.features.extrudeFeatures.item(2), row = root.features.rectangularPatternFeatures.item(0)
        f.extentOne.distance.expression = "-15 mm"; row.distanceOne.expression = "50 mm"
        return volumes()"#
        ),
    );
    assert_eq!(said, json!([15.6073, 15.2146, 30.8219, 16]));
    assert!(host.model().doc.timeline.iter().all(|f| f.what.participants().is_none()));
}

/// Measured in Fusion 2707.1.38: copies of one new body that touch each other stay bodies of their own. Up to
/// 0.1.3 they were one, and what names that body must not take one of the copies for it.
#[test]
fn an_older_document_says_what_named_copies_that_touch() {
    let row = r#"
        const rows = root.features.rectangularPatternFeatures
        const row = (features) => rows.add(rows.createInput(collection(features), root.xConstructionAxis, value("3"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        const block = box(0, 0, 2, 2, "10 mm"); row([block]); box(10, 0, 11, 1, "10 mm")
        const s = sketch(); rect(s, 0, 0.5, 12, 0.7)"#;
    let combine = r#"
        const all = root.features.combineFeatures, input = all.createInput(at(2), collection([at(10)])); input.operation = CUT; all.add(input)"#;
    let copy = r#"
        rows.add(rows.createInput(collection([at(2)]), root.yConstructionAxis, value("2"), value("50 mm"), F.PatternDistanceType.SpacingPatternDistanceType))"#;
    let shell = r#"
        const input = root.features.shellFeatures.createInput(collection([at(2)])); input.insideThickness = value("1 mm")
        root.features.shellFeatures.add(input)"#;
    for named in ["cut(s, '10 mm', [at(2)])", "cut(s, '10 mm', [at(2), at(10)])", combine, copy, shell] {
        let host = open();
        built(&host, &format!("{TOLD}{row}\n{named}"));
        assert!(host.model().first_issue().is_none());
        let text = host.model().doc.to_json();
        assert!(text.starts_with("{\n  \"mahito\": 3,"));
        // What this Mahito wrote reads back as it is.
        let read = Model::new(Document::from_json(&text).unwrap()).unwrap();
        assert_eq!((read.first_issue(), read.doc.to_json()), (None, text));

        // The first that touches had the id of the one that they were.
        let mut doc = host.model().doc;
        doc.touching.clear();
        let mut asleep = doc.clone();
        let read = Model::new(doc).unwrap();
        let issue = read.first_issue().expect(named);
        assert!(issue.message.starts_with("'Body2' was several copies that touch each other"), "{named}: {issue}");
        assert_eq!(read.bodies().iter().filter(|b| b.brep().volume > 3.9999).count(), 3, "{named}");
        assert_eq!(read.bodies().len(), 4, "{named}");
        // And it still says so when it is read again.
        let again = Model::new(Document::from_json(&read.doc.to_json()).unwrap()).unwrap();
        assert_eq!((again.first_issue(), again.doc.to_json()), (Some(issue), read.doc.to_json()));

        // Also if the pattern was suppressed, and is not any more.
        asleep.timeline[2].suppressed = true;
        let mut woken = Model::new(asleep).unwrap();
        let wake = |doc: &mut Document| {
            doc.timeline[2].suppressed = false;
            Ok(())
        };
        woken.change(2, wake).unwrap();
        assert_eq!(woken.first_issue(), Some(issue), "{named}");
    }
}

/// A document can be edited by hand, and then two pieces can each say that they were cut from the other.
#[test]
fn pieces_that_are_cut_from_each_other_do_not_hang() {
    let host = open();
    built(
        &host,
        &format!(
            r#"{TOLD}
        box(20, 0, 21, 1, "10 mm"); box(0, 0, 10, 2, "10 mm"); box(4, -1, 4.5, 3, "10 mm", CUT)
        const s = sketch(); rect(s, 0, 1.6, 10, 1.8); cut(s, "3 mm", [at(0)])"#
        ),
    );
    let text = host.model().doc.to_json();
    let mut json: Json = serde_json::from_str(&text).unwrap();
    let splits = json["splits"].as_object_mut().unwrap();
    let mut pieces = splits["f6 f4:0 0"].clone();
    pieces.as_array_mut().unwrap().reverse();
    splits.insert("f6 f6:0 0".into(), pieces);
    let host = Arc::new(Headless::new(Model::new(Document::from_json(&json.to_string()).unwrap()).unwrap(), false));
    built(&host, "root.features.extrudeFeatures.item(2).deleteMe()");
    assert_eq!(host.model().bodies().len(), 2);
}

/// How Fusion 2707.1.38 numbers them: the threads of holes count along.
#[test]
fn the_threads_of_holes_count_along() {
    let host = open();
    let said = built(
        &host,
        r#"
        box(0, 0, 9, 3, "20 mm"); const pin = rod(20, 0, 0.5, "30 mm")
        const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
        const tap = (x) => {
          const input = holes.createSimpleInput(value("8.5 mm")); input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, 1.5, 2))))
          input.setDistanceExtent(value("15 mm")); input.setToTappedHole(screw("M10x1.5", "6H", true)); return holes.add(input)
        }
        const made = [1.5, 4.5, 7.5].map(tap), own = thread(pin.sideFaces.item(0), screw("M10x1.5", "6g", false))
        const names = made.map((h) => h.thread.name)
        made[0].deleteMe(); made[1].tappedHoleInfo.redefine(false, true, "ISO Metric profile", "M10x1", "6H", true)
        return { names, own: own.name, still: made[1].thread.name }"#,
    );
    assert_eq!(said["names"], json!(["Hole1-Thread1", "Hole2-Thread2", "Hole3-Thread3"]));
    assert_eq!((&said["own"], &said["still"]), (&json!("Thread4"), &json!("Hole2-Thread2")));
}

/// The numbers Fusion 2707.1.38 gives the dimensions of a tapped hole: those of the hole without a
/// thread, and always two more.
#[test]
fn a_tapped_hole_takes_two_more_dimensions() {
    let said = built(
        &open(),
        r#"
        box(0, 0, 9, 9, "20 mm"); const s = sketch(flat(body(), "z", true)), holes = root.features.holeFeatures
        const plain = () => holes.createSimpleInput(value("8.5 mm")), bored = () => holes.createCounterboreInput(value("8.5 mm"), value("16 mm"), value("5 mm"))
        const sunk = () => holes.createCountersinkInput(value("8.5 mm"), value("16 mm"), value("90 deg"))
        const all = () => design.allParameters.toArray().map((p) => Number(p.name.slice(1)))
        const made = (input, x, deep, thread) => {
          const before = Math.max(...all()); input.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(x, thread === undefined ? 2 : 6, 2))))
          if (deep) input.setDistanceExtent(value("16 mm")); else input.setAllExtent(F.ExtentDirections.PositiveExtentDirection)
          if (thread !== undefined) input.setToTappedHole(screw("M10x1.5", "6H", true))
          if (thread === "full") input.isFullLength = true
          const hole = holes.add(input), own = design.allParameters.toArray().filter((p) => p.createdBy.name === hole.name)
          // It shows all the numbers it uses up, and a plane does not.
          const next = box(20, 0, 21, 1, "10 mm").extentOne.distance
          return [Object.fromEntries(own.map((p) => [p.role, Number(p.name.slice(1)) - before])), Number(next.name.slice(1)) - before]
        }
        return [made(plain(), 1, true), made(plain(), 1, true, ""), made(plain(), 3, false, ""), made(plain(), 4.5, true, "full"), made(bored(), 6, true, ""), made(sunk(), 8, true, "")]"#,
    );
    let wanted = json!([
        [{ "HoleDepth": 1, "HoleDiameter": 2, "TipAngle": 3 }, 4],
        [{ "HoleDepth": 1, "HoleDiameter": 2, "TipAngle": 3, "ThreadOffset": 4, "ThreadDepth": 5 }, 6],
        [{ "HoleDiameter": 1, "TipAngle": 2, "ThreadOffset": 3, "ThreadDepth": 4 }, 5],
        [{ "HoleDepth": 1, "HoleDiameter": 2, "TipAngle": 3 }, 6],
        [{ "HoleDepth": 1, "HoleDiameter": 2, "TipAngle": 3, "CBDepth": 4, "CBDiameter": 5, "ThreadOffset": 6, "ThreadDepth": 7 }, 8],
        [{ "HoleDepth": 1, "HoleDiameter": 2, "TipAngle": 3, "CSDiameter": 4, "CSAngle": 5, "ThreadOffset": 6, "ThreadDepth": 7 }, 8],
    ]);
    assert_eq!(said, wanted);
}

/// The round edges of a rod with a hole and a flat, made longer at its top and at its foot by the outline of that
/// end: their height, radius and normal in Fusion 2707.1.38.
#[test]
fn a_rod_that_grows_keeps_the_ways_of_its_edges() {
    let edges = built(
        &open(),
        r#"
        const grown = (x, top) => {
          rod(x, 0, 1, "20 mm"); rod(x, 0, 0.4, "20 mm", CUT); box(x + 0.6, -2, x + 2, 2, "20 mm", CUT)
          const last = () => body(root.bRepBodies.count - 1), s = sketch(flat(last(), "z", top))
          extrude(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], "3 mm", JOIN)
          const round = last().edges.toArray().filter((e) => !isLine(e)).map((e) => e.geometry)
          return round.map((c) => [c.center.z, c.radius, c.normal.z].map((v) => Number(v.toFixed(4)))).sort((a, b) => a[0] - b[0] || a[1] - b[1])
        }
        return [grown(0, true), grown(10, false)]"#,
    );
    let wanted = json!([
        [[0, 0.4, 1], [0, 1, 1], [2.3, 0.4, -1], [2.3, 1, 1]],
        [[-0.3, 0.4, 1], [-0.3, 1, -1], [2, 0.4, -1], [2, 1, 1]],
    ]);
    assert_eq!(edges, wanted);
}

/// So do these, measured in Fusion with a box after each. A row has room for a second one between its numbers.
#[test]
fn mirrors_planes_and_patterns_use_up_dimensions() {
    let host = open();
    let said = built(
        &host,
        r#"
        const last = () => Number(box(40, 0, 41, 1, "10 mm").extentOne.distance.name.slice(1)), one = rod(5, 5, 1, "10 mm")
        const f = root.features, mirrors = f.mirrorFeatures, rings = f.circularPatternFeatures, rows = f.rectangularPatternFeatures, planes = root.constructionPlanes
        const took = (make) => { const from = last(), made = make(), own = design.allParameters.toArray().filter((p) => made && p.createdBy.name === made.name); return [last() - from - 2, Object.fromEntries(own.map((p) => [p.role, Number(p.name.slice(1)) - from - 1]))] }
        const row = (second) => () => { const i = rows.createInput(collection([one]), root.xConstructionAxis, value("2"), value("50 mm"), F.PatternDistanceType.SpacingPatternDistanceType); if (second) i.setDirectionTwo(root.yConstructionAxis, value("2"), value("50 mm")); return rows.add(i) }
        return [
          took(() => mirrors.add(mirrors.createInput(collection([one]), XZ))), took(() => mirrors.add(mirrors.createInput(collection([one.bodies.item(0)]), YZ))),
          took(() => { const i = planes.createInput(); i.setByOffset(XY, value("5 mm")); planes.add(i) }),
          took(() => { const i = rings.createInput(collection([one]), root.zConstructionAxis); i.quantity = value("3"); return rings.add(i) }), took(row(false)), took(row(true)),
          mirrors.add(mirrors.createInput(collection([one]), XY)).name]"#,
    );
    let all = json!({ "countU": 1, "CountV": 2, "uSpaceDistance": 3, "vSpaceDistance": 4 });
    let wanted = json!([
        [2, {}],
        [2, {}],
        [2, {}],
        [2, { "countU": 1, "TotalAngle": 2 }],
        [4, { "countU": 1, "uSpaceDistance": 3 }],
        [4, all],
        "Mirror3",
    ]);
    assert_eq!(said, wanted);
    // Read again without the count, it goes on after the mirror at its end.
    let model = host.model();
    let (back, _) = Model::from_outline(&model.outline()).unwrap();
    assert_eq!(back.doc.counters["d"], model.doc.counters["d"]);
}

/// What a thread cannot be is said before anything is made, with what there is instead.
#[test]
fn a_thread_says_what_there_is() {
    let says = built(
        &open(),
        r#"
        const shaft = rod(0, 0, 0.5, "30 mm"), on = shaft.sideFaces.item(0), out = [], m10 = screw("M10x1.5", "6g", false)
        const no = (make) => { try { make(); out.push("nothing") } catch (e) { out.push(`${e.code}: ${e.message}`) } }
        no(() => F.ThreadInfo.create(false, false, "Whitworth", "1/4", "", true))
        no(() => screw("M10x1.12", "6g", false))
        no(() => screw("M10x1.5", "5g6g", false))
        no(() => F.ThreadInfo.create(true, true, "ISO Metric profile", "M10x1.5", "6H", true))
        no(() => { const input = root.features.threadFeatures.createInput(on, m10); input.isModeled = true })
        no(() => thread(on, screw("M10x1.5", "6H", true)))
        no(() => thread(shaft.endFaces.item(0), m10))
        no(() => thread(on, m10, "25 mm", "6 mm"))
        no(() => { const input = root.features.threadFeatures.createInput(on, m10); input.isFullLength = false; root.features.threadFeatures.add(input) })
        return [...out, root.features.threadFeatures.count]"#,
    );
    let wanted = [
        "NEEDS_FUSION: Mahito has no threads of the type 'Whitworth'. It has ISO Metric profile and ANSI Unified Screw Threads.",
        "NEEDS_FUSION: Mahito has no thread 'M10x1.12' of the type 'ISO Metric profile'. Of that size it has M10x1.5, M10x1.25, M10x1, M10x0.75.",
        "MODEL_ERROR: There is no class '5g6g' for M10x1.5 on a shaft, only 4g6g, 6g.",
        "NEEDS_FUSION: A tapered thread",
        "NEEDS_FUSION: A modelled thread",
        "MODEL_ERROR: Thread1: That face is a shaft, and the thread is one for a hole.",
        "TYPE_ERROR: adsk.fusion.ThreadFeatures.createInput: inputCylindricalFaces must be a cylindrical face",
        "MODEL_ERROR: Thread1: The thread ends at 31 mm, and what it is on at 30 mm.",
        "MODEL_ERROR: The ThreadFeatureInput has no threadLength yet.",
    ];
    for (i, wanted) in wanted.into_iter().enumerate() {
        assert!(says[i].as_str().unwrap().starts_with(wanted), "{} is not {wanted}", says[i]);
    }
    assert_eq!(says[wanted.len()], 0);
}

/// `ma pull` gives ids to components by their order, whatever they are called.
#[test]
fn a_new_component_after_a_pull_is_one_of_its_own() {
    let add = |name: &str| {
        format!(
            "const own = root.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component; own.name = '{name}'
            return root.occurrences.toArray().map((o) => o.component.name)"
        )
    };
    let host = open();
    for name in ["lid", "cup"] {
        built(&host, &add(name));
    }
    let back = Arc::new(Headless::new(Model::from_outline(&host.model().outline()).unwrap().0, false));
    assert_eq!(built(&back, &add("foot")), json!(["lid", "cup", "foot"]));
}

/// Joints of every kind are numbered together, and are named after what they do until they get a name, as in Fusion.
#[test]
fn a_joint_is_named_by_its_motion_unless_it_has_a_name() {
    let host = open();
    let said = built(
        &host,
        r#"const part = (x) => {
          const place = C.Matrix3D.create(); place.translation = vector(x, 0, 0)
          const o = root.occurrences.addNewComponent(place), s = o.component.sketches.add(o.component.xYConstructionPlane)
          circle(s, 0, 0, 1); o.component.features.extrudeFeatures.addSimple(prof(s), value(1), NEW)
          return o
        }
        const rim = (o) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.item(0), F.JointKeyPointTypes.CenterKeyPoint)
        const post = part(0), turn = (x) => {
          const input = root.joints.createInput(rim(part(x)), rim(post))
          input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection)
          return root.joints.add(input)
        }
        const one = turn(5), hinge = turn(10); hinge.name = "hinge"
        for (const joint of [one, hinge]) { joint.timelineObject.rollTo(true); joint.setAsRigidJointMotion(); design.timeline.moveToEnd() }
        return root.joints.toArray().map((joint) => joint.name)"#,
    );
    assert_eq!(said, json!(["Rigid 1", "hinge"]));

    // One that an older version left with the name of what it did before counts too.
    let old = host.model().doc.to_json().replace("Rigid 1", "Revolute 2");
    let old = Model::new(Document::from_json(&old).unwrap()).unwrap();
    let back = Arc::new(Headless::new(Model::from_outline(&old.outline()).unwrap().0, false));
    let said = built(
        &back,
        r#"const rim = (o) => F.JointGeometry.createByCurve(o.bRepBodies.item(0).edges.item(0), F.JointKeyPointTypes.CenterKeyPoint)
        const [post, other] = root.occurrences.toArray(), copy = root.occurrences.addExistingComponent(other.component, C.Matrix3D.create())
        copy.isGroundToParent = false
        const input = root.joints.createInput(rim(copy), rim(post))
        input.setAsRevoluteJointMotion(F.JointDirections.ZAxisJointDirection)
        return root.joints.add(input).name"#,
    );
    assert_eq!(said, json!("Revolute 3"));
}

/// A rod that cuts 1 µm deep, where only some divisions of it have a corner.
#[test]
fn a_mesh_is_not_written_without_a_feature() {
    let host = open();
    let out = built(
        &host,
        r#"
        const s = sketch(), a = Math.PI / 36, at = (x, y) => point(x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a), 0)
        const corners = [at(0.9999, -1), at(3, -1), at(3, 1), at(0.9999, 1)]
        corners.forEach((p, i) => line(s, p, corners[(i + 1) % 4]))
        extrude(prof(s), 1)
        rod(0, 0, 1, 1, CUT)
        const list = design.exportManager
        return ["High", "Medium", "Low"].map((name) => {
          const options = list.createSTLExportOptions(root, `mahito-graze-${name}.stl`)
          options.meshRefinement = F.MeshRefinementSettings[`MeshRefinement${name}`]
          try { return list.execute(options) } catch (e) { return e.message }
        })"#,
    );
    assert_eq!(out[1], true);
    for (said, name) in [(&out[0], "High"), (&out[2], "Low")] {
        let said = said.as_str().unwrap_or_default();
        assert!(said.starts_with(&format!("With MeshRefinement{name}, Extrude2: ")), "{said}");
    }
    let file = |name| std::env::temp_dir().join(format!("mahito-graze-{name}.stl"));
    assert_eq!(["High", "Medium", "Low"].map(|name| file(name).exists()), [false, true, false]);
    std::fs::remove_file(file("Medium")).unwrap();
}

/// Builders for the same cut in any component, and an export of each of a list at the finest.
const GRAZE: &str = r#"
const a = Math.PI / 36, at = (x, y) => point(x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a), 0)
const part = (into = root) => into.occurrences.addNewComponent(C.Matrix3D.create())
const lines = (s, p) => p.forEach((q, i) => line(s, q, p[(i + 1) % p.length]))
const push = (c, draw, op, plane = c.xYConstructionPlane) => {
  const s = c.sketches.add(plane)
  draw(s)
  const largest = s.profiles.toArray().sort((p, q) => area(q) - area(p))[0]
  const input = c.features.extrudeFeatures.createInput(largest, op)
  input.setDistanceExtent(false, value(1))
  c.features.extrudeFeatures.add(input)
}
const block = (c) => push(c, (s) => lines(s, [at(0.9999, -1), at(3, -1), at(3, 1), at(0.9999, 1)]), NEW)
const graze = (c, plane) => push(c, (s) => circle(s, 0, 0, 1), CUT, plane)
const written = (name, list) => list.map((what, i) => {
  const options = design.exportManager.createSTLExportOptions(what, `mahito-${name}-${i}.stl`)
  options.meshRefinement = F.MeshRefinementSettings.MeshRefinementHigh
  try { return design.exportManager.execute(options) } catch (e) { return e.message }
})
"#;

#[track_caller]
fn written(name: &str, script: &str, wanted: &[Result<(), &str>]) {
    let out = built(&open(), &format!("{GRAZE}{script}"));
    for (i, wanted) in wanted.iter().enumerate() {
        let file = std::env::temp_dir().join(format!("mahito-{name}-{i}.stl"));
        match wanted {
            Ok(()) => assert_eq!(out[i], true, "{i}"),
            Err(feature) => {
                let said = out[i].as_str().unwrap_or_default();
                assert!(said.starts_with(&format!("With MeshRefinementHigh, {feature}: ")), "{i} {said}");
            }
        }
        assert_eq!(std::fs::remove_file(file).is_ok(), wanted.is_ok(), "{i}");
    }
}

#[test]
fn a_mesh_is_written_without_a_feature_of_another_component() {
    let (yes, no) = (Ok(()), Err("Extrude3"));
    // Beside it, round it, and in what it is placed in.
    for (name, grazed) in [("beside", "part().component"), ("root", "root"), ("holder", "holder.component")] {
        let script = format!(
            "const holder = part(), lid = part(holder.component), grazed = {grazed}
             push(lid.component, (s) => circle(s, 9, 0, 1), NEW); block(grazed); graze(grazed)
             const placed = holder.childOccurrences.item(0)
             return written('{name}', [lid.component, placed, placed.bRepBodies.item(0), root, holder, grazed])"
        );
        let holder = if name == "holder" { no } else { yes };
        written(name, &script, &[yes, yes, yes, no, holder, no]);
    }
    // In what is placed in it.
    let script = "const lid = part(), kid = part(lid.component)
        push(lid.component, (s) => circle(s, 9, 0, 1), NEW); block(kid.component); graze(kid.component)
        return written('kid', [lid.component, lid, lid.bRepBodies.item(0)])";
    written("kid", script, &[no, no, yes]);
}

/// The cut leaves a step that half of the block is cut away from, and a pin is joined to the middle of what
/// is left. Without the step it would stand in the middle of the whole block.
#[test]
fn a_mesh_is_not_written_in_another_place() {
    let script = "
        const pin = part(), other = part(), c = other.component
        other.isGroundToParent = true; pin.isGroundToParent = false
        push(pin.component, (s) => circle(s, 0, 0, 0.3), NEW); block(c)
        const input = c.constructionPlanes.createInput(); input.setByOffset(c.xYConstructionPlane, value(0.5))
        graze(c, c.constructionPlanes.add(input))
        const step = c.bRepBodies.item(0).faces.toArray().find((f) => isPlane(f) && f.area < 1e-4)
        push(c, (s) => lines(s, [[2, -2], [4, -2], [4, 2], [2, 2]].map(([x, y]) => s.modelToSketchSpace(point(x, y, 0.5)))), CUT, step)
        const top = (o) => F.JointGeometry.createByPlanarFace(flat(o.bRepBodies.item(0), 'z', true), null, F.JointKeyPointTypes.CenterKeyPoint)
        const joint = root.joints.createInput(top(pin), top(other)); joint.setAsRigidJointMotion(); root.joints.add(joint)
        return written('jointed', [pin, pin.bRepBodies.item(0), pin.component])";
    written("jointed", script, &[Err("Extrude3"), Err("Extrude3"), Ok(())]);
}

/// Shortens what a script says to give a thing a material.
const MATERIALS: &str = r#"
const listed = (name) => app.materialLibraries.itemByName("Mahito").materials.itemByName(name)
const dense = (material) => material.materialProperties.itemById("structural_Density")
const own = (name, density) => { const m = design.materials.addByCopy(design.materials.item(0), name); dense(m).value = density; return m }
const of = (things) => things.toArray().map((b) => b.material.name)
const part = (into = root) => into.occurrences.addNewComponent(adsk.core.Matrix3D.create()).component
const cube = (c, x = 0) => {
  const s = c.sketches.add(c.xYConstructionPlane); rect(s, x, 0, x + 1, 1)
  return c.features.extrudeFeatures.addSimple(prof(s), value("1 cm"), NEW).bodies.item(0)
}
"#;

/// Every script ends with reading what each body is called and made of, which must not wait for the shape of a
/// large one. A placed body tells when that is made.
#[test]
fn a_name_and_a_material_are_read_without_the_shape() {
    let host = open();
    built(
        &host,
        "const at = C.Matrix3D.create(); at.translation = vector(5, 0, 0)
        const o = root.occurrences.addNewComponent(at), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
        circle(s, 0, 0, 1); own.features.extrudeFeatures.addSimple(prof(s), value(1), NEW)",
    );
    let shapes = |read: &str| {
        run(&host, &format!("const b = root.occurrences.item(0).bRepBodies.item(0); {read}"));
        host.state().placed.len()
    };
    let cheap = "b.name; b.material.name; b.isSolid; b.isVisible; b.parentComponent; b.assemblyContext; b.nativeObject";
    assert_eq!((shapes(cheap), shapes("b.volume")), (0, 1));
}

/// What Fusion 2707.1.38 does with the material of a body that is cut, joined, copied or made anew.
#[test]
fn a_body_keeps_its_material() {
    let script = r#"
        const out = {}, a = cube(root), b = cube(root, 3)
        out.first = [a.material.name, a.physicalProperties.density, design.materials.count]
        a.material = listed("PLA")
        out.set = [...of(root.bRepBodies), a.physicalProperties.density, design.materials.count, design.materials.itemByName("PLA").isUsed]
        // Bodies of a component go by what the component was given, and not by those that are there.
        out.next = cube(root, 6).material.name
        const mirror = root.features.mirrorFeatures, input = mirror.createInput(collection([a]), YZ), copy = mirror.add(input).bodies.item(0)
        out.copy = copy.material.name
        a.material = listed("ABS"); out.later = [a.material.name, copy.material.name]
        // In two, both are of what the one was. Then each can have its own, also after the cut was gone.
        const s = sketch(); rect(s, 0.4, -1, 0.6, 2); const cut = extrude(prof(s), "1 cm", CUT)
        out.pieces = of(root.bRepBodies).filter((name) => name === "ABS").length
        root.bRepBodies.item(root.bRepBodies.count - 1).material = listed("Copper")
        cut.isSuppressed = true; out.whole = of(root.bRepBodies); cut.isSuppressed = false
        out.again = of(root.bRepBodies)
        // What is combined is of the target's.
        const combine = root.features.combineFeatures, both = combine.createInput(b, collection([copy])); both.operation = JOIN
        combine.add(both); out.joined = b.material.name
        // A density is changed for all that is made of it.
        dense(a.material).value = 1000; out.lighter = [a.physicalProperties.density, dense(listed("ABS")).value]
        a.material.name = "Mine"; out.renamed = a.material.name
        // As in Fusion, the id is that of the steel it was copied from.
        out.ids = [a.material.id, b.material.id, a.material.equals(b.material)]
        return out"#;
    let host = open();
    let out = built(&host, &format!("{MATERIALS}{script}"));
    assert_eq!(out["first"], json!(["Steel", 0.00785, 1]));
    assert_eq!(out["set"], json!(["PLA", "Steel", 0.00124, 2, true]));
    assert_eq!((&out["next"], &out["copy"]), (&json!("Steel"), &json!("PLA")));
    assert_eq!(out["later"], json!(["ABS", "PLA"]));
    assert_eq!(out["pieces"], 2);
    assert_eq!(out["whole"], json!(["ABS", "Steel", "Steel", "PLA"]));
    assert_eq!(out["again"], json!(["ABS", "Steel", "Steel", "PLA", "Copper"]));
    assert_eq!(out["joined"], "Steel");
    assert_eq!(out["ids"], json!(["PrismMaterial-018", "PrismMaterial-018", false]));
    assert_eq!((&out["lighter"], &out["renamed"]), (&json!([0.001, 1050]), &json!("Mine")));

    // The document says it all, whether it is worked out anew, taken over or read back.
    let model = host.model();
    let text = model.doc.to_json();
    assert_eq!(serde_json::from_str::<Json>(&text).unwrap()["mahito"], 5);
    let fresh = Model::new(Document::from_json(&text).unwrap()).unwrap();
    let back = Model::unpacked(&text, &fresh.packed().unwrap()).unwrap();
    for other in [&fresh, &model.afresh().unwrap(), &back] {
        assert_eq!(other.doc.to_json(), text);
        assert_eq!(other.outline()["bodies"], model.outline()["bodies"]);
    }
}

/// A copy that a pattern or mirror of a feature makes is of what the original's body is of when it comes.
#[test]
fn a_copied_feature_brings_its_material() {
    let script = r#"
        const out = {}, now = () => of(root.bRepBodies)
        const s = sketch(); rect(s, 0, 0, 1, 1); rect(s, 0, 3, 1, 4)
        const pair = extrude([prof(s, 0), prof(s, 1)], "1 cm", NEW), [a, b] = pair.bodies.toArray()
        a.material = listed("PLA"); b.material = listed("Oak")
        const rows = root.features.rectangularPatternFeatures, spacing = adsk.fusion.PatternDistanceType.SpacingPatternDistanceType
        const input = rows.createInput(collection([pair]), root.xConstructionAxis, value("2"), value("2 cm"), spacing), row = rows.add(input)
        out.row = now()
        a.material = listed("Copper"); out.later = now()
        row.quantityOne.expression = "3"; out.grown = now()
        const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([pair]), YZ))
        out.mirrored = now().slice(6)
        return out"#;
    let host = open();
    let out = built(&host, &format!("{MATERIALS}{script}"));
    assert_eq!(out["row"], json!(["PLA", "Oak", "PLA", "Oak"]));
    assert_eq!(out["later"], json!(["Copper", "Oak", "PLA", "Oak"]));
    assert_eq!(out["grown"], json!(["Copper", "Oak", "PLA", "Oak", "Copper", "Oak"]));
    assert_eq!(out["mirrored"], json!(["Copper", "Oak"]));
    assert_eq!(host.model().afresh().unwrap().doc.made_of, host.model().doc.made_of);
}

/// The text of a document says what everything in it is made of.
fn same_afresh(host: &Headless) {
    let model = host.model();
    let back = model.afresh().unwrap().doc;
    assert_eq!((&back.made_of, &back.copies), (&model.doc.made_of, &model.doc.copies));
}

/// Fusion knows a copy by what it is a copy of and by its place in the pattern, counted from the original. One
/// that was gone is new when it comes back.
#[test]
fn a_copy_keeps_its_material_when_there_come_more() {
    let start = r#"
        const rows = root.features.rectangularPatternFeatures, spacing = adsk.fusion.PatternDistanceType.SpacingPatternDistanceType
        // A row along x, and one along y if there is a second count.
        const row = (things, one, two) => {
          const input = rows.createInput(collection(things), root.xConstructionAxis, value(one), value("2 cm"), spacing)
          if (two) input.setDirectionTwo(root.yConstructionAxis, value(two), value("2 cm"))
          return rows.add(input)
        }
        const block = (x, y) => { const s = sketch(); rect(s, x, y, x + 1, y + 1); return extrude(prof(s), "1 cm", NEW) }
        // What the body around a place is made of.
        const at = (x, y) => root.bRepBodies.toArray().find((b) => {
          const c = b.physicalProperties.centerOfMass; return Math.hypot(c.x - x, c.y - y) < 0.2
        })?.material.name"#;
    let host = |script: &str| {
        let host = open();
        let out = built(&host, &format!("{MATERIALS}{start}\n{script}"));
        same_afresh(&host);
        out
    };
    for what in ["", ".bodies.item(0)"] {
        let out = host(&format!(
            r#"const a = block(0, 0), b = block(0, 5), [one, two] = [a, b].map((f) => f.bodies.item(0)), out = []
            one.material = listed("PLA"); two.material = listed("Oak")
            const made = row([a{what}, b{what}], "2"), all = (n) => out.push([0.5, 5.5].map((y) => [...Array(n)].map((_, i) => at(0.5 + 2 * i, y))))
            const grow = (n) => {{ made.quantityOne.expression = String(n); all(n) }}
            grow(3); grow(2); one.material = listed("Copper"); grow(4); grow(1); grow(2)
            return out"#
        ));
        let (pla, oak, copper) = ("PLA", "Oak", "Copper");
        assert_eq!(out[0], json!([[pla, pla, pla], [oak, oak, oak]]), "{what}");
        assert_eq!(out[1], json!([[pla, pla], [oak, oak]]), "{what}");
        assert_eq!(out[2], json!([[copper, pla, copper, copper], [oak, oak, oak, oak]]), "{what}");
        assert_eq!(out[4], json!([[copper, copper], [oak, oak]]), "{what}");

        let out = host(&format!(
            r#"const a = block(0, 0), one = a.bodies.item(0), out = []; one.material = listed("PLA")
            const made = row([a{what}], "2", "2"), all = () => out.push([0, 1, 2].map((j) => [0, 1, 2].map((i) => at(0.5 + 2 * i, 0.5 + 2 * j) ?? null)))
            one.material = listed("Copper"); made.quantityOne.expression = "3"; all()
            made.quantityTwo.expression = "3"; all()
            return out"#
        ));
        assert_eq!(out[0], json!([[copper, pla, copper], [pla, pla, copper], [null, null, null]]), "{what}");
        assert_eq!(out[1], json!([[copper, pla, copper], [pla, pla, copper], [copper, copper, copper]]), "{what}");
    }

    // The same when the document was read again while all in it was of steel.
    let first = open();
    built(
        &first,
        &format!("{MATERIALS}{start}\nconst made = row([block(0, 0)], '3'); made.quantityOne.expression = '2'"),
    );
    let again = Model::new(Document::from_json(&first.model().doc.to_json()).unwrap()).unwrap();
    let script = r#"root.bRepBodies.item(0).material = listed("PLA")
        root.features.rectangularPatternFeatures.item(0).quantityOne.expression = "3"; return of(root.bRepBodies)"#;
    let out = built(&Arc::new(Headless::new(again, false)), &format!("{MATERIALS}{script}"));
    assert_eq!(out, json!(["PLA", "Steel", "PLA"]));

    // On both sides of the original: four make steps -2, -1 and 1, five also 2.
    let out = host(
        r#"const s = sketch(); circle(s, 10, 0, 0.5); const a = extrude(prof(s), "1 cm", NEW), one = a.bodies.item(0)
        one.material = listed("PLA")
        const circles = root.features.circularPatternFeatures, input = circles.createInput(collection([a]), root.zConstructionAxis)
        input.quantity = value("4"); input.totalAngle = value("120 deg"); input.isSymmetric = true
        const made = circles.add(input), out = []
        one.material = listed("Copper"); made.quantity.expression = "5"
        return [-2, -1, 0, 1, 2].map((k) => at(10 * Math.cos(k * Math.PI / 6), 10 * Math.sin(k * Math.PI / 6)))"#,
    );
    assert_eq!(out, json!(["PLA", "PLA", "Copper", "PLA", "Copper"]));

    // A copy of a copy: the row grows below the pattern that repeats it.
    let out = host(
        r#"const a = block(0, 0), b = block(0, 5); a.bodies.item(0).material = listed("PLA"); b.bodies.item(0).material = listed("Oak")
        const inner = row([a, b], "2"), up = rows.createInput(collection([a, b, inner]), root.yConstructionAxis, value("2"), value("20 cm"), spacing)
        rows.add(up); inner.quantityOne.expression = "3"
        return [20.5, 25.5].map((y) => [0.5, 2.5, 4.5].map((x) => at(x, y)))"#,
    );
    assert_eq!(out, json!([["PLA", "PLA", "PLA"], ["Oak", "Oak", "Oak"]]));
}

/// The pieces that a copied cut leaves of a copied body are of what those of the original are.
#[test]
fn a_copied_piece_brings_its_material() {
    let script = r#"
        const s = sketch(); rect(s, 0, 0, 4, 1); const bar = extrude(prof(s), "1 cm", NEW); bar.bodies.item(0).material = listed("PLA")
        const t = sketch(); rect(t, 1.5, -1, 2, 2); const cut = extrude(prof(t), "1 cm", CUT)
        const sorted = () => root.bRepBodies.toArray().map((b) => { const c = b.physicalProperties.centerOfMass; return [Math.round(c.y), Math.round(c.x), b.material.name] })
          .sort((a, b) => a[0] - b[0] || a[1] - b[1]).map((b) => b[2])
        const small = root.bRepBodies.toArray().find((b) => b.physicalProperties.centerOfMass.x < 1); small.material = listed("Oak")
        const rows = root.features.rectangularPatternFeatures, spacing = adsk.fusion.PatternDistanceType.SpacingPatternDistanceType
        const row = rows.add(rows.createInput(collection([bar, cut]), root.yConstructionAxis, value("2"), value("3 cm"), spacing)), out = [sorted()]
        small.material = listed("Copper"); row.quantityOne.expression = "3"; out.push(sorted())
        return out"#;
    let host = open();
    let out = built(&host, &format!("{MATERIALS}{script}"));
    assert_eq!(out[0], json!(["Oak", "PLA", "Oak", "PLA"]));
    assert_eq!(out[1], json!(["Copper", "PLA", "Oak", "PLA", "Copper", "PLA"]));
    same_afresh(&host);
}

/// A component's goes to all that is in it, all the way down, and to what comes next in it.
#[test]
fn a_component_hands_its_material_down() {
    let script = r#"
        const out = {}, tray = part(); out.empty = tray.material
        const lid = part(tray), knob = part(lid)
        cube(knob).material = listed("Brass"); out.part = [knob, lid, tray, root].map((c) => c.material.name)
        lid.material = listed("PLA"); out.inside = [cube(knob, 2), cube(lid), cube(tray), cube(part(lid))].map((b) => b.material.name)
        out.all = of(knob.bRepBodies)
        // That of the first body, whatever the component was given.
        lid.bRepBodies.item(0).material = listed("Oak"); out.first = [lid.material.name, cube(lid, 2).material.name]
        // 2 of PLA and 1 of oak in the lid, 2 and 1 of PLA below it, 1 of steel in the tray: 1 cm³ each.
        const mass = root.getPhysicalProperties(3); out.mass = [mass.mass, mass.density, mass.volume]
        root.material = listed("Lead"); out.root = [cube(part()).material.name, tray.material.name, root.physicalProperties.density]
        return out"#;
    let out = built(&open(), &format!("{MATERIALS}{script}"));
    assert_eq!(out["empty"], Json::Null);
    assert_eq!(out["part"], json!(["Brass", "Brass", "Brass", "Brass"]));
    assert_eq!(out["inside"], json!(["PLA", "PLA", "Steel", "PLA"]));
    assert_eq!(out["all"], json!(["PLA", "PLA"]));
    assert_eq!(out["first"], json!(["Oak", "PLA"]));
    let near = |a: &Json, b: f64| (a.as_f64().unwrap() - b).abs() < 1e-12;
    let mass = (4.0 * 1240.0 + 640.0 + 7850.0) / 1e6;
    assert!(near(&out["mass"][0], mass) && near(&out["mass"][1], mass / 6.0) && near(&out["mass"][2], 6.0), "{out}");
    assert_eq!(out["root"], json!(["Lead", "Lead", 0.01135]));
}

/// The middle of an assembly is nearer to what is heavy, wherever its parts stand.
#[test]
fn a_centre_of_mass_counts_the_mass() {
    let script = r#"
        const place = (x) => { const m = adsk.core.Matrix3D.create(); m.translation = adsk.core.Vector3D.create(x, 0, 0); return m }
        const light = root.occurrences.addNewComponent(place(0)), heavy = root.occurrences.addNewComponent(place(10))
        cube(light.component).material = own("Foam", 100); cube(heavy.component).material = own("Slag", 300)
        const all = root.physicalProperties, x = (p) => p.centerOfMass.x
        return [x(all), all.mass, x(heavy.getPhysicalProperties(3)), ma.inspect("materials").materials]"#;
    let out = built(&open(), &format!("{MATERIALS}{script}"));
    let near = |a: &Json, b: f64| (a.as_f64().unwrap() - b).abs() < 1e-9;
    assert!(near(&out[0], (0.5 + 3.0 * 10.5) / 4.0) && near(&out[1], 4e-4) && near(&out[2], 10.5), "{out}");
    let told = &out[3];
    assert!(near(&told["mass_kg"], 4e-4) && near(&told["centre"][0], 8.0), "{told}");
    assert_eq!(told["items"][1], json!({ "name": "Foam", "kg_per_m3": 100, "bodies": 1, "mass_kg": 1e-4 }));
    assert_eq!(told["library"]["kg_per_m3"]["PLA"], 1240);
}

#[test]
fn a_material_that_cannot_be_is_refused() {
    let with = |script: &str| format!("{MATERIALS}const b = cube(root), m = own('Resin', 1180)\n{script}");
    for (script, says) in [
        ("own('Resin', 1)", "a material 'Resin' in the design already"),
        ("own('Steel', 1)", "a material 'Steel' in the design already"),
        ("own('', 1)", "needs a name"),
        ("m.name = 'Steel'", "a material 'Steel' in the design already"),
        ("dense(m).value = 0", "more than 0"),
        ("dense(m).value = -5", "more than 0"),
        ("dense(listed('PLA')).value = 5", "cannot be changed"),
        ("b.material = m; m.deleteMe()", "in use"),
        ("own('PLA', 5); b.material = listed('PLA')", "another 'PLA', of 5 kg/m³"),
    ] {
        refused(&with(script), "MODEL_ERROR", says);
    }
    refused(&with("b.material = null"), "TYPE_ERROR", "a Material");
    refused(&with("m.deleteMe(); dense(m).value = 5"), "LOST_REFERENCE", "no material 'Resin'");
    refused(&with("design.materials.item(0).name = 'S355'"), "NEEDS_FUSION", "the steel");
}

/// Close enough to what Fusion measured.
#[track_caller]
fn close(got: &Json, wanted: f64) {
    assert!((got.as_f64().unwrap() - wanted).abs() < 2e-5 * wanted.abs().max(1.0), "{got}, wanted {wanted}");
}

/// To measure a free-form side takes most of the time a loft does, and a document is worked out twice for every change.
#[test]
fn a_loft_is_measured_once() {
    let host = open();
    built(&host, "loft([circleAt(0, 2), circleAt(3, 1, 1)])");
    let (model, body) = (host.model(), |model: &Model| model.bodies()[0].clone());
    let again = body(&model.afresh().unwrap());
    assert!(!Arc::ptr_eq(&body(&model).solid, &again.solid) && Arc::ptr_eq(body(&model).brep(), again.brep()));
}

/// Taking a solid apart renumbers it if it has a cavity, and a mirrored one comes to other edges by that.
#[test]
fn what_is_measured_of_a_body_goes_by_its_own_numbers() {
    let host = open();
    let length = built(
        &host,
        r#"loft([rectAt(0, 2.3, 1.9, 10.37, 1.23), rectAt(3.1, 1.83, 2.2, 10.57, 1.3), rectAt(5.3, 1.7, 1.45, 10.11, 1.4)])
        const s = layer(2.11); rect(s, 10, 0.89, 10.74, 1.71); extrude(prof(s), "7.3 mm", CUT)
        const mirrors = root.features.mirrorFeatures; mirrors.add(mirrors.createInput(collection([body(0)]), YZ))
        return body(1).edges.item(0).length"#,
    );
    assert!((length.as_f64().unwrap() - 3.8).abs() < 1e-9, "{length}");
    for body in host.model().bodies() {
        let of = |brep: &Brep| brep.edges.iter().map(|e| (e.vertices, e.faces)).collect::<Vec<_>>();
        assert_eq!(of(body.brep()), of(&Brep::of(&body.solid)));
    }
}

/// On a loft y only goes by where the face looks, also on an end in the plane of a sketch: on these in XZ that
/// has its y along -Z, and Fusion 2707.1.38 lays the new one along X.
#[test]
fn a_sketch_on_a_loft_goes_by_no_other() {
    let out = built(
        &open(),
        r#"
        const corners = (y, a) => { const planes = root.constructionPlanes, input = planes.createInput(); input.setByOffset(XZ, value(y)); const s = sketch(planes.add(input)); rect(s, -a, -a, a, a); return prof(s) }
        const made = loft([corners(0, 2), corners(3, 1)]), way = (f) => { const { x, y, z } = root.sketches.addWithoutEdges(f).yDirection; return [x, y, z].map((v) => Math.round(v * 1e6) / 1e6 + 0) }
        return [made.startFace, made.endFace, made.sideFaces.toArray().find((f) => f.geometry.normal.x > 0.9)].map(way)"#,
    );
    assert_eq!(out, json!([[1, 0, 0], [1, 0, 0], [-0.316228, 0.948683, 0]]));
}

/// A quarter turn of a small block about an axis, round and square lofts through the sections that are given, and
/// their sides.
const TURNS: &str = r#"
    const turn = (axis, x) => {
      const small = box(x + 4, 0, x + 5, 1, "3 mm").bodies.item(0), list = root.features.circularPatternFeatures, i = list.createInput(collection([small]), axis)
      i.quantity = value("2"); i.totalAngle = value("90 deg"); return list.add(i).bodies.item(0).boundingBox.minPoint.asArray().map((v) => Math.round(v * 1e4) / 1e4 + 0)
    }
    const rings = (x, ...of) => loft(of.map(([z, r]) => circleAt(z, r, x))).bodies.item(0), squares = (x, ...of) => loft(of.map(([z, a]) => rectAt(z, a, a, x))).bodies.item(0)
    const round = (b) => b.faces.toArray().find((f) => !isPlane(f)), slanting = (b) => b.edges.toArray().filter((e) => Math.abs(e.pointOnEdge.z - 2) < 1.9)
"#;

/// As measured in Fusion.
#[test]
fn a_pattern_turns_about_the_side_of_a_loft() {
    let out = built(
        &open(),
        &format!(
            r#"{TURNS}
            const cones = [[[0, 2], [4, 1]], [[0, 1], [4, 2]], [[4, 1], [0, 2]], [[0, 2], [4, 2]], [[4, 2], [0, 2]]].map((of, n) => turn(round(rings(20 * n, ...of)), 20 * n))
            const edges = [[100, [0, 2], [4, 1], -2], [120, [4, 1], [0, 2], 2]].map(([x, from, to, y]) => {{
              const e = slanting(squares(x, from, to)).find((e) => e.boundingBox.minPoint.x < x - 1.5 && e.boundingBox.minPoint.y * y > 0)
              return [e.startVertex.geometry.asArray(), e.endVertex.geometry.asArray(), turn(e, x)]
            }})
            return [cones, edges]"#
        ),
    );
    let cones = json!([[-1, 4, 0], [20, -5, 0], [39, 4, 0], [59, 4, 0], [80, -5, 0]]);
    let up = json!([[98, -2, 0], [99, -1, 4], [95.6716, 4.0973, 0.8215]]);
    let down = json!([[119, 1, 4], [118, 2, 0], [116.5588, -5.0997, 0.3636]]);
    assert_eq!(out, json!([cones, [up, down]]));
    let ways = "return [[[0, 2], [4, 1]], [[0, 1], [4, 2]], [[4, 1], [0, 2]], [[0, 2], [4, 2]], [[4, 2], [0, 2]]].map((of, n) => round(rings(20 * n, ...of)).geometry.axis.z)";
    assert_eq!(built(&open(), &format!("{TURNS}{ways}")), json!([1, -1, 1, 1, -1]));
}

/// As measured in Fusion, at the high and at the low end of each. Two distances make no difference there, whichever way
/// round they are.
#[test]
fn a_chamfer_round_an_end_points_as_in_fusion() {
    let out = built(
        &open(),
        r#"
        const faces = (b) => b.faces.toArray(), hole = (n, above) => { const b = box(20 * n - 2, -2, 20 * n + 2, 2, "20 mm").bodies.item(0), s = sketch(flat(b, "z", above)), at = s.modelToSketchSpace(point(20 * n, 0, 0)); circle(s, at.x, at.y, 1); extrude(smallest(s), "-20 mm", CUT); return b }
        const drilled = (n) => { const b = box(20 * n - 2, -2, 20 * n + 2, 2, "20 mm").bodies.item(0), s = sketch(flat(b, "z", true)), l = root.features.holeFeatures, i = l.createSimpleInput(value("20 mm")); i.setPositionBySketchPoint(s.sketchPoints.add(s.modelToSketchSpace(point(20 * n, 0, 2)))); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); l.add(i); return b }
        const spun = (n) => { const s = sketch(XZ), at = [[0, 0], [0, 2], [1, 2], [1, 0]].map(([a, z]) => { const p = s.modelToSketchSpace(point(20 * n + a, 0, z)); return point(p.x, p.y, 0) }), lines = at.map((p, i) => line(s, p, at[(i + 1) % 4])), l = root.features.revolveFeatures, i = l.createInput(prof(s), lines[0], NEW); i.setAngleExtent(false, value("360 deg")); return l.add(i).bodies.item(0) }
        const bodies = [(n) => rod(20 * n, 0, 1, "20 mm").bodies.item(0), (n) => rod(20 * n, 0, 1, "-20 mm").bodies.item(0), spun, (n) => hole(n, true), (n) => hole(n, false), drilled]
        const sizes = [["3 mm"], ["3 mm", "5 mm"], ["5 mm", "3 mm"]]
        return sizes.map((by, l) => bodies.map((make, k) => [true, false].map((high, m) => {
          const n = 12 * l + 2 * k + m, b = make(n), rims = b.edges.toArray().filter((e) => !isLine(e)).sort((e, f) => f.pointOnEdge.z - e.pointOnEdge.z)
          const c = root.features.chamferFeatures.createInput2(), on = collection([rims.at(high ? 0 : -1)])
          if (by.length === 1) c.chamferEdgeSets.addEqualDistanceChamferEdgeSet(on, value(by[0]), false); else c.chamferEdgeSets.addTwoDistancesChamferEdgeSet(on, value(by[0]), value(by[1]), false, false)
          root.features.chamferFeatures.add(c)
          const cone = faces(b).find((f) => f.geometry.surfaceType === C.SurfaceTypes.ConeSurfaceType), small = box(20 * n + 6, 0, 20 * n + 7, 1, "3 mm").bodies.item(0)
          const rings = root.features.circularPatternFeatures, i = rings.createInput(collection([small]), cone); i.quantity = value("2"); i.totalAngle = value("90 deg"); rings.add(i)
          const turned = root.bRepBodies.toArray().filter((c) => Math.abs(c.boundingBox.minPoint.x - 20 * n) < 9 && Math.abs(c.boundingBox.minPoint.y) > 5.5)
          return [cone.geometry.axis.z, ...turned.map((c) => Math.sign(c.boundingBox.minPoint.y))]
        })))"#,
    );
    let (up, down) = ([1, 1], [-1, -1]);
    let ways = json!([[up, up], [up, down], [up, up], [up, down], [up, down], [up, down]]);
    assert_eq!(out, json!([ways, ways, ways]));
}

/// Which way the other sides of lofts point nobody has looked.
#[test]
fn what_is_not_known_of_the_side_of_a_loft_is_refused() {
    let out = built(
        &open(),
        &format!(
            r#"{TURNS}
            const cone = rings(0, [0, 2], [4, 1]), square = squares(20, [0, 2], [4, 1]), three = squares(40, [0, 2], [2, 1.5], [4, 1]), bent = rings(60, [0, 2], [3, 1], [6, 1.5])
            const {{ constructionAxes: axes, constructionPlanes: planes }} = root, {{ mirrorFeatures: mirrors, rectangularPatternFeatures: rows }} = root.features
            const image = mirrors.add(mirrors.createInput(collection([cone]), XY)).bodies.item(0)
            const middle = axes.createInput(), about = planes.createInput(), against = planes.createInput()
            middle.setByCircularFace(round(cone)); about.setByAngleOnCurvedFace(round(cone), value("30 deg"), XZ); against.setByTangentAtPoint(round(bent), pointAt(0, 62))
            const row = rows.createInput(collection([square]), slanting(square)[0], value("2"), value("90 mm"), F.PatternDistanceType.SpacingPatternDistanceType)
            return [
              () => turn(slanting(three)[0], 40), () => turn(round(image), 0), () => turn(square.edges.toArray().find((e) => e.pointOnEdge.z < 0.1), 20),
              () => rows.add(row), () => axes.add(middle), () => planes.add(about), () => planes.add(against),
            ].map((make) => {{ try {{ return make() }} catch (e) {{ return e.code }} }})"#
        ),
    );
    assert_eq!(out, json!(vec!["NEEDS_FUSION"; 7]));
}

/// While it is put together and once it is made, a loft answers with what it was given.
#[test]
fn a_loft_tells_what_went_in() {
    let told = built(
        &open(),
        r#"
        const block = box(-2, -2, 2, 2, "10 mm"), top = block.endFaces.item(0), profile = rectAt(4, 1), tip = pointAt(9)
        const list = root.features.loftFeatures, input = list.createInput(JOIN), sections = input.loftSections
        const extra = sections.add(tip), last = sections.add(profile), first = sections.add(top)
        first.reorder(0); extra.deleteMe()
        first.setDirectionEndCondition(value("0 deg"), value("0.5"))
        const kind = (e) => e && e.objectType.split("::").at(-1), out = [sections.count, first.index, last.index, kind(last.endCondition), first.endCondition.weight.stringValue]
        const f = list.add(input); f.timelineObject.rollTo(true)
        const made = f.loftSections, start = made.item(0), { angle, weight } = start.endCondition
        out.push(made.count, kind(start.entity), kind(made.item(1).entity), made.item(1).entity.areaProperties().area, [angle.expression, angle.role, weight.value], f.isClosed, f.isSolid, f.operation === JOIN, f.centerLineOrRails.count)
        design.timeline.moveToEnd()
        out.push(f.startFace === null, f.endFace.centroid.z, f.sideFaces.count, f.name, root.bRepBodies.count)
        // A point has ends of its own. To ask one between others is an error in Fusion.
        const three = loft([circleAt(0, 2, 20), circleAt(2, 1.5, 20), pointAt(4, 20)]).loftSections
        const ask = (list, i) => { try { return kind(list.item(i).endCondition) } catch (e) { return e.message } }
        const hoop = root.features.loftFeatures.createInput(NEW)
        for (const plane of [XZ, YZ, XZ]) hoop.loftSections.add((() => { const s = sketch(plane); circle(s, 9, 9, 1); return prof(s) })())
        hoop.isClosed = true
        return [...out, [0, 1, 2].map((i) => ask(three, i)), [0, 1, 2].map((i) => ask(hoop.loftSections, i))]"#,
    );
    let wanted = json!([
        2,
        0,
        1,
        "LoftFreeEndCondition",
        "0.5",
        2,
        "BRepFace",
        "Profile",
        4.0,
        ["0 deg", "Start TakeOff Angle", 0.5],
        false,
        true,
        true,
        0,
        true,
        4.0,
        4,
        "Loft1",
        1,
        ["LoftFreeEndCondition", "Only first/last section has end condition.", "LoftPointSharpEndCondition"],
        ["LoftFreeEndCondition", "Only the first and the last section has EndCondition.", "LoftFreeEndCondition"]
    ]);
    assert_eq!(told.as_array().map(Vec::len), wanted.as_array().map(Vec::len));
    for (i, (got, want)) in told.as_array().unwrap().iter().zip(wanted.as_array().unwrap()).enumerate() {
        let same = got == want || got.as_f64().zip(want.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "{i}: {got}, wanted {want}");
    }
}

/// Volumes as Fusion measured them, before and after its sections, its ends and the loft itself change.
#[test]
fn a_loft_follows_what_it_is_made_of() {
    let told = built(
        &open(),
        r#"
        const s = sketch(); circle(s, 0, 0, 1.5)
        const radius = s.sketchDimensions.addRadialDimension(s.sketchCurves.sketchCircles.item(0), point(2, 2, 0)).parameter; radius.expression = "20 mm"
        const f = loft([prof(s), circleAt(4, 1)], NEW, (i, made) => made[0].setDirectionEndCondition(value("0 deg"), value("1")))
        const volumes = () => root.bRepBodies.toArray().map((b) => b.volume), out = [volumes()]
        const mirrors = root.features.mirrorFeatures, rows = root.features.rectangularPatternFeatures
        mirrors.add(mirrors.createInput(collection([f]), XY))
        rows.add(rows.createInput(collection([f]), root.xConstructionAxis, value("2"), value("60 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        out.push(volumes())
        f.timelineObject.rollTo(true); const { angle, weight } = f.loftSections.item(0).endCondition; design.timeline.moveToEnd()
        angle.expression = "30 deg"; out.push(volumes())
        weight.expression = "2"; out.push(volumes())
        f.isSuppressed = true; out.push(volumes()); f.isSuppressed = false
        angle.expression = "60 deg"; weight.expression = "1"; out.push(volumes())
        radius.expression = "10 mm"; return [...out, volumes()]"#,
    );
    // Fusion's a30, a30w2 and a60; from one circle to another as wide it is only between those.
    for (i, wanted) in [(0, 35.791763), (1, 35.791763), (2, 46.710873), (3, 65.880451), (5, 46.433267)] {
        let volumes = told[i].as_array().unwrap();
        assert_eq!(volumes.len(), if i == 0 { 1 } else { 3 }, "{told}");
        volumes.iter().for_each(|v| close(v, wanted));
    }
    assert_eq!(told[4], json!([]));
    assert!(told[6][0].as_f64().unwrap() < 30.0, "{told}");
}

/// Its bodies are all there are in its way, or those that were picked.
#[test]
fn a_loft_works_on_the_bodies_it_is_told_to() {
    let go = |operation: &str, picked: &str| {
        built(
            &open(),
            &format!(
                r#"box(-3, -3, 3, 3, "20 mm"); const s = layer(3); rect(s, -3, -3, 3, 3); extrude(prof(s), "20 mm")
                const f = loft([rectAt(-1, 2), rectAt(6, 1)], {operation}, (i) => {{ {picked} }})
                return [f.participantBodies.length ?? f.participantBodies.count, root.bRepBodies.toArray().map((b) => b.volume).sort((a, b) => a - b)]"#
            ),
        )
    };
    // The square pyramid it is a piece of, between two heights.
    let side = |z: f64| 4.0 - 2.0 * (z + 1.0) / 7.0;
    let within = |a: f64, b: f64| (side(a).powi(3) - side(b).powi(3)) * 7.0 / 6.0;
    let first = "i.participantBodies = [body(0)]";
    for (operation, picked, wanted) in [
        ("CUT", "", vec![72.0 - within(3.0, 5.0), 72.0 - within(0.0, 2.0)]),
        ("CUT", first, vec![72.0 - within(0.0, 2.0), 72.0]),
        ("INTERSECT", first, vec![within(0.0, 2.0), 72.0]),
        ("JOIN", "", vec![144.0 + within(-1.0, 0.0) + within(2.0, 3.0) + within(5.0, 6.0)]),
        ("NEW", "", vec![within(-1.0, 6.0), 72.0, 72.0]),
    ] {
        let told = go(operation, picked);
        let volumes: Vec<f64> = told[1].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert_eq!(volumes.len(), wanted.len(), "{operation} {told}");
        let mut wanted = wanted;
        wanted.sort_by(f64::total_cmp);
        assert!(volumes.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 1e-9 * b), "{operation} {told} {wanted:?}");
    }
}

/// What Fusion does not make either, and what only Fusion can.
#[test]
fn a_loft_says_what_it_cannot_do() {
    let pair = "[circleAt(0, 2), circleAt(4, 1)]";
    let set = |text: &str| format!("return loft({pair}, NEW, (i, [a, b]) => {{ {text} }})");
    let of = |sections: &str| format!("return loft([{sections}])");
    let bent = "const s = sketch(XZ), way = line(s, point(2, 0, 0), point(1, -4, 0));";
    for (script, code, says) in [
        (of("circleAt(0, 2)"), "MODEL_ERROR", "two sections"),
        (of("rectAt(0, 2), root"), "TYPE_ERROR", "a flat BRepFace or a SketchPoint"),
        (
            "box(0, 0, 1, 1, \"10 mm\"); return loft([body().vertices.item(0), rectAt(4, 1)])".into(),
            "TYPE_ERROR",
            "SketchPoint",
        ),
        (of("rectAt(0, 2), root.originConstructionPoint"), "NEEDS_FUSION", "construction point"),
        (
            of("rectAt(0, 2), root.features.createPath(line(sketch(XZ), point(0, 3, 0), point(1, 3, 0)), false)"),
            "NEEDS_FUSION",
            "a path",
        ),
        (format!("{bent} {}", set("i.centerLineOrRails.addRail(way)")), "NEEDS_FUSION", "rail"),
        (format!("{bent} {}", set("i.centerLineOrRails.addCenterLine(way)")), "NEEDS_FUSION", "centre line"),
        (set("i.isSolid = false"), "NEEDS_FUSION", "surface"),
        (set("a.setTangentEndCondition(value(\"1\"))"), "NEEDS_FUSION", "tangent to the faces"),
        (set("a.setSmoothEndCondition(value(\"1\"))"), "NEEDS_FUSION", "smooth with the faces"),
        (set("a.setPointTangentEndCondition(value(\"1\"))"), "MODEL_ERROR", "Only a section that is a point"),
        (
            "return loft([circleAt(0, 2), pointAt(4)], NEW, (i, [, b]) => b.setPointTangentEndCondition())".into(),
            "TYPE_ERROR",
            "weight must be",
        ),
        (
            "return loft([circleAt(0, 1), circleAt(3, 2)], NEW, (i, [, b]) => b.setDirectionEndCondition(value(\"150 deg\"), value(\"2\")))".into(),
            "NEEDS_FUSION",
            "sides turn back",
        ),
        (
            of("circleAt(0, 2), circleAt(2, 1), circleAt(4, 2), circleAt(6, 1)")
                .replace("])", "], NEW, (i, [a]) => a.setDirectionEndCondition(value(\"0 deg\"), value(\"1\")))"),
            "NEEDS_FUSION",
            "end",
        ),
        (
            of(
                "rectAt(0, 2), (() => { const s = layer(3), a = line(s, point(-1, -1, 0), point(1, -1, 0)), b = line(s, a.endSketchPoint, point(0, 1, 0)); line(s, b.endSketchPoint, a.startSketchPoint); return prof(s) })()",
            ),
            "NEEDS_FUSION",
            "edges",
        ),
        (
            format!("{} .loftSections.item(0).setFreeEndCondition()", of("rectAt(0, 2), rectAt(3, 1)")),
            "NEEDS_FUSION",
            "sections of a loft that is made",
        ),
    ] {
        refused(&script, code, says);
    }
}

/// Screws in plates and nuts, with the length of thread they share if that is all they have in common. The others also
/// hit the bottom, have another pitch or hand, are beside it, go in with their head, or go on where one has no thread.
#[test]
fn a_screw_in_its_thread_is_no_overlap() {
    screws(false);
}

/// Fusion only tells which faces a thread is on. The rest goes by those.
#[test]
fn a_screw_in_its_thread_is_no_overlap_in_fusion_either() {
    screws(true);
}

fn screws(as_in_fusion: bool) {
    AS_IN_FUSION.set(as_in_fusion);
    let found = built(&open(), include_str!("screws.js"));
    let case = |o: &Json| o["one"].as_str().unwrap().rsplit_once(' ').unwrap().0.to_owned();
    let list = |key: &str| found[key].as_array().unwrap().iter();
    let mut threads: Vec<_> = list("threads").map(|o| (case(o), o["length"].as_f64().unwrap())).collect();
    threads.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = [
        ("blind", 0.95), // the screw is 10 mm long, with a chamfer of 0.5 mm
        ("bored", 0.85),
        ("collar", 0.4),
        ("collar", 0.4),
        ("copied", 0.4),
        ("copied", 0.4),
        ("cross", 1.25),
        ("crossed", 1.75),
        ("hands", 0.4),
        ("hands", 0.4),
        ("milled fits", 0.3),
        ("new", 0.4),
        ("round tip fits", 0.9),
        ("row", 0.65),
        ("row", 0.65),
        ("row", 0.65),
        ("row", 0.65),
        ("slant", 0.846309),
        ("slot", 1.25),
        ("stud", 0.4),
        ("stud", 0.4),
        ("studs", 1.0),
        ("studs", 1.0),
        ("sunk", 0.4117),
        ("through", 1.0),
        ("tilted", 0.4),
    ];
    assert_eq!(threads, expected.map(|(name, long)| (name.to_owned(), long)));
    assert!(list("threads").all(|o| o["thread"] == "M5x0.8"));
    let mut overlaps: Vec<String> = list("overlaps").map(case).collect();
    overlaps.sort();
    let expected = "aside, bottoms, bottoms flat, collar, fork, fork below, half, hands, hands, head, joined, left, \
                    milled, new, pin, pitch, round tip, shank, short, sleeve, slotted, stud";
    assert_eq!(overlaps.join(", "), expected);
    let on_both: Vec<_> = list("threads").filter(|o| case(o) == "hands").map(|o| o["two"].as_str().unwrap()).collect();
    assert_eq!(on_both, ["hands low left nut:1/Body1", "hands high nut:1/Body1"]);
    assert_eq!(found["not_checked"], json!([]));
}

/// The copies of a thread go with the body they are copied from, also while the timeline is rolled back.
#[test]
fn a_copied_thread_stays_where_its_copy_is() {
    let host = open();
    let found = built(
        &host,
        r#"const long = design.userParameters.add("long", value("10 mm"), "mm", ""), s = sketch(); circle(s, 0, 0, 0.25)
        const bar = extrude(prof(s), "long").bodies.item(0), threads = root.features.threadFeatures, rows = root.features.rectangularPatternFeatures
        threads.add(threads.createInput(barrel(bar, 0.25), screw("M5x0.8", "6g", false)))
        const row = rows.add(rows.createInput(collection([bar]), root.xConstructionAxis, value("2"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
        const nut = sketch(); circle(nut, 2, 0, 0.5); circle(nut, 2, 0, 0.2)
        const ring = extrude(nut.profiles.toArray().find((p) => p.profileLoops.count === 2), "20 mm").bodies.item(0)
        threads.add(threads.createInput(barrel(ring, 0.2), screw("M5x0.8", "6H", true)))
        const told = () => { const { overlaps, threads } = ma.interference(); return [overlaps.length, ...threads.map((t) => t.length)] }
        const out = [told()]
        for (const [feature, much] of [[row, "12 mm"], [threads.item(0), "14 mm"]]) { feature.timelineObject.rollTo(true); long.expression = much; design.timeline.moveToEnd(); out.push(told()) }
        return out"#,
    );
    assert_eq!(found, json!([[0, 1], [0, 1.2], [0, 1.4]]));
}

/// A box that is turned, round a body, a face and an edge. The rod is cut off at 45 degrees.
#[test]
fn a_box_goes_along_any_axis() {
    let found = built(
        &open(),
        r#"const s = sketch(); circle(s, 0, 0, 0.5); const bar = extrude(prof(s), "40 mm").bodies.item(0)
        const v = sketch(root.xZConstructionPlane), P = (x, z) => v.modelToSketchSpace(point(x, 0, z)), at = [P(-1, 1), P(1, 3), P(1, 5), P(-1, 5)]
        at.forEach((p, i) => line(v, p, at[(i + 1) % 4])); const e = root.features.extrudeFeatures, i = e.createInput(prof(v), CUT)
        i.setSymmetricExtent(value("40 mm"), true); e.add(i)
        const V = (...p) => C.Vector3D.create(...p), side = barrel(bar, 0.5), rim = side.edges.toArray().find((e) => e.geometry.objectType.includes("Ellipse"))
        const round = (what, one, two) => { const b = app.measureManager.getOrientedBoundingBox(what, one, two); return [b.length, b.width, b.height, b.centerPoint.x, b.centerPoint.y, b.centerPoint.z, b.heightDirection.z].map((v) => Number(v.toFixed(9)) + 0) }
        const no = (work) => { try { work(); return "made" } catch (e) { return e.code } }
        return { up: round(side, V(0, 0, 2), V(0, 1, 0)), rim: round(rim, V(0, 0, 1), V(1, 0, 0)), along: round(rim, V(1, 0, 1), V(0, 1, 0)), body: round(bar, V(1, 0, 1), V(0, 1, 0)),
          no: [no(() => round(bar, V(1, 0, 1), V(1, 0, 0))), no(() => round(root, V(1, 0, 0), V(0, 1, 0)))], sort: app.measureManager.getOrientedBoundingBox(bar, V(1, 0, 0), V(0, 1, 0)).objectType }"#,
    );
    let half = 0.5_f64.sqrt();
    let near = |key: &str, wanted: [f64; 7]| {
        let got: Vec<f64> = serde_json::from_value(found[key].clone()).unwrap();
        assert!(got.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-8), "{key}: {got:?} {wanted:?}");
    };
    near("up", [2.5, 1.0, 1.0, 0.0, 0.0, 1.25, 0.0]);
    near("rim", [1.0, 1.0, 1.0, 0.0, 0.0, 2.0, 0.0]);
    // From (-0.5, 1.5) to (0.5, 2.5), which is along the box and thin the other way.
    near("along", [2.0 * half, 1.0, 0.0, 0.0, 0.0, 2.0, half]);
    // From the corner (-0.5, 0) to (0.5, 2.5) along, and from (0.5, 0) to the slanted face across: -0.5 to 3 and -0.5
    // to 2 of x + z and z - x, with the middles 1.25 and 0.75.
    near("body", [3.5 * half, 1.0, 2.5 * half, 0.25, 0.0, 1.0, half]);
    assert_eq!(found["no"], json!(["TYPE_ERROR", "NEEDS_FUSION"]));
    assert_eq!(found["sort"], "adsk::core::OrientedBoundingBox3D");
}

/// Any script can ask where the threads are, and is told when it asks for those of something else.
#[test]
fn threads_are_asked_of_a_component() {
    let found = run(
        &open(),
        r#"const no = (...of) => { try { return __mh.service("threads", ...of) } catch (e) { return e.code } }
        return [no(root), no(1), no(), no(design)]"#,
    );
    assert_eq!(found, json!([[], "TYPE_ERROR", "TYPE_ERROR", "TYPE_ERROR"]));
}

/// What two bodies have in common is a body to look at. Nothing is made on it, though the design has faces there too.
#[test]
fn a_face_of_what_overlaps_is_only_looked_at() {
    let host = open();
    let said = built(
        &host,
        r#"const slab = (x, h) => { const s = sketch(); rect(s, x, 0, x + 2, 1); return extrude(prof(s), h).bodies.item(0) }
        const input = design.createInterferenceInput(collection([slab(0, "10 mm"), slab(1, "5 mm")])), both = design.analyzeInterference(input).item(0).interferenceBody
        const face = both.faces.toArray().find(isPlane), edge = both.edges.item(0), { filletFeatures: fillets, shellFeatures: shells } = root.features
        const no = (work) => { try { work(); return "made" } catch (e) { return e.code } }
        return [both.faces.count, both.edges.count, both.vertices.count, face.edges.count, Math.abs(face.body.volume - 0.5) < 1e-9, edge.faces.count, edge.length > 0,
          no(() => sketch(face)), no(() => { const i = root.constructionPlanes.createInput(); i.setByOffset(face, value(1)); root.constructionPlanes.add(i) }), no(() => sketch().project(edge)),
          no(() => { const i = fillets.createInput(); i.edgeSetInputs.addConstantRadiusEdgeSet(collection([edge]), value(0.1), true); fillets.add(i) }),
          no(() => { const i = shells.createInput(collection([face]), true); i.insideThickness = value(0.1); shells.add(i) })]"#,
    );
    let refused = "NEEDS_FUSION";
    assert_eq!(said, json!([6, 12, 8, 4, true, 2, true, refused, refused, refused, refused, refused]));
}

/// Two bodies of a component have the same in common in every place where that is, and it is only worked out once.
#[test]
fn what_overlaps_in_a_component_does_in_its_copies() {
    let host = open();
    let found = built(
        &host,
        r#"const at = (x, turn = 0) => { const m = C.Matrix3D.create(); if (turn) m.setToRotation(turn, C.Vector3D.create(1, 2, 3), point(0, 0, 0)); m.translation = C.Vector3D.create(x, 0, 0); return m }
        const slab = (c, x, h) => { const s = c.sketches.add(c.xYConstructionPlane); rect(s, x, 0, x + 1, 1); c.features.extrudeFeatures.addSimple(prof(s), value(h), NEW) }
        const o = root.occurrences.addNewComponent(at(0)), c = o.component; slab(c, 0, 1); slab(c, 0.7, 2)
        slab(c.occurrences.addNewComponent(at(0.4)).component, 0, 0.5)
        for (const [x, turn] of [[5, 1], [10, 2.2]]) root.occurrences.addExistingComponent(c, at(x, turn))
        const all = root.allOccurrences.toArray().flatMap((o) => o.bRepBodies.toArray()), input = design.createInterferenceInput(collection(all))
        const found = design.analyzeInterference(input).toArray().map(({ interferenceBody: b }) => { const p = b.physicalProperties.centerOfMass; return [b.volume, p.x, p.y, p.z] })
        const places = root.occurrences.toArray().map((o) => o.transform2)
        return places.map((m) => [[0.3, 0.85, 0.5, 0.5], [0.3, 0.7, 0.5, 0.25], [0.35, 1.05, 0.5, 0.25]].map(([v, x, y, z]) => {
          const p = point(x, y, z); p.transformBy(m)
          return found.filter(([w, ...q]) => Math.abs(v - w) < 1e-9 && point(...q).distanceTo(p) < 1e-9).length
        }))"#,
    );
    assert_eq!(found, json!([[1, 1, 1], [1, 1, 1], [1, 1, 1]]));

    // Each is worked out once until the design changes, also one that cannot be.
    let again = "const input = design.createInterferenceInput(collection(root.allOccurrences.toArray().flatMap((o) => o.bRepBodies.toArray())))
        try { return design.analyzeInterference(input).count } catch (e) { return e.message }";
    assert_eq!(host.state().common.1.len(), 3);
    host.state().common.1.values_mut().for_each(|(_, found)| *found = Err("as it was".into()));
    assert!(run(&host, again).as_str().is_some_and(|said| said.ends_with("could not be worked out: as it was")));
    built(&host, "root.sketches.add(root.xYConstructionPlane)");
    assert_eq!(run(&host, again), 9);
}
