//! Sheet metal against the formulas that were measured in Fusion, and a few of its own numbers.

use std::f64::consts::PI;

use mahito_model::{Document, Model};
use serde_json::{Value as Json, json};

use crate::tests::{open, run};

mod flat;
mod unfold;

/// The short builders that the parity cases use.
const TOOLS: &str = include_str!("../../../../parity/lib.js");

fn made(script: &str) -> Json {
    run(&open(), &format!("{TOOLS}\n{script}"))
}

/// The error of a script that has to fail with this code.
fn refused(code: &str, script: &str) -> String {
    let said =
        made(&format!("try {{ {script} }} catch (e) {{ return [e.code, e.message, e.hint ?? ''] }}\nreturn null"));
    assert_eq!(said[0], code, "{said} of {script}");
    said[1].as_str().unwrap_or_default().to_owned()
}

fn near(got: &Json, want: f64) {
    let got = got.as_f64().unwrap_or(f64::NAN);
    assert!((got - want).abs() < 2e-6 * want.abs().max(1.0), "{got}, wanted {want}");
}

#[test]
fn a_base_flange_is_as_thick_as_its_rule_says() {
    let got = made(
        r#"const f = SM.base([0, 0, 6, 4]), b = f.bodies.item(0)
        const z = () => { const { minPoint, maxPoint } = b.boundingBox; return [minPoint.z, maxPoint.z, b.volume, b.faces.count, b.isSheetMetal] }
        const first = z()
        SM.rule().thickness.expression = "2 mm"
        return [first, z(), SM.rule().name, SM.rule().bendRadius.value, SM.rule().reliefRemnant.expression]"#,
    );
    near(&got[0][2], 6.0);
    assert_eq!((&got[0][3], &got[0][4]), (&json!(6), &json!(true)));
    near(&got[1][1], 0.2);
    near(&got[1][2], 4.8);
    assert_eq!((&got[2], &got[4]), (&json!("Steel"), &json!("Thickness * 2")));
    near(&got[3], 0.2);
}

#[test]
fn a_base_flange_goes_to_the_side_it_is_told() {
    let got = made(
        r#"return ["SideOne", "SideTwo", "Centered"].map((side) => {
          const { minPoint: a, maxPoint: b } = SM.base([0, 0, 6, 4], side).bodies.item(0).boundingBox
          return [a.z, b.z]
        })"#,
    );
    for (got, want) in got.as_array().unwrap().iter().zip([[0.0, 0.25], [-0.25, 0.0], [-0.125, 0.125]]) {
        near(&got[0], want[0]);
        near(&got[1], want[1]);
    }
}

#[test]
fn a_rule_is_shared_and_follows_a_parameter() {
    let host = open();
    let got = run(
        &host,
        &format!(
            r#"{TOOLS}
            const parts = [0, 1].map(() => {{
              const o = root.occurrences.addNewSheetMetalComponent(C.Matrix3D.create())
              o.activate()
              SM.base([0, 0, 6, 4])
              return o.component
            }})
            const volumes = () => parts.map((p) => p.bRepBodies.item(0).volume)
            const own = parts.map((p) => p.activeSheetMetalRule), all = design.designSheetMetalRules
            own[0].thickness.expression = "1 mm"
            const apart = volumes(), thin = all.addByCopy(own[1], "thin")
            const t = design.userParameters.add("t", value("2 mm"), "mm", "")
            thin.thickness.expression = "t"
            for (const p of parts) p.activeSheetMetalRule = thin
            const shared = volumes()
            t.expression = "3 mm"; t.name = "gauge"
            let kept
            try {{ kept = t.deleteMe() }} catch (e) {{ kept = false }}
            return {{ apart, shared, after: volumes(), text: thin.thickness.expression, kept, used: own[0].isUsed, count: all.count }}"#
        ),
    );
    for (key, want) in [("apart", [2.4, 6.0]), ("shared", [4.8, 4.8]), ("after", [7.2, 7.2])] {
        near(&got[key][0], want[0]);
        near(&got[key][1], want[1]);
    }
    assert_eq!((&got["text"], &got["kept"]), (&json!("gauge"), &json!(false)));
    assert_eq!((&got["used"], &got["count"]), (&json!(false), &json!(3)));

    // The file says all of it, in a format that an older Mahito does not take for something it knows.
    let model = host.model();
    let text = model.doc.to_json();
    assert!(text.contains("\"mahito\": 6"), "{text}");
    let again = Model::new(Document::from_json(&text).unwrap()).unwrap();
    let sizes = |m: &Model| m.bodies().iter().map(|b| b.solid.facet_volume().to_bits()).collect::<Vec<_>>();
    assert_eq!(sizes(&again), sizes(&model));
    let (told, _) = Model::from_outline(&model.outline()).unwrap();
    assert_eq!(told.doc.rules, model.doc.rules);
    assert_eq!(sizes(&told), sizes(&model));
}

#[test]
fn sheet_metal_that_fusion_would_refuse_or_make_otherwise_is_refused() {
    let input = "const s = root.sketches.add(root.xYConstructionPlane), l = s.sketchCurves.sketchLines
        l.addTwoPointRectangle(point(0, 0, 0), point(2, 2, 0)); l.addTwoPointRectangle(point(3, 0, 0), point(5, 2, 0))
        const input = SM.flanges().createBaseFlangeInput(s.profiles.toArray());";
    refused("NEEDS_FUSION", &format!("{input} SM.flanges().add(input)"));
    refused("NEEDS_FUSION", &format!("{input} input.operation = F.FeatureOperations.JoinFeatureOperation"));
    refused("NEEDS_FUSION", "design.librarySheetMetalRules.itemByName('Aluminum (mm)')");
    refused("MODEL_ERROR", "design.librarySheetMetalRules.itemByName('Steel (mm)').kFactor = 0.3");
    let steel = "design.librarySheetMetalRules.itemByName('Steel (mm)')";
    for asked in ["count", "item(0)", "itemByName('Steel (mm)')", &format!("addByCopy({steel}, 'thin')")] {
        refused("FUSION_ERROR", &format!("design.designSheetMetalRules.{asked}"));
    }
    let said = refused(
        "MODEL_ERROR",
        "const o = root.occurrences.addNewSheetMetalComponent(C.Matrix3D.create()), own = o.component
        const s = own.sketches.add(own.xYConstructionPlane)
        s.sketchCurves.sketchLines.addTwoPointRectangle(point(0, 0, 0), point(2, 2, 0))
        const f = own.features.flangeFeatures; f.add(f.createBaseFlangeInput([s.profiles.item(0)]))",
    );
    assert!(said.contains("active component"), "{said}");
    refused("BAD_EXPRESSION", "SM.base([0, 0, 1, 1]); SM.rule().thickness.expression = '0 mm'");
}

/// One that cannot be made leaves no rule behind either.
#[test]
fn a_base_flange_that_fails_leaves_the_design_as_it_was() {
    let host = open();
    run(
        &host,
        &format!(
            "{TOOLS}\nconst s = root.sketches.add(root.xYConstructionPlane), l = s.sketchCurves.sketchLines
            l.addTwoPointRectangle(point(0, 0, 0), point(2, 2, 0)); l.addTwoPointRectangle(point(3, 0, 0), point(5, 2, 0))
            try {{ SM.flanges().add(SM.flanges().createBaseFlangeInput(s.profiles.toArray())) }} catch {{}}"
        ),
    );
    let doc = host.model().doc;
    assert!(doc.rules.is_empty() && doc.components[0].rule.is_none() && doc.timeline.len() == 1);
}

/// The way y points in a new sketch on some faces, by their middles, as Fusion measured it.
#[test]
fn a_sketch_on_sheet_metal_lies_as_in_fusion() {
    let plate = "SM.base([1, 1, 7, 5]);";
    let four =
        format!("{plate} SM.trim(); SM.edge([[7, 3], [1, 3], [4, 1], [4, 5]].map((p) => SM.at(...p, 0.25)), '15 mm')");
    let open = format!("{plate} SM.hem('Open', SM.at(4, 5, 0.25), '8 mm', '2 mm')");
    let rolled = format!("{plate} SM.hem('Rolled', SM.at(4, 5, 0.25), '2 mm', '270 deg')");
    let contour = "SM.contour(SM.path([[1, 1], [5, 1], [5, 4], [8, 6]]), '-20 mm')";
    type Seen = [[f64; 3]; 2];
    let parts: [(&str, &[Seen]); 5] = [
        (
            "SM.base([1, 1, 7, 5], 'SideTwo')",
            &[[[4.0, 1.0, -0.125], [0.0, 0.0, -1.0]], [[4.0, 3.0, 0.0], [0.0, 1.0, 0.0]]],
        ),
        (
            &four,
            &[
                // Both sides of a wall have the y of the plate, bent up with them.
                [[4.0, 5.25, 1.0], [0.0, 0.0, 1.0]],
                [[4.0, 0.5, 1.0], [0.0, 0.0, -1.0]],
                [[7.5, 3.0, 1.0], [0.0, 1.0, 0.0]],
                // Its edges go from the inner side to the outer.
                [[0.625, 3.0, 1.5], [-1.0, 0.0, 0.0]],
                [[7.036612, 0.625, 0.5], [0.0, -1.0, 0.0]],
                // The end of a bend goes by its normal alone.
                [[0.752426, 1.0, 0.252426], [1.0, 0.0, 0.0]],
            ],
        ),
        (&open, &[[[4.0, 4.775, 0.7], [0.0, -1.0, 0.0]], [[4.0, 4.55, 0.575], [0.0, 0.0, 1.0]]]),
        (&rolled, &[[[4.0, 4.675, 0.45], [0.0, -1.0, 0.0]]]),
        (
            contour,
            &[
                [[5.0, 2.491204, -1.0], [0.0, 0.0, -1.0]],
                [[1.0, 0.875, -1.0], [0.0, 1.0, 0.0]],
                [[8.069338, 5.895994, -1.0], [-0.5547, 0.83205, 0.0]],
            ],
        ),
    ];
    for (part, faces) in parts {
        for [at, y] in faces {
            let got = made(&format!(
                "{part}; const off = (f) => Math.hypot(...{at:?}.map((v, i) => v - f.centroid.asArray()[i]))
                const f = SM.home().bRepBodies.item(0).faces.toArray().find((f) => isPlane(f) && off(f) < 1e-5)
                const s = SM.home().sketches.addWithoutEdges(f), m = s.yDirection; return [m.x, m.y, m.z]"
            ));
            for i in 0..3 {
                near(&got[i], y[i]);
            }
        }
    }
}

/// They were not measured where a flange cuts into its sheet, as beside one that is narrower than its edge.
#[test]
fn nothing_goes_on_the_relief_of_a_flange() {
    let part = r#"SM.base([0, 0, 6, 4]); SM.edge(SM.at(6, 2, 0.25), "15 mm", (i) => {
          const l = i.edgeDefinitions, { edge } = l.item(0); l.item(0).deleteMe(); l.addSymmetricEdge(edge, value("10 mm"))
        })
        const face = SM.home().bRepBodies.item(0).faces.toArray().find((f) => isPlane(f) && Math.abs(f.centroid.x - 5.875) < 1e-6 && f.centroid.y > 3)
        const planes = SM.home().constructionPlanes, input = planes.createInput(); input.setByOffset(face, value("10 mm"))"#;
    for (script, what) in [("sketch(face)", "A sketch"), ("planes.add(input)", "A construction plane")] {
        let said = refused("NEEDS_FUSION", &format!("{part}; {script}"));
        assert!(said.contains(&format!("{what} on a face that a flange cut into its sheet")), "{said}");
    }
}

/// It slides along when the sheet gets thicker, and turns with its wall, as Fusion measured it.
#[test]
fn a_sketch_on_a_wall_goes_along_with_it() {
    let got = made(
        r#"SM.base([1, 1, 7, 5]); const f = SM.edge(SM.at(7, 3, 0.25), "15 mm")
        const s = sketch(SM.home().bRepBodies.item(0).faces.toArray().find((f) => isPlane(f) && Math.abs(f.centroid.x - 7.5) < 1e-6))
        const seen = () => [s.xDirection, s.origin].flatMap((p) => [p.x, p.y, p.z])
        SM.rule().thickness.expression = "4 mm"; const thick = seen(); SM.rule().thickness.expression = "2.5 mm"
        f.definition.angle.expression = "120 deg"; const turned = seen(); f.definition.angle.expression = "90 deg"
        return [thick, turned, seen()]"#,
    );
    for (got, want) in got.as_array().unwrap().iter().zip([
        [0.0, 0.0, -1.0, 7.8, 0.0, 0.0],
        [0.5, 0.0, -0.866025, 7.274519, 3.0, 1.024519],
        [0.0, 0.0, -1.0, 7.5, 3.0, 1.0],
    ]) {
        (0..6).for_each(|i| near(&got[i], want[i]));
    }
}

/// What Fusion measured: 6 x 4 cm of 2.5 mm, with a flange of 15 mm.
#[test]
fn an_edge_flange_is_what_fusion_makes() {
    let got = made(
        r#"SM.base([0, 0, 6, 4]); SM.trim()
        const f = SM.edge(SM.at(6, 2, 0.25), "15 mm"), b = measureBody(f.bodies.item(0))
        const all = () => measureBody(SM.home().bRepBodies.item(0))
        f.deleteMe()
        SM.edge([SM.at(6, 2, 0.25), SM.at(0, 2, 0.25), SM.at(3, 0, 0.25), SM.at(3, 4, 0.25)], "15 mm")
        return [b, all().faces]"#,
    );
    near(&got[0]["volume"], 7.589049);
    assert_eq!(got[0]["faces"], json!({ "Cylinder": 2, "Plane": 12 }));
    assert_eq!((&got[0]["edges"], &got[0]["vertices"]), (&json!({ "Arc3D": 4, "Line3D": 24 }), &json!(16)));
    // The top edge bends up.
    near(&got[0]["max"][2], 1.5);
    assert_eq!(got[1], json!({ "Cylinder": 8, "Plane": 38 }));
}

/// The bend begins where its position says, and the wall is as long as its height leaves it.
#[test]
fn an_edge_flange_follows_its_rule_and_its_parameters() {
    let host = open();
    let got = run(
        &host,
        &format!(
            r#"{TOOLS}
            SM.base([0, 0, 6, 4])
            const f = SM.edge(SM.at(6, 2, 0), "20 mm", (input) => {{
              input.angle = value("60 deg")
              input.bendPositionType = F.BendPositionTypes.InsideBendPositionType
              input.heightDatumType = F.FlangeHeightDatumTypes.InnerFacesFlangeHeightDatumType
            }})
            const r = SM.rule(), out = [], now = () => {{ const b = SM.home().bRepBodies.item(0); out.push([b.volume, b.boundingBox.maxPoint.z, f.healthState]) }}
            now()
            r.thickness.expression = "3 mm"; r.bendRadius.expression = "1 mm"; now()
            f.definition.angle.expression = "-90 deg"; f.definition.distance.expression = "25 mm"; now()
            f.bendRadiusOverride.isOverridden || out.push("rule")
            return out"#
        ),
    );
    let volume = |t: f64, r: f64, a: f64, h: f64| {
        let half = (a / 2.0).tan();
        let bend = a * ((r + t).powi(2) - r * r) / 2.0;
        4.0 * ((6.0 - (r + t) * half) * t + (h - r * half) * t + bend)
    };
    let third = std::f64::consts::FRAC_PI_3;
    // The bottom edge bends down, and a negative angle turns that round.
    for (got, (v, top)) in got.as_array().unwrap().iter().zip([
        (volume(0.25, 0.25, third, 2.0), 0.25),
        (volume(0.3, 0.1, third, 2.0), 0.3),
        (volume(0.3, 0.1, std::f64::consts::FRAC_PI_2, 2.5), 0.3 + 0.1 + 2.5 - 0.1),
    ]) {
        near(&got[0], v);
        near(&got[1], top);
        assert_eq!(got[2], json!(0));
    }
    assert_eq!(got[3], "rule");

    // The file and an outline make the same.
    let model = host.model();
    let sizes = |m: &Model| m.bodies().iter().map(|b| b.solid.facet_volume().to_bits()).collect::<Vec<_>>();
    let again = Model::new(Document::from_json(&model.doc.to_json()).unwrap()).unwrap();
    assert_eq!(sizes(&again), sizes(&model));
    let (told, _) = Model::from_outline(&model.outline()).unwrap();
    assert!((told.bodies()[0].brep().volume - model.bodies()[0].brep().volume).abs() < 1e-9);
}

/// Beside a flange that is not as wide as its edge the sheet gets a slot, and loses what is left if that is
/// too little.
#[test]
fn a_flange_of_part_of_an_edge_has_reliefs() {
    let got = made(
        r#"SM.base([0, 0, 6, 4])
        const make = (set) => {
          const f = SM.edge(SM.at(6, 2, 0.25), "15 mm", (input) => {
            const list = input.edgeDefinitions, { edge } = list.item(0)
            list.item(0).deleteMe()
            set(list, edge)
          }), b = measureBody(f.bodies.item(0)), out = [b.volume, b.faces, b.edges.Line3D + b.edges.Arc3D, b.vertices, b.min[1], b.max[1]]
          f.deleteMe()
          return out
        }
        const half = make((list, e) => list.addSymmetricEdge(e, value("10 mm")))
        const r = SM.rule()
        r.reliefShape = F.BendReliefShapes.RoundBendReliefShape
        const round = make((list, e) => list.addTwoOffsetsEdge(e, value("-6 mm"), value("-10 mm")))
        return [half, round]"#,
    );
    let section = 0.25 + std::f64::consts::FRAC_PI_2 * 0.09375;
    near(&got[0][0], 6.0 + 2.0 * section - 2.0 * 0.25 * 0.125 * 0.25);
    assert_eq!(got[0][1], json!({ "Cylinder": 2, "Plane": 20 }));
    assert_eq!((&got[0][2], &got[0][3]), (&json!(52), &json!(32)));
    // 6 mm less 2.5 for the slot leaves 3.5, which is not more than the 5 mm that go too. The corner beside
    // the flange keeps its quarter circle.
    let quarter = 0.125 * 0.125 * (1.0 - std::f64::consts::FRAC_PI_4);
    let slot = PI * 0.125 * 0.125 / 2.0;
    near(&got[1][0], 6.0 + 2.4 * section - (0.6 * 0.125 - quarter + slot) * 0.25);
}

/// The square that a rule cuts out where two bends meet, and a later flange beside an older one.
#[test]
fn corners_are_as_the_rule_says() {
    let got = made(
        r#"SM.base([0, 0, 6, 4]); SM.trim()
        const volume = () => SM.home().bRepBodies.item(0).volume, edges = () => [SM.at(6, 2, 0.25), SM.at(3, 4, 0.25)]
        const trimmed = SM.edge(edges(), "15 mm"), out = [volume()], r = SM.rule()
        r.twoBendReliefShape = F.TwoBendReliefShapes.SquareTwoBendReliefShape
        r.twoBendReliefPlacement = F.TwoBendReliefPlacements.IntersectionTwoBendReliefPlacement
        out.push(volume())
        trimmed.deleteMe()
        SM.edge(edges()[0], "15 mm")
        SM.edge(edges()[1], "15 mm", (f) => { f.bendPositionType = F.BendPositionTypes.TangentToSideBendPositionType })
        return [...out, volume()]"#,
    );
    let (t, r, bend) = (0.25_f64, 0.25_f64, std::f64::consts::FRAC_PI_2 * 0.09375);
    let end = r - t / std::f64::consts::SQRT_2;
    near(&got[0], 6.0 + 10.0 * bend + t * (10.0 + 2.0 * end));
    let e = 0.5 * (1.0 - std::f64::consts::FRAC_PI_2 * (r + 0.44 * t));
    let (long, high) = (10.0 - 2.0 * e, 1.0 - e);
    near(&got[1], 6.0 - e * e * t + long * bend + t * (long * e + (10.0 + 2.0 * end) * high));
    // Set back by 5 mm, it takes the plate and the older bend there, but not the older wall.
    near(&got[2], 6.0 - 6.0 * 0.5 * t + (4.0 - 0.5) * bend + 4.0 * t + 6.0 * (bend + t));
}

#[test]
fn edge_flanges_that_are_not_known_are_refused() {
    let plate = "SM.base([0, 0, 6, 4]);";
    refused("MODEL_ERROR", &format!("{plate} SM.edge(SM.at(6, 2, 0.25), '4 mm')"));
    let flat = format!("{plate} SM.edge(SM.at(6, 2, 0.25), '15 mm', (f) => {{ f.angle = value('0 deg') }})");
    assert!(refused("NEEDS_FUSION", &flat).contains("0 degrees"));
    refused(
        "MODEL_ERROR",
        &format!("{plate} SM.edge(SM.at(6, 2, 0.25), '15 mm', (f) => {{ f.angle = value('180 deg') }})"),
    );
    refused("MODEL_ERROR", &format!("{plate} SM.edge(SM.at(6, 4, 0.125), '15 mm')"));
    // A corner that is not square: at the edge it works, set back it does not.
    let skew = "SM.base([[0, 0], [6, 0], [5, 4], [0, 4]]); const top = SM.at(3, 0, 0.25);";
    refused("NEEDS_FUSION", &format!("{skew} SM.edge(top, '15 mm', (f) => {{ f.bendPositionType = 1 }})"));
    assert!(made(&format!("{skew} return SM.edge(top, '15 mm').healthState")) == json!(0));
    // The relief that Fusion's first rule has makes free-form faces. The hint says how to have another.
    let corner = "SM.edge([SM.at(6, 2, 0.25), SM.at(3, 4, 0.25)], '15 mm')";
    let hint = made(&format!("{plate} try {{ {corner} }} catch (e) {{ return e.hint }}"));
    assert!(hint.as_str().unwrap().contains("TrimToBendTwoBendReliefShape"), "{hint}");
    // Which end is the first is known on the edges of the plate only.
    let sides = "(f) => { const l = f.edgeDefinitions, { edge } = l.item(0); l.item(0).deleteMe(); l.addTwoSidedEdge(edge, value('5 mm'), value('10 mm')) }";
    refused(
        "NEEDS_FUSION",
        &format!("{plate} SM.edge(SM.at(6, 2, 0.25), '15 mm'); SM.edge(SM.at(6.25, 2, 1.5), '15 mm', {sides})"),
    );
    refused(
        "NEEDS_FUSION",
        &format!(
            "{plate} SM.flanges().createEdgeFlangeInput([SM.at(6, 2, 0.25)], value('1 cm')).setToObjectExtent(XY, value('0 mm'))"
        ),
    );
    let solid = "box(0, 0, 4, 4, '5 mm');";
    refused("TYPE_ERROR", &format!("{solid} SM.edge(SM.at(4, 2, 0.5), '15 mm')"));
}

/// Fusion was not asked what a sheet does with such a side.
#[test]
fn sheet_metal_with_an_elliptical_side_goes_on_elsewhere() {
    let oval = "const oval = (x, y) => { const s = root.sketches.add(root.xYConstructionPlane)
        s.sketchCurves.sketchEllipses.add(point(x, y, 0), point(x + 2, y, 0), point(x, y + 1, 0)); return prof(s) };";
    let said =
        refused("NEEDS_FUSION", &format!("{oval} SM.flanges().add(SM.flanges().createBaseFlangeInput([oval(0, 0)]))"));
    assert!(said.contains("A base flange from a profile with an ellipse"), "{said}");
    let plate = format!("{oval} SM.base([0, 0, 6, 4]); extrude(oval(6, 4), '10 mm', CUT);");
    for beside in ["SM.edge(SM.at(6, 1.5, 0.25), '15 mm')", "SM.hem('Open', SM.at(6, 1.5, 0.25), '8 mm', '2 mm')"] {
        assert!(refused("NEEDS_FUSION", &format!("{plate} {beside}")).contains("beside an elliptical"), "{beside}");
    }
    let whole =
        "const sheet = SM.home().bRepBodies.item(0), before = sheet.volume; SM.edge(SM.at(0, 2, 0.25), '15 mm')";
    let got = made(&format!("{plate} {whole}; return [before, sheet.volume, sheet.isSheetMetal]"));
    near(&got[0], 0.25 * (24.0 - 0.5 * PI));
    let plain = made(
        "SM.base([0, 0, 6, 4]); const b = SM.home().bRepBodies.item(0), v = b.volume; SM.edge(SM.at(0, 2, 0.25), '15 mm'); return b.volume - v",
    );
    near(&json!(got[1].as_f64().unwrap() - got[0].as_f64().unwrap()), plain.as_f64().unwrap());
    assert_eq!(got[2], json!(true));
}

/// The bend between a plate and its wall ends where a third and fourth would meet in one flange.
#[test]
fn three_bends_in_a_corner_are_refused() {
    for (t, r) in [(2.5, 2.5), (2.5, 3.0), (1.0, 2.0), (2.0, 0.5)] {
        for (plate, wall) in [(t, r), (t, r + t), (0.0, r), (0.0, r + t)] {
            let (high, off) = (0.05 * (30.0 + r + t), 6.0 + 0.1 * wall);
            let said = refused(
                "NEEDS_FUSION",
                &format!(
                    "SM.base([0, 0, 6, 4]); SM.trim(); SM.rule().thickness.expression = '{t} mm'; SM.rule().bendRadius.expression = '{r} mm'
                    SM.edge(SM.at(6, 2, {}), '30 mm'); SM.edge([SM.at(3, 4, {}), SM.at({off}, 4, {high})], '10 mm')",
                    0.1 * t,
                    0.1 * plate
                ),
            );
            assert!(said.contains("three bends in a corner"), "{t} {r} {plate} {wall}: {said}");
        }
    }
}

/// Two of them, or three at places that do not touch, are no such corner.
#[test]
fn edges_with_fewer_bends_in_a_corner_can_be_one_flange() {
    let hole = "const s = sketch(); circle(s, 2, 2, 0.5); extrude(prof(s), '5 mm', CUT);";
    let [right, back] = ["SM.at(6, 2, 0.25)", "SM.at(3, 4, 0.25)"];
    for (first, edges, height, volume) in [
        (hole, format!("{right}, {back}"), 15, 9.812884),
        (hole, format!("{right}, {back}, SM.at(0, 2, 0.25), SM.at(3, 0, 0.25)"), 15, 13.89534),
        (hole, format!("{right}, SM.at(0, 2, 0.25)"), 15, 8.981748),
        (
            "fillet(body().edges.toArray().filter((e) => ends(e).every((p) => Math.hypot(p.x, p.y) < 1e-6)), '5 mm');",
            format!("{right}, {back}"),
            15,
            9.995821,
        ),
        ("SM.edge(SM.at(6, 2, 0.25), '15 mm');", format!("SM.at(3, 0, 0.25), {back}"), 15, 12.356194),
        ("SM.edge(SM.at(6, 2, 0.25), '30 mm');", "SM.at(6.5, 0, 1.75), SM.at(6.5, 4, 1.75)".to_owned(), 8, 10.200359),
    ] {
        let script = format!("SM.base([0, 0, 6, 4]); SM.trim(); {first} SM.edge([{edges}], '{height} mm')");
        near(&made(&format!("{script}; return body().volume")), volume);
    }
    let web = "SM.contour(SM.path([[0, 3], [0, 0], [6, 0], [6, 3]]), '40 mm'); SM.trim()
        const y = body().boundingBox.minPoint.y; SM.edge([SM.at(3, y, 0), SM.at(3, y, 4)], '8 mm'); return body().volume";
    near(&made(web), 14.622981);
}

/// A script that puts a flange on one edge, as wide as `width` says.
fn flange_with(edge: &str, height: &str, width: &str) -> String {
    format!(
        "const f = SM.edge({edge}, '{height}', (f) => {{ const l = f.edgeDefinitions, {{ edge }} = l.item(0); l.item(0).deleteMe(); l.{width} }});"
    )
}

/// The first end is the one an edge of the plate starts at, with the sheet on its left. Round a hole, and
/// where a cut has opened one, that is the other way round from the outline.
#[test]
fn the_first_end_of_an_edge_is_fusions() {
    let ring = "const s = SM.outline([0, 0, 10, 10]); rect(s, 3, 3, 7, 7)
        SM.flanges().add(SM.flanges().createBaseFlangeInput([s.profiles.toArray().find((p) => p.profileLoops.count === 2)]))";
    let open = "const c = sketch(); rect(c, 6, 4, 11, 6); extrude(prof(c), '5 mm', CUT)";
    for (first, edge, axis, low, high) in [
        ("", "SM.at(3, 5, 0.25)", 'y', 4.5, 6.0),
        ("", "SM.at(7, 5, 0.25)", 'y', 4.0, 5.5),
        ("", "SM.at(5, 3, 0.25)", 'x', 4.0, 5.5),
        ("", "SM.at(3, 5, 0)", 'y', 4.0, 5.5),
        ("", "SM.at(10, 5, 0.25)", 'y', 4.5, 6.0),
        ("", "SM.at(10, 5, 0)", 'y', 4.0, 5.5),
        (open, "SM.at(3, 5, 0.25)", 'y', 4.5, 6.0),
    ] {
        let flange = flange_with(edge, "10 mm", "addTwoSidedEdge(edge, value('5 mm'), value('10 mm'))");
        let got = made(&format!(
            "{ring}; {first}; {flange} const bend = f.bodies.item(0).faces.toArray().find((x) => x.geometry.surfaceType === 1).boundingBox
            return [bend.minPoint.{axis}, bend.maxPoint.{axis}]"
        ));
        is_near(&got, &[low, high]);
    }
}

/// The bend ends with the edge, and the relief is cut out of the wall that goes on.
#[test]
fn a_flange_goes_on_past_the_end_of_its_edge() {
    let part = |shape: &str, deep: &str, by: &str| {
        let flange = flange_with(
            "SM.at(6, 2, 0.25)",
            "15 mm",
            &format!("addTwoOffsetsEdge(edge, value('0 mm'), value('{by} mm'))"),
        );
        format!(
            "SM.base([0, 0, 6, 4]); SM.rule().reliefShape = F.BendReliefShapes.{shape}BendReliefShape
            SM.rule().reliefDepth.expression = '{deep} mm'; {flange} return [f.bodies.item(0).volume, f.bodies.item(0).faces.count]"
        )
    };
    for (shape, deep, by, volume, faces) in [
        ("Straight", "1.25", "5", 7.698423622548088, 16.0),
        ("Straight", "1.25", "1", 7.610923622548087, 16.0),
        ("Straight", "3", "5", 7.676548622548087, 16.0),
        ("Straight", "1.25", "7.5", 7.768736122548088, 18.0),
        ("Straight", "1.25", "20", 8.081236122548088, 18.0),
        ("Tear", "1.25", "5", 7.7140483725480875, 18.0),
        ("Tear", "3", "1", 7.614048372548087, 18.0),
        ("Round", "1.25", "5", 7.699261910972316, 16.0),
        ("Round", "3", "5", 7.6773869109723165, 17.0),
    ] {
        is_near(&made(&part(shape, deep, by)), &[volume, faces]);
    }
    for (shape, deep, by, said) in [
        ("Round", "1.25", "1", "this little past the end"),
        ("Round", "1.25", "8", "this far past the end"),
        ("Straight", "11", "5", "no higher than its relief"),
    ] {
        let error = refused("NEEDS_FUSION", &part(shape, deep, by));
        assert!(error.contains(said), "{error}");
    }
}

#[test]
fn a_rule_can_go_once_no_component_goes_by_it() {
    let got = made(
        r#"const part = root.occurrences.addNewSheetMetalComponent(C.Matrix3D.create()).component, rule = part.activeSheetMetalRule
        const all = design.designSheetMetalRules, other = all.addByCopy(rule, "other")
        let used
        try { rule.deleteMe() } catch (e) { used = e.code }
        part.activeSheetMetalRule = other
        return [used, all.count, rule.deleteMe(), all.count]"#,
    );
    assert_eq!(got, json!(["FUSION_ERROR", 2, true, 1]));
}

#[test]
fn an_edge_is_taken_out_of_an_input_whichever_went_before_it() {
    let got = made(
        r#"SM.base([0, 0, 6, 4])
        const input = SM.flanges().createEdgeFlangeInput([SM.at(6, 2, 0.25), SM.at(3, 4, 0.25), SM.at(0, 2, 0.25)], value("15 mm"))
        const list = input.edgeDefinitions, [a, b, c] = [0, 1, 2].map((i) => list.item(i))
        a.deleteMe(); b.deleteMe()
        let gone
        try { b.edge } catch (e) { gone = e.code }
        return [list.count, c.edge.pointOnEdge.x, gone]"#,
    );
    assert_eq!(got, json!([1, 0, "LOST_REFERENCE"]));
}

/// Volume, faces and box of what a script leaves in `f`.
const TOLD: &str = "const b = f.bodies.item(0), { minPoint: p, maxPoint: q } = b.boundingBox
    return [b.volume, b.faces.count, p.x, p.y, p.z, q.x, q.y, q.z]";

fn is_near(got: &Json, want: &[f64]) {
    assert_eq!(got.as_array().map(Vec::len), Some(want.len()), "{got}");
    for (got, want) in got.as_array().unwrap().iter().zip(want) {
        near(got, *want);
    }
}

#[test]
fn a_contour_flange_follows_its_lines() {
    let ring = |r: f64| 0.5 * PI * ((r + 0.25_f64).powi(2) - r * r) / 2.0;
    // Up to where the lines turn left, side one is on the outside of the bend, and side two on the inside.
    for (side, r, set, low, high) in [
        ("SideOne", 0.25, 0.25, -0.25, 6.25),
        ("SideTwo", 0.25, 0.5, 0.0, 6.0),
        ("Centered", 0.25, 0.375, -0.125, 6.125),
    ] {
        let got = made(&format!(
            r#"const f = SM.contour(SM.path([[0, 0], [6, 0], [6, 4]]), "20 mm", (i) => {{ i.orientation = F.FlangeOrientations.{side}FlangeOrientation }})
            {TOLD}"#
        ));
        let volume = 2.0 * ((10.0 - 2.0 * set) * 0.25 + ring(r));
        is_near(&got, &[volume, 14.0, 0.0, low, 0.0, high, 4.0, 2.0]);
    }
}

#[test]
fn curves_that_share_their_points_make_one_contour() {
    let got = made(
        r#"const s = SM.path([[0, 0], [6, 0], [6, 4]]).parentSketch, f = SM.contour(collection(s.sketchCurves.sketchLines.toArray()), "20 mm")
        return f.bodies.item(0).volume === SM.contour(SM.path([[0, 0], [6, 0], [6, 4]]), "20 mm").bodies.item(0).volume"#,
    );
    assert_eq!(got, true);
}

#[test]
fn a_contour_flange_goes_as_far_as_it_is_told_and_keeps_its_radius() {
    let got = made(
        r#"const reach = (set) => { const f = SM.contour(SM.path([[0, 0], [6, 0], [6, 4]]), "20 mm", set), { minPoint: p, maxPoint: q } = f.bodies.item(0).boundingBox; f.name = "last"; return [f, [p.z, q.z]] }
        const said = [
          reach((i) => { i.distance = value("-10 mm") }), reach((i) => i.setSymmetricDirection(value("10 mm"))), reach((i) => i.setTwoSidesDirection(value("10 mm"), value("5 mm"))),
        ]
        const [f] = said[2], before = f.bodies.item(0).volume, d = f.definition
        d.distanceTwo.expression = "10 mm"
        const own = SM.contour(SM.path([[0, 0], [6, 0], [6, 4]]), "20 mm", (i) => i.bendRadiusOverride.setOverride(value("5 mm")))
        own.bendRadiusOverride.bendRadius.expression = "6 mm"
        SM.rule().bendRadius.expression = "1 mm"
        const bend = own.bodies.item(0).faces.toArray().filter((x) => x.geometry.surfaceType === 1).map((x) => x.geometry.radius).sort()
        return [said.map((s) => s[1]), f.bodies.item(0).boundingBox.minPoint.z, d.direction, d.profiles[0].parentSketch.name, bend]"#,
    );
    for (got, want) in got[0].as_array().unwrap().iter().zip([[-1.0, 0.0], [-1.0, 1.0], [-0.5, 1.0]]) {
        is_near(got, &want);
    }
    near(&got[1], -1.0);
    assert_eq!((&got[2], &got[3]), (&json!(1), &json!("Sketch3")));
    is_near(&got[4], &[0.6, 0.85]);
}

/// As Fusion does it in a component that was not made for sheet metal.
#[test]
fn the_first_flange_brings_the_rule_and_all_are_numbered_together() {
    let got = made(
        r#"const rule = root.activeSheetMetalRule, thin = SM.base([0, 0, 6, 4])
        SM.edge(SM.at(6, 2, 0.25), "20 mm")
        SM.contour(SM.path([[20, 0], [24, 0], [24, 3]]), "20 mm", (i) => i.setTwoSidesDirection(value("15 mm"), value("5 mm")))
        SM.base([30, 0, 34, 3]); SM.hem("Open", SM.at(34, 1.5, 0.25), "8 mm", "2 mm")
        SM.base([40, 0, 44, 3]); SM.hem("Double", SM.at(44, 1.5, 0.25), "2 mm", "16 mm", "2 mm")
        const mirrors = root.features.mirrorFeatures, other = root.occurrences.addNewComponent(C.Matrix3D.create()).component
        const copies = mirrors.add(mirrors.createInput(collection([root.bRepBodies.item(0)]), root.yZConstructionPlane)).bodies.toArray()
        other.activeSheetMetalRule = SM.rule()
        return [
          rule, SM.rule().name, SM.rule().twoBendReliefShape, SM.rule().twoBendReliefPlacement, other.activeSheetMetalRule.name,
          design.timeline.toArray().map((t) => t.name).filter((n) => /Flange|Hem/.test(n)),
          root.modelParameters.toArray().map((p) => `${p.name} ${p.role} ${p.expression}`), copies.every((b) => b.isSheetMetal),
        ]"#,
    );
    assert_eq!(
        got,
        json!([
            null,
            "Steel",
            0,
            1,
            "Steel",
            ["BaseFlange1", "EdgeFlange2", "ContourFlange3", "BaseFlange4", "Hem5", "BaseFlange6", "Hem7"],
            [
                "d2 FlangeHeight 20 mm",
                "d3 FlangeAngle 90.0 deg",
                "d4 AlongDistance 15 mm",
                "d5 AgainstDistance 5 mm",
                "d6 HemGap 2 mm",
                "d7 HemLength 8 mm",
                "d8 HemGap 2 mm",
                "d9 HemLength 16 mm",
                "d10 HemSetback 2 mm",
            ],
            true,
        ])
    );
}

#[test]
fn hems_have_the_sections_fusion_gives_them() {
    // Of a plate of 6 x 4 x 0.25: how far the hem comes out, how high it is and how many faces there are.
    for (given, out, high, faces) in [
        (r#""Flat", at(0.25), "8 mm""#, 6.251, 0.502, 14),
        (r#""Open", at(0.25), "8 mm", "2 mm""#, 6.35, 0.7, 14),
        (r#""Rolled", at(0.25), "2 mm", "270 deg""#, 6.45, 0.9, 10),
        (r#""Teardrop", at(0.25), "2 mm", "14 mm", "1 mm""#, 6.45, 0.9, 14),
        (r#""Rope", at(0.25), "20 mm", "2 mm", "2 mm""#, 6.45, 0.9, 18),
        (r#""Double", at(0.25), "2 mm", "16 mm", "2 mm""#, 6.35, 1.15, 30),
    ] {
        let got = made(&format!(
            r#"SM.base([0, 0, 6, 4]); const at = (z) => SM.at(6, 2, z), f = SM.hem({given})
            {TOLD}"#
        ));
        is_near(&got.as_array().unwrap()[1..].to_vec().into(), &[f64::from(faces), 0.0, 0.0, 0.0, out, 4.0, high]);
    }
    // One that is tangent to the side stays inside it, and one on the edge below goes down.
    let got = made(
        r#"SM.base([0, 0, 6, 4]); const f = SM.hem("Open", SM.at(6, 2, 0), "8 mm", "2 mm", "TangentToSide"), d = f.definition
        const first = f.bodies.item(0).boundingBox
        d.gap.expression = "4 mm"
        const { minPoint: p, maxPoint: q } = f.bodies.item(0).boundingBox
        return [[first.minPoint.z, first.maxPoint.x], [p.z, q.x], f.definitionType, d.objectType, f.name, root.features.hemFeatures.count]"#,
    );
    is_near(&got[0], &[-0.45, 6.0]);
    is_near(&got[1], &[-0.65, 6.0]);
    assert_eq!(got[2], 2);
    assert_eq!(
        (&got[3], &got[4], &got[5]),
        (&json!("adsk::fusion::OpenHemFeatureDefinition"), &json!("Hem2"), &json!(1))
    );
}

#[test]
fn a_contour_or_hem_that_was_not_measured_is_refused() {
    for (code, says, script) in [
        (
            "NEEDS_FUSION",
            "shorter than its bends",
            r#"SM.contour(SM.path([[0, 0], [1, 0], [1, 0.4], [2, 0.4]]), "20 mm")"#,
        ),
        ("NEEDS_FUSION", "goes straight on", r#"SM.contour(SM.path([[0, 0], [1, 0], [2, 0]]), "20 mm")"#),
        (
            "NEEDS_FUSION",
            "drawn the same way",
            r#"
            const s = root.sketches.add(root.xYConstructionPlane)
            const first = line(s, point(0, 0, 0), point(3, 0, 0))
            line(s, point(3, 3, 0), first.endSketchPoint)
            SM.contour(first, "20 mm")"#,
        ),
        (
            "MODEL_ERROR",
            "have to share the points",
            r#"
            const s = root.sketches.add(root.xYConstructionPlane)
            SM.contour(collection([line(s, point(0, 0, 0), point(3, 0, 0)), line(s, point(3, 0, 0), point(3, 3, 0))]), "20 mm")"#,
        ),
        (
            "NEEDS_FUSION",
            "runs into other parts",
            r#"SM.contour(SM.path([[0, 0], [6, 0], [6, 2], [3, 2], [3, -2]]), "20 mm")"#,
        ),
        // The last wall lies on the first, or on one that leans over the plate.
        (
            "NEEDS_FUSION",
            "lies against",
            r#"SM.contour(SM.path([[0, 0], [6, 0], [6, 3], [-2, 3], [-2, -0.25], [3, -0.25]]), "20 mm")"#,
        ),
        (
            "NEEDS_FUSION",
            "lies against",
            r#"
            SM.base([0, 0, 6, 4]); SM.edge(SM.at(3, 4, 0.25), "20 mm", (f) => { f.angle = value("120 deg") })
            SM.edge(SM.at(6, 2, 0.25), "20 mm", (f) => { f.bendPositionType = F.BendPositionTypes.OutsideBendPositionType })"#,
        ),
        (
            "MODEL_ERROR",
            "no hem yet",
            "root.features.hemFeatures.add(root.features.hemFeatures.createHemFeatureInput())",
        ),
        ("MODEL_ERROR", "too short", r#"SM.base([0, 0, 6, 4]); SM.hem("Open", SM.at(6, 2, 0.25), "3 mm", "2 mm")"#),
        (
            "NEEDS_FUSION",
            "touches the sheet",
            r#"SM.base([0, 0, 6, 4]); SM.rule().thickness.expression = "1 mm"; SM.hem("Rolled", SM.at(6, 2, 0.1), "1 mm", "300 deg")"#,
        ),
        (
            "NEEDS_FUSION",
            "another bend is in the way",
            r#"SM.base([0, 0, 6, 4]); SM.edge(SM.at(3, 4, 0.25), "15 mm"); SM.hem("Open", SM.at(6, 2, 0.25), "8 mm", "2 mm", "TangentToSide")"#,
        ),
        (
            "NEEDS_FUSION",
            "close up",
            r#"SM.contour(SM.outline([0, 0, 6, 4]).sketchCurves.sketchLines.item(0), "20 mm")"#,
        ),
        (
            "NEEDS_FUSION",
            "not square",
            r#"SM.base([[0, 0], [6, 0], [5, 4], [0, 4]]); SM.hem("Flat", SM.at(5.5, 2, 0.25), "8 mm", "TangentToSide")"#,
        ),
    ] {
        let said = refused(code, script);
        assert!(said.contains(says), "{said}");
    }
}
