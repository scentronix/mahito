//! Unfold and refold, against what Fusion measured.

use std::f64::consts::FRAC_PI_2;

use mahito_model::{Document, Model};
use serde_json::{Value as Json, json};

use super::{TOOLS, is_near, made, near, refused};
use crate::tests::{open, run};

/// A plate with a flange on some of its edges, and what rolls it out and bends it again.
const FOLDS: &str = r#"
    const { unfoldFeatures: unfolds, refoldFeatures: refolds } = root.features
    const part = () => root.bRepBodies.item(0), told = () => measureBody(part())
    const under = () => part().faces.toArray().find((f) => isPlane(f) && Math.abs(f.pointOnFace.z) < 1e-6)
    const unfold = (bends = part().getBendFaces()[1]) => {
      const input = unfolds.createInput(under())
      if (bends) input.bendFaces = bends; else input.isUnfoldAllBends = true
      return unfolds.add(input)
    }
    const refold = (u) => refolds.add(refolds.createInput(u))
    const cut = (draw, how = CUT) => {
      const s = root.sketches.add(XY); draw(s)
      const all = root.features.extrudeFeatures, input = all.createInput(prof(s), how)
      if (how === CUT) input.setSymmetricExtent(value("40 mm"), true); else input.setDistanceExtent(false, value("2.5 mm"))
      return all.add(input)
    }
    const slot = (...at) => cut((s) => rect(s, ...at))
    const plate = (...edges) => { SM.base([0, 0, 6, 4]); SM.trim(); return edges.length ? SM.edge(edges.map(([x, y]) => SM.at(x, y, 0.25)), "15 mm") : null }
"#;

fn fold(script: &str) -> Json {
    made(&format!("{FOLDS}\n{script}"))
}

fn not_folded(code: &str, script: &str) -> String {
    refused(code, &format!("{FOLDS}\n{script}"))
}

/// The axes of a sketch on a wall of a cut are known, until that is moved along with its sheet.
#[test]
fn a_sketch_on_what_was_unfolded_is_refused() {
    let on = "plate([6, 2]); slot(1, 1, 2, 2); const wall = () => sketch(part().faces.toArray().find((f) => Math.abs(f.centroid.x - 1) < 1e-6)); wall();";
    fold(on);
    let said = not_folded("NEEDS_FUSION", &format!("{on} unfold(); wall()"));
    assert!(said.starts_with("A sketch on a body with a flange that was unfolded"), "{said}");
    let plane = "const planes = root.constructionPlanes, input = planes.createInput(); input.setByOffset(under(), value('10 mm')); planes.add(input)";
    fold(&format!("{on} {plane}"));
    let said = not_folded("NEEDS_FUSION", &format!("{on} refold(unfold()); {plane}"));
    assert!(said.contains("A construction plane on a body with a flange that was unfolded"), "{said}");
    // Not on another sheet, nor while the unfold is suppressed.
    let other = "const apart = SM.base([20, 0, 24, 4]).bodies.item(0), on = () => sketch(apart.faces.toArray().sort((a, b) => b.area - a.area)[0])";
    fold(&format!("{on} {other}; refold(unfold()); on()"));
    fold(&format!("{on} const u = unfold(); u.timelineObject.isSuppressed = true; wall()"));
}

/// How long the bend of these flanges is in the flat.
fn flat_bend(k: f64) -> f64 {
    FRAC_PI_2 * (0.25 + k * 0.25)
}

#[test]
fn a_bend_rolls_out_and_comes_back_as_it_was() {
    let got = fold(
        "plate([6, 2]); const was = told(), u = unfold(), open = told(), r = refold(u)
        const now = told(), two = SM.edge(SM.at(0, 2, 0.25), '15 mm'), both = told()
        const one = unfold(part().getBendFaces()[1].slice(0, 1)), half = told(); refold(one)
        return [was, open, now, both, half, told(), [u.name, r.name]]",
    );
    near(&got[1]["volume"], 7.565486677646158);
    near(&got[1]["area"], 66.30663675999239);
    assert_eq!((&got[1]["faces"], &got[1]["edges"]), (&json!({ "Plane": 14 }), &json!({ "Line3D": 28 })));
    near(&got[1]["max"][0], 7.565486677646163);
    near(&got[1]["max"][2], 0.25);
    assert_eq!(got[2], got[0]);
    // Of two bends one can be rolled out, and the other stays.
    assert_eq!(got[4]["faces"], json!({ "Cylinder": 2, "Plane": 20 }));
    assert_eq!(got[5], got[3]);
    assert_eq!(got[6], json!(["Unfold1", "Refold1"]));
}

/// They go by the same formula in Fusion, whatever the angle.
#[test]
fn a_teardrop_and_a_drawn_arc_roll_out() {
    let hem = "SM.base([0, 0, 6, 4]); SM.hem('Teardrop', SM.at(6, 2, 0.25), '2 mm', '14 mm', '1 mm')";
    let arc = "const s = sketch(), c = s.sketchCurves, t = Math.PI / 3, l = c.sketchLines.addByTwoPoints(point(0, 0, 0), point(4, 0, 0))
        const e = c.sketchArcs.addByCenterStartSweep(point(4, 1, 0), l.endSketchPoint, t).endSketchPoint, { x, y } = e.geometry
        c.sketchLines.addByTwoPoints(e, point(x + 2 * Math.cos(t), y + 2 * Math.sin(t), 0)); SM.contour(l, '20 mm')";
    for (part, volume, area, length) in [
        (hem, 7.928914281826756, 69.39577139552716, 7.928914281826724),
        (arc, 3.581194640914112, 33.230751768227, 7.162389281828224),
    ] {
        let got = fold(&format!(
            "{part}; const was = told(), input = unfolds.createInput(part().faces.toArray().filter(isPlane).sort((a, b) => b.area - a.area)[0])
            input.bendFaces = part().getBendFaces()[1]; const u = unfolds.add(input), open = told(); refold(u); return [was, open, told()]"
        ));
        near(&got[1]["volume"], volume);
        near(&got[1]["area"], area);
        near(&got[1]["max"][0], length);
        assert_eq!(got[2], got[0]);
    }
}

/// Whatever has bends, and however many: what stays in the flat is what was picked to stay.
#[test]
fn all_bends_at_once_come_back_where_they_were() {
    for script in [
        "plate([6, 2], [3, 4])",
        "plate([3, 4]); SM.hem('Open', SM.at(6, 2, 0.25), '8 mm', '2 mm')",
        "plate(); SM.hem('Rolled', SM.at(6, 2, 0.25), '2 mm', '270 deg')",
        "plate([6, 2]); SM.edge(SM.at(0, 2, 0.25), '30 mm')",
        "plate([6, 2], [0, 2], [3, 0], [3, 4])",
        "plate([6, 2]); SM.edge(SM.at(6, 2, 1.5), '10 mm')",
        "plate([6, 2]); slot(5.5, 1, 9, 1.5)",
        "SM.base([0, 0, 4, 4]); SM.trim(); SM.edge([SM.at(4, 2, 0.25), SM.at(2, 4, 0.25)], '15 mm')",
        "SM.contour(SM.path([[0, 0], [4, 0], [4, 4]], XZ), '20 mm')",
    ] {
        let got = fold(&format!("{script}; const was = told(); refold(unfold(null)); return [was, told()]"));
        assert_eq!(got[1], got[0], "{script}");
    }
}

/// A place `u` past the start of the bend in the flat is at the angle `u / (R + K T)` in it, and past its end up
/// the wall. So it moves with the K factor.
#[test]
fn what_is_cut_in_the_flat_bends_with_the_sheet() {
    let got = fold(
        "plate([6, 2]); const whole = told().volume, u = unfold(); slot(5.6, 0.5, 6.9, 0.8); slot(6.1, 1.2, 6.4, 1.5)
        cut((s) => s.sketchCurves.sketchCircles.addByCenterRadius(point(7.1, 3, 0), 0.2)); refold(u)
        const now = told(); SM.rule().kFactor = 0.3
        return [whole - now.volume, whole - told().volume, now.faces]",
    );
    let lost = |k: f64| {
        let bend = |angle: f64| 0.3 * angle * (0.5 * 0.5 - 0.25 * 0.25) / 2.0;
        let slot = 0.3 * 0.25 * (0.4 + 0.9 - flat_bend(k)) + bend(FRAC_PI_2);
        slot + bend(0.3 * FRAC_PI_2 / flat_bend(k)) + std::f64::consts::PI * 0.2 * 0.2 * 0.25
    };
    near(&got[0], lost(0.44));
    near(&got[1], lost(0.3));
    // The sides of the slots are planes, and the hole in the wall is a plain cylinder.
    assert_eq!(got[2], json!({ "Cylinder": 5, "Plane": 24 }));
}

/// A slot that was there before can divide the bend.
#[test]
fn a_divided_bend_rolls_out_and_comes_back() {
    let got = fold(
        "plate([6, 2]); slot(5.5, 1, 7, 1.5); const was = told(), u = unfold(part().faces.toArray().filter((f) => f.geometry.surfaceType === 1))
        const open = told(); refold(u); return [was, open, told()]",
    );
    near(&got[1]["volume"], 7.565486677646158 - 0.5 * 0.25 * (0.5 + flat_bend(0.44) + 1.0));
    assert_eq!(got[1]["faces"], json!({ "Plane": 26 }));
    assert_eq!(got[2], got[0]);
}

#[test]
fn an_unfold_says_what_it_was_made_from() {
    let got = fold(
        "plate([6, 2], [0, 2]); const [ok, inner, outer] = part().getBendFaces()
        const radii = [inner, outer].map((l) => l.map((f) => f.geometry.radius))
        const u = unfold(inner.slice(0, 1)), before = u.refoldFeature, r = refold(u), all = [unfolds, refolds].map((l) => [l.count, l.item(0).name])
        const own = u.bendFaces.length; u.timelineObject.rollTo(true); const still = u.stationaryFace.centroid.z; design.timeline.moveToEnd()
        return [ok, radii, before, u.refoldFeature.equals(r), r.unfoldFeature.equals(u), all, own, still, u.isUnfoldAllBends]",
    );
    is_near(&got[1][0], &[0.25, 0.25]);
    is_near(&got[1][1], &[0.5, 0.5]);
    assert_eq!((&got[0], &got[2], &got[3], &got[4]), (&json!(true), &Json::Null, &json!(true), &json!(true)));
    assert_eq!(got[5], json!([[1, "Unfold1"], [1, "Refold1"]]));
    assert_eq!((&got[6], &got[8]), (&json!(2), &json!(false)));
    near(&got[7], 0.0);
}

#[test]
fn a_fold_that_is_not_known_is_refused() {
    let flat = |what: &str| format!("plate([6, 2]); const u = unfold(); {what}; refold(u)");
    for script in [
        flat("cut((s) => s.sketchCurves.sketchCircles.addByCenterRadius(point(6.28, 2, 0), 0.1))"),
        flat("slot(2, -1, 3, 5)"),
        flat("slot(7, 1, 9, 2)").replace("slot(7, 1, 9, 2)", "cut((s) => rect(s, 7, 1, 9, 2), JOIN)"),
        flat("SM.edge(SM.at(3, 4, 0.25), '10 mm')"),
        "plate(); SM.hem('Rope', SM.at(6, 2, 0.25), '20 mm', '2 mm', '2 mm'); unfold()".to_owned(),
    ] {
        not_folded("NEEDS_FUSION", &script);
    }
    for script in [
        "plate([6, 2]); const u = unfold(); refold(u); refold(u)",
        "plate([6, 2]); unfold([])",
        "plate(); unfold(null)",
        "plate([6, 2]); unfold([under()])",
        "plate([6, 2], [0, 2]); const [, inner] = part().getBendFaces(); unfold(inner.slice(0, 1)); unfold(null)",
        "plate([6, 2]); const input = unfolds.createInput(flat(part(), 'x')); input.isUnfoldAllBends = true; unfolds.add(input)",
    ] {
        not_folded("MODEL_ERROR", script);
    }
}

/// In two components both can be flat at once. Without the first refold there is no second unfold.
#[test]
fn a_component_has_one_unfolded_body_at_a_time() {
    let two = "plate([6, 2]); SM.base([20, 0, 26, 4]); SM.edge(SM.at(26, 2, 0.25), '15 mm')
        const roll = (o, b) => { const u = o.features.unfoldFeatures, i = u.createInput(b.faces.toArray().filter(isPlane).sort((p, q) => q.area - p.area)[0]); i.bendFaces = b.getBendFaces()[1]; return u.add(i) }
        const [one, other] = root.bRepBodies.toArray();";
    let said = not_folded("MODEL_ERROR", &format!("{two} roll(root, one); roll(root, other)"));
    assert!(said.contains("Another body of this component is still unfolded"), "{said}");
    let got = fold(&format!(
        "{two} refold(roll(root, one)); const u = roll(root, other), states = () => [refolds.item(0), u].map((f) => f.healthState)
        const was = states(); refolds.item(0).isSuppressed = true; const off = [u.healthState, other.volume]; refolds.item(0).isSuppressed = false
        return [was, off, states(), other.volume]"
    ));
    // The plate, the wall and a quarter of a ring.
    let [open, folded] = [7.565486677646158, 6.0 + 1.0 + FRAC_PI_2 * 2.0 * (0.5 * 0.5 - 0.25 * 0.25)];
    assert_eq!(got[2], got[0]);
    assert_ne!(got[1][0], got[0][1]);
    near(&got[1][1], folded);
    near(&got[3], open);
    fold(&format!(
        "{two} const at = C.Matrix3D.create(), apart = root.occurrences.addNewSheetMetalComponent(at); apart.activate(); plate([6, 2])
        roll(root, one); roll(apart.component, apart.component.bRepBodies.item(0))"
    ));
}

#[test]
fn a_refold_goes_with_its_unfold_and_comes_back_from_a_file() {
    let host = open();
    run(&host, &format!("{TOOLS}{FOLDS}plate([6, 2]); const u = unfold(); slot(6.3, 1, 7, 2); refold(u); return 1"));
    let sizes = |m: &Model| m.bodies().iter().map(|b| b.solid.facet_volume().to_bits()).collect::<Vec<_>>();
    let model = host.model();
    let again = Model::new(Document::from_json(&model.doc.to_json()).unwrap()).unwrap();
    assert_eq!(sizes(&again), sizes(&model));
    let (told, _) = Model::from_outline(&model.outline()).unwrap();
    assert!((told.bodies()[0].brep().volume - model.bodies()[0].brep().volume).abs() < 1e-9);

    let got = run(
        &host,
        "const f = root.features; f.unfoldFeatures.item(0).deleteMe()
        const r = f.refoldFeatures.item(0); return [r.healthState, r.unfoldFeature]",
    );
    assert_eq!(got[0], 2);
}
