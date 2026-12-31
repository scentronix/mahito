//! The flat pattern, against the bend allowance that was measured in Fusion: `A (R + K T)`.

use std::f64::consts::FRAC_PI_2;

use mahito_kernel::V3;
use mahito_model::eval::FlatPattern;
use serde_json::{Value as Json, json};

use super::TOOLS;
use crate::Obj;
use crate::brep::no_path;
use crate::tests::{open, run};

/// The flat pattern of the first body, with a flat face up that looks along z, or against it.
fn flat(script: &str, up: f64) -> Result<FlatPattern, String> {
    let host = open();
    run(&host, &format!("{TOOLS}\n{script}; return 1"));
    let mut model = host.state().model.clone();
    let body = model.bodies()[0].clone();
    let brep = body.brep();
    let looks = |f: &usize| brep.surface(*f).is_plane() && brep.normal(*f, brep.faces[*f].inside).z * up > 0.999;
    let top = (0..brep.faces.len()).filter(looks).max_by(|a, b| brep.faces[*a].area.total_cmp(&brep.faces[*b].area));
    model.flat_pattern(&body.id, top.unwrap(), V3::X).map_err(|e| e.message)
}

const TRAY: &str =
    "SM.base([0, 0, 6, 4]); SM.trim(); SM.edge(SM.at(6, 2, 0.25), '15 mm'); SM.edge(SM.at(0, 2, 0), '10 mm')";

#[test]
fn a_flat_pattern_has_a_line_in_the_middle_of_each_bend() {
    let bend = FRAC_PI_2 * (0.25 + 0.44 * 0.25);
    let whole = 0.5 + bend + 6.0 + bend + 1.0;
    let got = flat(TRAY, 1.0).unwrap();
    let bounds = got.solid.bounds();
    assert!(bounds.min.dist(V3::Z * -0.25) < 1e-9, "{bounds:?}");
    assert!((bounds.max.x - whole).abs() < 1e-9 && (bounds.max.y - 4.0).abs() < 1e-9 && bounds.max.z.abs() < 1e-9);
    // Two sides and the four edges round it.
    assert_eq!(mahito_kernel::Brep::of(&got.solid).faces.len(), 6);
    let told = |got: &FlatPattern| got.bends.iter().map(|b| (b.lines[0][0].x, b.up, b.lines.len())).collect::<Vec<_>>();
    let near = |got: Vec<(f64, bool, usize)>, want: [(f64, bool); 2]| {
        assert_eq!(got.len(), 2);
        for (x, up) in want {
            assert!(got.iter().any(|b| (b.0 - x).abs() < 1e-9 && b.1 == up && b.2 == 1), "{got:?}, wanted {x} {up}");
        }
    };
    // The flange from the top edge bends up, and the one from the lower edge down. From below it is the reverse.
    near(told(&got), [(whole - 1.0 - 0.5 * bend, true), (0.5 + 0.5 * bend, false)]);
    near(told(&flat(TRAY, -1.0).unwrap()), [(whole - 1.0 - 0.5 * bend, false), (0.5 + 0.5 * bend, true)]);
}

/// The line stops where the bend does, and what was cut out of the flat sheet is there again.
#[test]
fn a_slot_through_a_bend_divides_its_line() {
    let got = flat(
        "SM.base([0, 0, 6, 4]); SM.trim(); SM.edge(SM.at(6, 2, 0.25), '15 mm')
        const s = root.sketches.add(XY); rect(s, 5.5, 1, 7, 1.5)
        const cut = root.features.extrudeFeatures, input = cut.createInput(prof(s), CUT)
        input.setSymmetricExtent(value('40 mm'), true); cut.add(input)",
        1.0,
    )
    .unwrap();
    let [bend] = &got.bends[..] else { panic!("one bend") };
    let mut ends: Vec<f64> = bend.lines.iter().flatten().map(|p| p.y).collect();
    ends.sort_by(f64::total_cmp);
    assert!(
        ends.iter().zip([0.0, 1.0, 1.5, 4.0]).all(|(y, want)| (y - want).abs() < 1e-9) && ends.len() == 4,
        "{ends:?}"
    );
    assert!((bend.radius - 0.25).abs() < 1e-9 && (bend.angle - FRAC_PI_2).abs() < 1e-9);
}

/// The DXF of the flat pattern of the first body: the radii of the circles in it, and what is said of it.
fn drawn(script: &str, view: Option<&str>) -> Result<(Vec<f64>, Json), String> {
    let host = open();
    run(&host, &format!("{TOOLS}\n{HOLES}\n{script}; return 1"));
    let mut state = host.state().clone();
    let id = state.model.bodies()[0].id.clone();
    let made = state.flat_pattern(&Obj::Body(no_path(), id.as_str().into()), view, false);
    let (file, about) = made.map_err(|e| format!("{} {}", e.message, e.hint.unwrap_or_default()))?;
    let file = String::from_utf8(file).unwrap();
    let circles = file.split("AcDbCircle").skip(1);
    let radius = |c: &str| c.split("\r\n").skip_while(|l| l.trim() != "40").nth(1).unwrap().parse().unwrap();
    Ok((circles.map(radius).collect(), about))
}

const HOLES: &str = "const features = root.features
    const disc = (z, x, r, how, high) => {
      const at = root.constructionPlanes.createInput(); at.setByOffset(XY, value(z)); const s = root.sketches.add(root.constructionPlanes.add(at))
      s.sketchCurves.sketchCircles.addByCenterRadius(point(x, 2, 0), r); features.extrudeFeatures.addSimple(prof(s), value(high), how)
    }
    const groove = (z, x, deep) => {
      const at = root.constructionPlanes.createInput(); at.setByOffset(XY, value(z)); const s = root.sketches.add(root.constructionPlanes.add(at))
      rect(s, x, 1, x + 0.4, 3); features.extrudeFeatures.addSimple(prof(s), value(deep), CUT)
    }";

/// A boss, a wider mouth of a hole and a groove do not go through the sheet, so nobody should cut along them.
#[test]
fn the_outline_is_what_goes_through_the_sheet() {
    let bent = "SM.base([0, 0, 6, 4]); SM.trim(); SM.edge(SM.at(6, 2, 0.25), '15 mm');";
    let all = "disc(0.25, 1, 0.5, JOIN, '5 mm'); disc(0, 2.5, 0.2, CUT, '2.5 mm'); disc(0.25, 2.5, 0.4, CUT, '-1 mm'); groove(0.25, 4, '-1 mm')";
    for (more, circles, notes) in [
        ("disc(0, 2.5, 0.2, CUT, '2.5 mm')", vec![2.0], json!(null)),
        (
            all,
            vec![2.0],
            json!(["3 cuts or bosses do not go straight through the sheet. The file does not show them."]),
        ),
        (
            "groove(0, 4, '1 mm')",
            vec![],
            json!(["1 cut or boss does not go straight through the sheet. The file does not show it."]),
        ),
    ] {
        for view in ["top", "bottom"] {
            let (got, about) = drawn(&format!("{bent} {more}"), Some(view)).unwrap();
            assert_eq!((got, &about["notes"]), (circles.clone(), &notes), "{more} from the {view}");
            assert_eq!(about["size_mm"], json!([75.654867, 40.0]));
        }
    }
    // Where something stands on both sides, neither has a face, and still there is material.
    let two = json!(["2 cuts or bosses do not go straight through the sheet. The file does not show them."]);
    let through = "disc(-3, 3, 0.2, CUT, '60 mm')";
    for column in
        ["disc(-1.25, 3, 0.5, JOIN, '30 mm')", "disc(0.25, 3, 0.5, JOIN, '5 mm'); disc(0, 3, 0.3, JOIN, '-5 mm')"]
    {
        for (more, circles) in [("", vec![]), (through, vec![2.0])] {
            let (got, about) = drawn(&format!("{bent} {column}; {more}"), None).unwrap();
            assert_eq!((got, &about["notes"]), (circles, &two), "{column}; {more}");
            assert_eq!(about["size_mm"], json!([75.654867, 40.0]));
        }
    }
    let (circles, about) = drawn(&format!("{bent} disc(-1.25, 0, 0.5, JOIN, '30 mm')"), None).unwrap();
    assert_eq!((circles, &about["notes"], &about["size_mm"]), (vec![], &two, &json!([80.654867, 40.0])));
    // Neither side shows what is left between these two.
    let said = drawn(&format!("{bent} groove(0, 4, '1 mm'); groove(0.25, 4, '-1 mm')"), None).unwrap_err();
    assert!(said.contains("hollowed out from both sides") && said.contains("Suppress"), "{said}");
}

/// Only the two sides of a sheet can look up, however large an edge of it is.
#[test]
fn a_flat_pattern_does_not_lie_on_an_edge_of_the_sheet() {
    let contour = "SM.contour(SM.path([[0, 0], [4, 0], [4, 3]]), '20 mm')";
    for (part, view) in [(TRAY, "front"), (contour, "top")] {
        let said = drawn(part, Some(view)).unwrap_err();
        assert!(said.starts_with(&format!("The sheet has no flat side that looks to the {view}.")), "{said}");
    }
    assert_eq!(drawn(contour, None).unwrap().1["size_mm"][1], 20.0);
}

#[test]
fn what_cannot_be_flattened_is_refused() {
    let open_bend = "SM.edge(SM.base([0, 0, 6, 4]) && SM.at(6, 2, 0.25), '15 mm'); const list = features.unfoldFeatures
        const u = list.createInput(root.bRepBodies.item(0).faces.toArray().find((f) => isPlane(f) && Math.abs(f.pointOnFace.z) < 1e-6)); u.isUnfoldAllBends = true; list.add(u)";
    let said = drawn(open_bend, None).unwrap_err();
    assert!(said.contains("still unfolded") && said.contains("Refold it first"), "{said}");
    let said = flat("SM.base([0, 0, 6, 4]); SM.hem('Rope', SM.at(6, 2, 0.25), '20 mm', '2 mm', '2 mm')", 1.0);
    assert!(said.unwrap_err().contains("rope"));
    // Folded these are clear of each other. The last wall comes back over the one on the next edge.
    let crossing =
        "SM.base([0, 0, 6, 4]); SM.trim(); SM.edge(SM.at(6, 2, 0.25), '40 mm'); SM.edge(SM.at(6.5, 4, 2), '30 mm')
        SM.edge(SM.at(8, 4.5, 0.5), '40 mm'); SM.edge(SM.at(3, 4, 0.25), '40 mm')";
    assert!(flat(crossing, 1.0).unwrap_err().contains("lie on one another"));
    let host = open();
    run(
        &host,
        &format!(
            "{TOOLS}\nconst s = root.sketches.add(XY); rect(s, 0, 0, 2, 2); root.features.extrudeFeatures.addSimple(prof(s), value('5 mm'), NEW); return 1"
        ),
    );
    let mut state = host.state().clone();
    let id = state.model.bodies()[0].id.clone();
    let said = state.flat_pattern(&Obj::Body(no_path(), id.as_str().into()), None, false).unwrap_err();
    assert!(said.message.contains("Only sheet metal"));
}
