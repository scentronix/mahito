//! Sweeps that turn on their way. What a number is checked against is worked out, or Fusion 2707.1.38 gave it.

use std::f64::consts::PI;

use serde_json::{Value as Json, json};

use crate::tests::{built, open, refused};

#[track_caller]
fn near(got: &Json, want: &[f64], room: f64) {
    let got: Vec<f64> = got.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect();
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < room),
        "{got:?}, not {want:?}"
    );
}

/// The angles and what became of them are Fusion's. One that is set later is kept as it is given.
#[test]
fn a_new_sweep_has_its_twist_to_one_decimal() {
    let told = built(
        &open(),
        r#"
        design.userParameters.add("a", value("12.34 deg"), "deg", "")
        const all = ["12.34 deg", "12.35 deg", "45.55 deg", "-12.35 deg", "0.04 deg", "0.06 deg", 0.7, "a", "a + 1 deg"]
        const made = all.map((angle, i) => twist(rectAt(0, 0.5, 0.5, 3 * i + 1), spindle(3 * i, 0, 1), 1, NEW, (input) => {
          input.twistAngle = typeof angle === "number" ? C.ValueInput.createByReal(angle) : value(angle)
        }))
        const nurbs = (f) => f.bodies.item(0).faces.toArray().filter((face) => face.geometry.surfaceType === C.SurfaceTypes.NurbsSurfaceType).length
        const out = [made.map((f) => f.twistAngle.expression), made.map(nurbs)]
        made[7].twistAngle.expression = "a"; made[0].twistAngle.expression = "12.34 deg"
        design.userParameters.itemByName("a").expression = "90 deg"
        const c = made[7].bodies.item(0).physicalProperties.centerOfMass
        return [...out, [made[7], made[0]].map((f) => f.twistAngle.expression), [c.x - 21, c.y, c.z]]"#,
    );
    let degrees = ["12.3", "12.4", "45.6", "-12.4", "0", "0.1", "40.1", "12.3", "13.3"].map(|d| format!("{d} deg"));
    assert_eq!(told[0], json!(degrees));
    assert_eq!(told[1], json!([4, 4, 4, 4, 0, 4, 4, 4, 4]));
    assert_eq!(told[2], json!(["a", "12.34 deg"]));
    near(&told[3], &[2.0 / PI, 2.0 / PI, 0.5], 1e-9);
}

/// The distances are parts of what the path has on each side of the profile.
#[test]
fn a_bore_about_the_path_goes_on_both_sides_of_the_profile() {
    let told = built(
        &open(),
        r#"
        const plate = (x, z, set) => {
          const s = layer(z); rect(s, x - 1, -1, x + 1, 1); circle(s, x, 0, 0.4)
          return twist(s.profiles.toArray().find((p) => p.profileLoops.count === 2), spindle(x, 0, 2), 20, NEW, set).bodies.item(0).volume
        }
        const parts = (one, two) => (input) => { input.distanceOne = value(one); input.distanceTwo = value(two) }
        return [plate(0, 0.5), plate(3, 1), plate(6, 1.3), plate(9, 0.5, parts("0.5", "0.25")), plate(12, 0.5, parts("0.2", "1"))]"#,
    );
    let long = [2.0, 2.0, 2.0, 0.75 + 0.125, 0.3 + 0.5];
    near(&told, &long.map(|long| long * (4.0 - PI * 0.16)), 1e-8);
}

#[test]
fn what_a_twist_cannot_do() {
    let bent =
        "const s = sketch(XZ), at = (x, z) => s.modelToSketchSpace(point(x, 0, z)), a = line(s, at(0, 0), at(0, 2))
        line(s, a.endSketchPoint, at(2, 4)); twist(rectAt(0, 0.5), root.features.createPath(a, true), 20)";
    let oval = "const s = layer(0)
        s.sketchCurves.sketchEllipses.add(point(0, 0, 0), point(2, 0, 0), point(0, 1, 0))
        twist(s.profiles.item(0), spindle(0, 0, 2), 20)";
    for (script, says) in [
        (bent, "a path with a bend"),
        ("twist(rectAt(0, 0.5), spindle(0, 1, 2, 3), 20)", "begin past its profile"),
        (oval, "an ellipse or a spline"),
        ("twist(rectAt(0, 0.5), spindle(0, 0, 2), 20, NEW, (input) => { input.taperAngle = value('1 deg') })", "taper"),
    ] {
        refused(script, "NEEDS_FUSION", says);
    }
}

/// An older Mahito does not make one, so it must not read the document either. It reads all others.
#[test]
fn only_a_twist_needs_the_seventh_format() {
    let host = open();
    let format = || serde_json::from_str::<Json>(&host.model().doc.to_json()).unwrap()["mahito"].clone();
    built(&host, "twist(rectAt(0, 0.5), spindle(0, 0, 2), 0.04)");
    assert_eq!(format(), 1);
    built(&host, "twist(rectAt(0, 0.5, 0.5, 4), spindle(4, 0, 2), 10)");
    assert_eq!(format(), 7);
    for (angle, format) in [("0deg", 1), ("-0.0 rad", 1), ("0 +30deg", 7), ("10deg", 7)] {
        let host = open();
        built(&host, &format!("twist(rectAt(0, 0.5), spindle(0, 0, 2), 0).twistAngle.expression = '{angle}'"));
        let doc = serde_json::from_str::<Json>(&host.model().doc.to_json()).unwrap();
        assert_eq!(doc["mahito"], format, "{angle}");
    }
}

/// A tooth that is twelve times round a wheel, which gets a bore with both its ends chamfered, and then leans the
/// other way.
#[test]
fn a_gear_is_built_up_and_changed() {
    let told = built(
        &open(),
        r#"
        design.userParameters.add("lean", value("25 deg"), "deg", "")
        rod(0, 0, 1, "15 mm")
        const s = sketch(), o = point(0, 0, 0), at = (r, a) => point(r * Math.cos(a), r * Math.sin(a), 0), tip = turning(s, o, at(1.3, -0.1), 0.2), foot = turning(s, o, at(1, -0.2), 0.4)
        line(s, tip.startSketchPoint, foot.startSketchPoint); line(s, tip.endSketchPoint, foot.endSketchPoint)
        const tooth = twist(prof(s), spindle(0, 0, 1.5), 1, JOIN); tooth.twistAngle.expression = "lean"
        const list = root.features.circularPatternFeatures, input = list.createInput(collection([tooth]), root.zConstructionAxis)
        input.quantity = value("12"); input.totalAngle = value("360 deg"); list.add(input)
        rod(0, 0, 0.4, "15 mm", CUT); chamfer(body().edges.toArray().filter((e) => e.geometry.curveType === C.Curve3DTypes.Circle3DCurveType), "1 mm", false)
        design.userParameters.itemByName("lean").expression = "-40 deg"
        return [body().volume, body().faces.count, root.bRepBodies.count]"#,
    );
    let tooth = 1.3 * 0.1f64.sin() + 0.5 * 1.69 * 0.2 - 0.5 * 0.4;
    let chamfer = PI * 0.1 * ((0.25 + 0.2 + 0.16) / 3.0 - 0.16);
    let wheel = 1.5 * (PI * (1.0 - 0.16) + 12.0 * tooth) - 2.0 * chamfer;
    near(&told, &[wheel, 12.0 * 4.0 + 5.0, 1.0], 1e-8);
}
