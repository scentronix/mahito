//! Bodies that are surfaces. Their shape is held to Fusion by the cases of parity called `surface_`.

use mahito_model::Document;
use mahito_script::{Job, Options, execute};
use serde_json::{Value as Json, json};

use super::*;
use crate::tests::{built, open};

const BENT: &str = "const bent = (s = sketch()) => SF.open(SF.lines(s, [[0, 0], [4, 0], [4, 3]])[0]);";

/// A plate of 4 x 3 cm and a line of 1 cm in it, a quarter of the way.
const LINE: &str = "const b = SF.sheet([[0, 0], [4, 0], [4, 3], [0, 3]]), cut = line(sketch(), point(1, 1, 0), point(1, 2, 0));
    const occ = () => { const c = root.occurrences.addNewComponent(C.Matrix3D.create()).component, s = c.sketches.add(c.xYConstructionPlane)
        c.features.patchFeatures.add(c.features.patchFeatures.createInput(circle(s, 30, 0, 1), NEW)) };";

/// What a script is refused with. It leaves no feature that does not work out.
fn refused(script: &str) -> [String; 2] {
    let host = open();
    built(&host, "box(20, 0, 22, 2, '10 mm')");
    let script = format!("{}\n{BENT}{script}", include_str!("../../../parity/lib.js"));
    let report = execute(&(host.clone() as Arc<dyn Host>), Job::Script(&script), &Options::default());
    assert_eq!(report["ok"], false, "{script}");
    let model = host.model();
    assert!(model.doc.timeline.iter().all(|f| model.issue(&f.id).is_none()));
    ["code", "message"].map(|part| report["error"][part].as_str().unwrap().to_owned())
}

#[test]
fn what_has_no_rule_is_refused() {
    for (script, says) in [
        // It encloses as much on one side of the line between its ends as on the other.
        ("SF.extrude(SF.open(SF.lines(sketch(), [[0, 0], [2, 0], [2, 1], [4, 1]])[0]), '10 mm')", "both sides"),
        ("SF.extrude(SF.open(SF.lines(sketch(), [[0, 0], [1, 2], [2, -2], [3, 0.5]])[0]), '10 mm')", "both sides"),
        (
            "SF.extrude(bent(), (i) => i.setTwoSidesExtent(F.DistanceExtentDefinition.create(value('10 mm')),
                F.DistanceExtentDefinition.create(value('-4 mm'))))",
            "does not come past its sketch",
        ),
        (
            "const one = SF.extrude(bent(), '10 mm').bodies.item(0)
             root.createBRepEdgeProfile(one.edges.toArray().find((e) => e.faces.count === 1), false)",
            "the edges of a surface",
        ),
        (
            "SF.patch(SF.extrude(bent(), '10 mm').bodies.item(0).edges.toArray().find((e) => e.faces.count === 1))",
            "not flat",
        ),
        (
            "const s = sketch(), a = line(s, point(0, 0, 0), point(3, 0, 0)), b = line(s, a.endSketchPoint, point(3, 2, 0))
             SF.patch(collection([a, b, line(s, a.startSketchPoint, b.endSketchPoint)]))",
            "not all drawn the same way round",
        ),
        (&format!("{LINE} SF.trim(cut, () => true)"), "Trimming all"),
        (&format!("{LINE} const o = occ(); SF.trim(cut, () => true)"), "another component"),
        (&format!("{LINE} const e = SF.near(b, [4, 1.5, 0], [2, 3, 0]); SF.extend(e, '5 mm', 1)"), "meet at a corner"),
        (&format!("{LINE} SF.extend(SF.near(b, [4, 1.5, 0]), '-5 mm', 1)"), "backwards"),
        (
            "fillet([SF.extrude(bent(), '10 mm').bodies.item(0).edges.toArray().find((e) => e.faces.count === 2)], '5 mm')",
            "A fillet on a surface body",
        ),
        (
            "const b = SF.extrude(bent(), '10 mm').bodies.item(0), s = sketch(); rect(s, 1, -1, 2, 1)
             const list = root.features.extrudeFeatures, i = list.createInput(prof(s), JOIN); i.participantBodies = [b]
             i.setDistanceExtent(false, value('5 mm')); list.add(i)",
            "Joining something to a surface body",
        ),
    ] {
        let [code, message] = refused(script);
        assert_eq!(code, "NEEDS_FUSION", "{script}: {message}");
        assert!(message.contains(says), "{message}");
    }
}

#[test]
fn what_fusion_refuses_is_refused() {
    for (script, says) in [
        ("extrude(bent(), '10 mm')", "Open profile cannot be the input of a solid extrude"),
        (
            "const i = root.features.extrudeFeatures.createInput(bent(), JOIN); i.isSolid = false
             i.setDistanceExtent(false, value('10 mm')); root.features.extrudeFeatures.add(i)",
            "can only be a new body",
        ),
        ("SF.extrude(line(sketch(), point(0, 0, 0), point(1, 0, 0)), '10 mm')", "profile must be a Profile"),
        ("SF.extrude(bent(), '0 mm')", "no height"),
        (
            "SF.revolve(SF.open(line(sketch(), point(-1, 0, 0), point(1, 1, 0))), root.yConstructionAxis, '90 deg')",
            "crosses",
        ),
        (
            "const l = line(sketch(), point(0, 0, 0), point(0, 2, 0)); SF.revolve(SF.open(l), root.yConstructionAxis, '90 deg')",
            "crosses",
        ),
        ("root.createBRepEdgeProfile(root.bRepBodies.item(0).edges.item(0), true)", "a free edge"),
        ("SF.patch(SF.lines(sketch(), [[0, 0], [4, 0], [4, 3]])[0])", "has to close"),
        ("SF.patch(root.bRepBodies.item(0).edges.item(0))", "an edge with one face"),
        (
            "root.features.patchFeatures.createInput(SF.lines(sketch(), [[0, 0], [4, 0], [4, 3]], true)[0], JOIN)",
            "a body of its own",
        ),
        (&format!("{LINE} SF.trim(cut, () => false)"), "No cells are selected"),
        (&format!("{LINE} SF.trim(root.bRepBodies.item(0), () => true)"), "A solid cannot trim"),
        (&format!("{LINE} SF.trim(line(sketch(), point(9, 0, 0), point(9, 1, 0)), () => true)"), "does not cut"),
        (&format!("{LINE} SF.extend(SF.near(b, [4, 1.5, 0]), '-5 mm')"), "above zero"),
        ("SF.extend([root.bRepBodies.item(0).edges.item(0)], '5 mm')", "a free edge"),
    ] {
        let [code, message] = refused(script);
        assert_ne!(code, "NEEDS_FUSION", "{script}: {message}");
        assert!(message.contains(says), "{message}");
    }
}

/// Only a document that has one cannot be read by the versions before.
#[test]
fn a_surface_takes_a_format_of_its_own() {
    let format = |script: &str| {
        let host = open();
        built(&host, &format!("{BENT}{script}"));
        let text = host.model().doc.to_json();
        assert_eq!(Document::from_json(&text).unwrap().to_json(), text);
        serde_json::from_str::<Json>(&text).unwrap()["mahito"].as_u64().unwrap()
    };
    assert!(format("bent(); box(0, 0, 1, 1, '10 mm')") < 7);
    assert_eq!(format("SF.extrude(bent(), '10 mm')"), 7);
    assert_eq!(format("SF.patch(circle(sketch(), 0, 0, 1))"), 7);
    assert_eq!(
        format("const s = sketch(); circle(s, 3, 0, 1); SF.revolve(prof(s), root.yConstructionAxis, '90 deg')"),
        7
    );
}

/// A curve that is taken from its chain leaves the body out, until it is back.
#[test]
fn a_chain_that_comes_apart_is_an_issue() {
    let host = open();
    built(&host, &format!("{BENT}SF.extrude(bent(), '10 mm')"));
    let edited = "const at = root.sketches.item(0).sketchCurves.sketchLines.item(1)";
    let left = built(&host, &format!("{edited}; at.deleteMe(); return root.bRepBodies.count"));
    assert_eq!(left, 0);
    let model = host.model();
    assert!(model.issue(&model.doc.timeline[1].id).is_some());
}

/// What is trimmed and made larger follows its dimensions, and a cell is a body of its own to look at.
#[test]
fn a_trim_and_an_extend_follow_what_is_before_them() {
    let host = open();
    let told = built(
        &host,
        &format!(
            "{LINE} const e = SF.extend(SF.near(b, [4, 1.5, 0]), '10 mm')
             const list = root.features.trimFeatures, input = list.createInput(cut), cells = input.bRepCells.toArray()
             const seen = cells.map((c) => [c.isSelected, c.cellBody.isSolid, c.cellBody.area])
             input.cancel()
             const t = SF.trim(cut, (c) => c.x < 1), sizes = [b.area]
             e.distance.expression = '20 mm'; sizes.push(b.area)
             t.isSuppressed = true; sizes.push(b.area)
             return [seen, [e.name, t.name, root.features.patchFeatures.item(0).name], sizes]"
        ),
    );
    assert_eq!(told[1], json!(["Extend1", "Trim1", "SurfacePatch1"]));
    let near = |is: &Json, wanted: &[f64]| {
        let is: Vec<f64> = is.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(is.len() == wanted.len() && is.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-9), "{is:?}");
    };
    near(&told[2], &[12.0, 15.0, 18.0]);
    let mut areas: Vec<Json> = told[0].as_array().unwrap().iter().map(|c| c[2].clone()).collect();
    areas.sort_by(|a, b| a.as_f64().unwrap().total_cmp(&b.as_f64().unwrap()));
    near(&json!(areas), &[3.0, 12.0]);
    assert!(told[0].as_array().unwrap().iter().all(|c| c[0] == false && c[1] == false));
    let text = host.model().doc.to_json();
    assert_eq!(Document::from_json(&text).unwrap().to_json(), text);
}

/// In STEP it is an open shell in a representation of its own, beside that of the solids. In 3MF it is no model, which
/// would have to be closed.
#[test]
fn files_tell_a_surface_from_a_solid() {
    let host = open();
    built(&host, &format!("{BENT}SF.extrude(bent(), '10 mm'); box(20, 0, 22, 2, '10 mm')"));
    let mut state = host.state().clone();
    let all = Obj::Component(mahito_model::doc::ROOT.into());
    let parts = state.parts(&all).unwrap();
    let text = export::three_mf_model("both", &parts);
    assert_eq!(["surface", "model"].map(|kind| text.matches(&format!("type=\"{kind}\"")).count()), [1, 1]);
    assert_eq!(export::stl(&parts[..1], true).len(), 84 + 4 * 50);

    let step = export::step(&state.products(&all).unwrap()).unwrap();
    let count = |what: &str| step.matches(what).count();
    assert_eq!(
        (count("SHELL_BASED_SURFACE_MODEL('Body1',"), count("OPEN_SHELL("), count("MANIFOLD_SOLID_BREP(")),
        (1, 1, 1)
    );
    assert_eq!((count("=SHAPE_REPRESENTATION("), count("=ADVANCED_BREP_SHAPE_REPRESENTATION(")), (1, 1));
    assert_eq!((count("ADVANCED_FACE("), count("=SHAPE_REPRESENTATION_RELATIONSHIP(")), (8, 1));
}

#[test]
fn a_measure_tells_a_surface() {
    let told = built(
        &open(),
        &format!(
            "{BENT}SF.extrude(bent(), '10 mm'); box(20, 0, 22, 2, '10 mm'); return ma.measure({{ each_face: true }})"
        ),
    );
    let [surface, solid] = [&told[0], &told[1]];
    assert_eq!((&surface["solid"], &surface["volume"], &surface["mass"]), (&json!(false), &json!(0), &json!(0)));
    assert!((surface["area"].as_f64().unwrap() - 7.0).abs() < 1e-9);
    assert_eq!(surface["each_face"][0]["looks"][1], json!([0, -1, 0]));
    assert_eq!((&solid["solid"], &solid["each_face"][0]["looks"]), (&Json::Null, &Json::Null));
}
