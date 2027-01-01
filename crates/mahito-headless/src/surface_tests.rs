//! Bodies that are surfaces. Their shape is held to Fusion by the cases of parity called `surface_`.

use mahito_model::Document;
use mahito_script::{Job, Options, execute};
use serde_json::{Value as Json, json};

use super::*;
use crate::tests::{built, open};

const BENT: &str = "const bent = (s = sketch()) => SF.open(SF.lines(s, [[0, 0], [4, 0], [4, 3]])[0]);";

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
