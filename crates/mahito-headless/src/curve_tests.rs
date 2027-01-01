//! Ellipses and splines in sketches, and bodies from them. Where a number has many digits, Fusion 2707.1.38 measured it.

use mahito_model::Model;
use serde_json::{Value as Json, json};

use crate::export::{Part, Product, step};
use crate::tests::{built, open};

const SHORT: &str = r#"
const P = (g) => [g.x, g.y], pts = (list) => list.map(([x, y]) => point(x, y, 0)), at = (q) => P(q.geometry)
const fitted = (s, list) => s.sketchCurves.sketchFittedSplines.add(collection(pts(list)))
const steered = (s, list, degree = 3) => s.sketchCurves.sketchControlPointSplines.add(pts(list), degree)
const ellipse = (s, c = [2, 3], m = [5, 3], p = [2, 4.5]) => s.sketchCurves.sketchEllipses.add(...pts([c, m, p]))
const oval = (s, c, u, v, from, sweep) => s.sketchCurves.sketchEllipticalArcs.addByAngle(point(...c, 0), vector(...u, 0), vector(...v, 0), from, sweep)
const says = (f) => { try { f(); return "nothing" } catch (e) { return `${e.code}: ${e.message}` } }
const cps = (c) => c.geometry.controlPoints.map(P)
const four = [[0, 0], [1, 2], [4, 1], [6, 3]]
"#;

fn script(text: &str) -> Json {
    built(&open(), &format!("{SHORT}\n{text}"))
}

fn near(got: &Json, want: &Json, within: f64) -> bool {
    match (got, want) {
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b, within)),
        (Json::Number(a), Json::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < within,
        _ => got == want,
    }
}

#[track_caller]
fn is(got: &Json, want: Json) {
    assert!(near(got, &want, 1e-9), "{got}\nis not\n{want}");
}

#[test]
fn an_ellipse_is_drawn_as_fusion_draws_it() {
    let got = script(
        r#"
        const s = sketch(), e = ellipse(s, [1, 2], [4, 3], [2, 3.5]), g = e.geometry, l = (l) => [at(l.startSketchPoint), at(l.endSketchPoint), l.isConstruction]
        return [e.objectType.split("::").pop(), g.objectType.split("::").pop(), P(g.center), g.normal.z, P(g.majorAxis), g.majorRadius, g.minorRadius, P(e.majorAxis), e.majorAxisRadius, e.minorAxisRadius,
          e.length, s.sketchCurves.sketchLines.count, s.sketchPoints.toArray().map(at), l(e.majorAxisLine), l(e.minorAxisLine), s.sketchCurves.sketchEllipses.count]"#,
    );
    let r = 3.162_277_660_168_38;
    let (low, high) = ([0.608_075_242_330_902, 3.175_774_273_007_294], [1.391_924_757_669_098, 0.824_225_726_992_706]);
    is(
        &got,
        json!([
            "SketchEllipse",
            "Ellipse3D",
            [1, 2],
            -1,
            [0.948_683_298_050_514, 0.316_227_766_016_838],
            r,
            1.239_374_905_643_894,
            [3, 1],
            r,
            1.239_374_905_643_894,
            14.496_239_576_466_422,
            2,
            [[0, 0], [1, 2], [-2, 1], [4, 3], low, high],
            [[-2, 1], [4, 3], true],
            [low, high, true],
            1
        ]),
    );
}

#[test]
fn an_arc_of_an_ellipse_is_drawn_as_fusion_draws_it() {
    let got = script(
        r#"
        const s = sketch(), about = (a) => { const g = a.geometry; return [P(g.center), g.normal.z, g.majorRadius, g.minorRadius, g.startAngle, g.endAngle, a.length, at(a.startSketchPoint), at(a.endSketchPoint)] }
        const last = s.sketchCurves.sketchEllipticalArcs.addByEndPoints(point(0, 0, 0), vector(3, 0, 0), vector(0, 1, 0), point(0, 1, 0), point(3, 0, 0))
        return [oval(s, [0, 0], [3, 0], [0, 1], 0.5, 1.2), oval(s, [0, 0], [3, 0], [0, 1], 0.5, -1.2), oval(s, [0, 0], [3, 0], [0, -1], 0.5, 1.2), last].map(about)"#,
    );
    let (a, b) = ([2.632_747_685_671_118, 0.479_425_538_604_203], [-0.386_533_482_886_574, 0.991_664_810_452_469]);
    let quarter = std::f64::consts::FRAC_PI_2;
    is(
        &got,
        json!([
            [[0, 0], 1, 3, 1, 0.5, 1.7, 3.097_582_610_585_203, a, b],
            [
                [0, 0],
                1,
                3,
                1,
                5.583_185_307_179_586,
                6.783_185_307_179_586,
                1.637_270_990_854_963,
                [2.294_526_561_853_465, -0.644_217_687_237_691],
                a
            ],
            [[0, 0], -1, 3, 1, 0.5, 1.7, 3.097_582_610_585_203, [a[0], -a[1]], [b[0], -b[1]]],
            [[0, 0], 1, 3, 1, quarter, 4.0 * quarter, 10.023_669_915_801_639, [0, 1], [3, 0]],
        ]),
    );
}

#[test]
fn a_fitted_spline_follows_its_points() {
    let got = script(
        r#"
        const s = sketch(), c = fitted(s, [[0, 0], [2, 1], [5, 0]]), g = c.geometry, first = cps(c), out = [c.fitPoints.count, g.degree, g.controlPointCount, g.knotCount, g.isClosed]
        c.isClosed = true
        out.push([c.geometry.controlPointCount, c.geometry.knotCount, c.geometry.isClosed, c.geometry.isPeriodic, s.profiles.count, c.geometry.getData().length])
        c.isClosed = false; c.fitPoints.item(1).move(vector(1, 1, 0)); c.fitPoints.item(1).move(vector(-1, -1, 0))
        return [out, first.slice(0, 4), cps(c).slice(0, 4)]"#,
    );
    let points = json!([
        [0, 0],
        [0.077_075_503_3, 0.078_371_021_4],
        [0.233_308_125_1, 0.227_996_733_2],
        [0.473_902_107_8, 0.431_085_608_7]
    ]);
    assert!(near(&got[1], &points, 1e-10) && near(&got[2], &points, 1e-10), "{got}");
    assert_eq!(got[0], json!([3, 5, 15, 21, false, [20, 20, true, true, 1, 7]]));
}

/// The strength of a tangent is kept, and with one at each end both get the mean.
#[test]
fn a_spline_runs_along_the_lines_at_its_ends() {
    let got = script(
        r#"
        const s = sketch(), c = fitted(s, four), out = []
        const end = line(s, c.endSketchPoint, point(8, 3.5, 0)), g = s.geometricConstraints, show = () => { const all = cps(c); out.push([all[1], all.at(-2)]) }
        const first = g.addTangent(end, c); show()
        c.fitPoints.item(1).move(vector(0.4, -0.7, 0)); show()
        c.fitPoints.item(1).move(vector(-0.4, 0.7, 0)); show()
        g.addTangent(line(s, c.startSketchPoint, point(-2, 0, 0)), c); show()
        const none = sketch(), d = fitted(none, four), a = none.sketchCurves.sketchArcs.addByCenterStartSweep(point(6, 5, 0), d.endSketchPoint, 1)
        none.geometricConstraints.addTangent(d, a); out.push([cps(d)[1], cps(d).at(-2)])
        return [out, first.objectType.split("::").pop(), first.curveTwo.fitPoints.count]"#,
    );
    let one = json!([[-0.030_499_693_270_162, 0.210_602_318_717_911], [5.823_853_035_650_268, 2.955_963_258_912_567]]);
    is(
        &got,
        json!([
            [
                one,
                [[0.012_909_329_015_678, 0.134_604_692_892_741], [5.833_311_787_399_902, 2.958_327_946_849_976]],
                one,
                [[-0.297_775_825_336_003, 0], [5.797_391_363_204_18, 2.949_347_840_801_045]],
                [[-0.034_507_132_311_209, 0.220_317_009_571_325], [5.805_687_294_904_473, 3]],
            ],
            "TangentConstraint",
            4
        ]),
    );
}

#[test]
fn a_tangent_handle_turns_the_end_of_a_spline() {
    let got = script(
        r#"
        const s = sketch(), c = fitted(s, [[0, 0], [1, 0], [1, 2]]), before = cps(c)[1], none = c.getTangentHandle(c.startSketchPoint)
        const h = c.activateTangentHandle(c.startSketchPoint), out = [none, at(h.startSketchPoint), at(h.endSketchPoint), cps(c)[1]], k = s.geometricConstraints.item(0)
        out.push(k.objectType.split("::").pop(), at(k.point), s.sketchCurves.sketchLines.count, c.activateTangentHandle(c.startSketchPoint).equals(h), h.isConstruction)
        s.geometricConstraints.addHorizontal(h); out.push(h.length)
        const d = s.sketchDimensions.addDistanceDimension(h.startSketchPoint, h.endSketchPoint, F.DimensionOrientations.AlignedDimensionOrientation, point(0, 1, 0))
        d.parameter.value = 2; out.push(cps(c)[1])
        c.startSketchPoint.move(vector(-1, -1, 0)); out.push(at(h.startSketchPoint), at(h.endSketchPoint))
        c.startSketchPoint.move(vector(1, 1, 0)); d.deleteMe(); h.deleteMe()
        out.push(c.getTangentHandle(c.startSketchPoint), cps(c)[1])
        return out"#,
    );
    let (free, half) =
        ([0.067_240_913_987_093, -0.028_528_077_607_313], [0.419_311_455_447_164, -0.177_899_868_299_354]);
    let long = 2.0 * f64::hypot(half[0], half[1]);
    is(
        &got,
        json!([
            null,
            [-half[0], -half[1]],
            half,
            free,
            "MidPointConstraint",
            [0, 0],
            0,
            true,
            false,
            long,
            [0.154_235_148_816_428, 0],
            [-2, -1],
            [0, -1],
            null,
            free
        ]),
    );
}

#[test]
fn a_control_point_spline_is_drawn_towards_its_points() {
    let got = script(
        r#"
        const s = sketch(), list = [[0, 0], [1, 2], [3, 2.5], [4, -1], [6, 0.5]], c = steered(s, list), g = c.geometry
        const out = [g.degree, g.knots, cps(c), c.controlPoints.length, c.controlFrameLines.map((l) => l.isConstruction), c.degree, s.sketchCurves.sketchLines.count, s.sketchPoints.count]
        c.controlPoints[1].move(vector(0.5, -1, 0)); out.push(cps(c)[1], c.geometry.knots)
        const few = steered(s, list.slice(0, 3), 5), a = s.sketchPoints.add(point(20, 0, 0))
        const round = s.sketchCurves.sketchControlPointSplines.add([a, ...pts([[22, 3], [25, 2], [24, -2]]), a], F.SplineDegrees.SplineDegreeThree)
        out.push(few.geometry.degree, few.degree, round.geometry.isClosed, round.geometry.isPeriodic)
        return out"#,
    );
    let knots = json!([0, 0, 0, 0, 0.5, 1, 1, 1, 1]);
    is(
        &got,
        json!([
            3,
            knots,
            [[0, 0], [1, 2], [3, 2.5], [4, -1], [6, 0.5]],
            5,
            [true, true, true, true],
            3,
            4,
            6,
            [1.5, 1],
            knots,
            2,
            5,
            true,
            false
        ]),
    );
}

#[test]
fn constraints_and_dimensions_hold_them_as_in_fusion() {
    let got = script(
        r#"
        const shape = (e) => [at(e.centerSketchPoint), e.majorAxisRadius, e.minorAxisRadius, P(e.geometry.majorAxis)], kinds = (s) => s.sketchDimensions.toArray().map((d) => d.objectType.split("::").pop())
        const out = []
        { const s = sketch(), e = ellipse(s), q = s.sketchPoints.add(point(4, 5, 0)); s.geometricConstraints.addCoincident(q, e); out.push(shape(e), at(q)) }
        { const s = sketch(), c = fitted(s, [[0, 0], [1, 2], [4, 1]]), q = s.sketchPoints.add(point(2.5, 3, 0)); s.geometricConstraints.addCoincident(q, c); out.push(at(q), c.fitPoints.toArray().map(at)) }
        { const s = sketch(), e = ellipse(s), D = s.sketchDimensions, a = D.addEllipseMajorRadiusDimension(e, point(1, 1, 0)), b = D.addEllipseMinorRadiusDimension(e, point(1, 1, 0))
          out.push([a.parameter.expression, b.parameter.expression, a.ellipse.equals(e)], kinds(s)); a.parameter.value = 4; b.parameter.value = 1; out.push(shape(e))
          const g = s.geometricConstraints; g.addHorizontal(e.majorAxisLine); const before = s.isFullyConstrained; e.centerSketchPoint.isFixed = true; out.push([before, s.isFullyConstrained]) }
        { const s = sketch(), e = ellipse(s); e.centerSketchPoint.move(vector(1, 1, 0)); out.push(shape(e), at(e.majorAxisLine.startSketchPoint)) }
        { const s = sketch(), c = fitted(s, four), r = []; for (const p of c.fitPoints.toArray()) { p.isFixed = true; r.push(s.isFullyConstrained) } out.push(r) }
        { const s = sketch(), a = oval(s, [2, 3], [3, 0], [0, 1.5], 0.4, 1.8); for (const p of s.sketchPoints.toArray()) p.isFixed = true; out.push(s.isFullyConstrained) }
        { const s = sketch(), e = ellipse(s), c = circle(s, 4, 2, 1), g = s.geometricConstraints; c.centerSketchPoint.isFixed = true; g.addConcentric(c, e); out.push(shape(e)) }
        return out"#,
    );
    is(
        &got,
        json!([
            [[2, 3], 3, 1.5, [1, 0]],
            [3.727_536_422_003_484, 4.226_337_831_783_253],
            [2.166_777_705_325_739, 1.950_792_889_328_308],
            [[0, 0], [1, 2], [4, 1]],
            ["30 mm", "15 mm", true],
            ["SketchEllipseMajorRadiusDimension", "SketchEllipseMinorRadiusDimension"],
            [[2, 3], 4, 1, [1, 0]],
            [false, true],
            [[3, 4], 3, 1.5, [1, 0]],
            [0, 4],
            [false, false, false, true],
            false,
            [[4, 2], 3, 1.5, [1, 0]],
        ]),
    );
}

/// A point that is on its curve already stays where it is, to the last digit, each time the sketch is solved.
#[test]
fn a_point_on_a_curve_keeps_its_numbers() {
    let host = open();
    built(
        &host,
        &format!(
            "{SHORT}
            for (let k = 0; k < 12; k += 1) {{
                const s = sketch(), slant = 0.3 + k / 50, moved = (x) => four.map(([a, b]) => [a + x, b])
                const curves = [ellipse(s, [2, 3], [5, 3 + slant], [2, 4.5]), fitted(s, moved(20)), steered(s, moved(40)), oval(s, [60, 3], [3, slant], [-slant / 2, 1.5], 0, 3)]
                const held = curves.map((curve, i) => {{
                    const q = s.sketchPoints.add(point(20 * i + 3 + k * 0.13, 5 - k * 0.21, 0)); s.geometricConstraints.addCoincident(q, curve); return q
                }})
                if (k > 3) continue
                const i = root.constructionPlanes.createInput(); i.setByDistanceOnPath(line(s, held[k], point(20 * k + 9, 7, 0)), value(0.4))
                const on = sketch(root.constructionPlanes.add(i)); for (let n = 1; n < 9; n += 1) circle(on, n / 10, n * 0.7, 0.01)
            }}"
        ),
    );
    let back = Model::from_outline(&host.model().outline()).unwrap().0;
    assert_eq!(back.doc.to_json(), host.model().doc.to_json());
}

/// A curve has no direction where it comes to a point, so nothing is beside it there.
#[test]
fn a_point_goes_to_the_cusp_of_a_spline() {
    let at = script(
        "const s = sketch(), q = s.sketchPoints.add(point(1.1, 3, 0))
        s.geometricConstraints.addCoincident(q, steered(s, [[0, 0], [2, 2], [0, 2], [2, 0]]))
        return at(q)",
    );
    is(&at, json!([1, 1.5]));
}

/// What is not known to come out as in Fusion is refused, and so is what Fusion refuses.
#[test]
fn what_is_not_known_is_refused() {
    let got = script(
        r#"
        const s = sketch(), c = s.sketchCurves, g = s.geometricConstraints, f = fitted(s, four), p = steered(s, [[0, 9], [1, 8], [3, 9], [4, 8]]), e = ellipse(s, [9, 9], [12, 9], [9, 10])
        const three = fitted(s, [[20, 0], [21, 1], [23, 0]]), l = line(s, three.endSketchPoint, point(25, 0, 0)), far = line(s, point(0, 20, 0), point(5, 21, 0)), a = oval(s, [30, 0], [3, 0], [0, 1], 0.5, 1.2)
        const profile = (() => { const s = sketch(); ellipse(s); rect(s, 9, 9, 10, 10); return s })(), [free, plain] = [0, 1].map((i) => prof(profile, i))
        const fusion = {
          twice: () => fitted(s, [[0, 0], [1, 0], [0, 0]]), inner: () => f.activateTangentHandle(f.fitPoints.item(1)), many: () => f.activateTangentHandle(f.startSketchPoint),
          steered: () => g.addTangent(line(s, p.endSketchPoint, point(9, 5, 0)), p), axis: () => e.majorAxisLine.endSketchPoint.move(vector(0, 1, 0)), arc: () => a.startSketchPoint.move(vector(0, 1, 0)),
          line: () => e.minorAxisLine.deleteMe(), frame: () => p.controlFrameLines[0].deleteMe(), fit: () => f.fitPoints.item(1).deleteMe(), perimeter: () => free.areaProperties().perimeter, loops: () => free.profileLoops,
          path: () => root.features.sweepFeatures.createInput(plain, root.features.createPath(f, false), NEW), two: () => g.addTangent(e, a),
          across: () => g.addPerpendicular(l, e), across2: () => g.addPerpendicular2(l, e), centre: () => a.centerSketchPoint.move(vector(1, 0, 0)),
          tangent: () => { far.startSketchPoint.isFixed = far.endSketchPoint.isFixed = true; g.addTangent(far, e) },
          turned: () => { const b = ellipse(s, [70, 0], [72, 1], [69.5, 1]), t = line(s, point(60, 3, 0), point(80, 3.4, 0)); for (const q of [b.centerSketchPoint, t.startSketchPoint, t.endSketchPoint]) q.isFixed = true; g.addTangent(t, b) },
          stuck: () => { const q = s.sketchPoints.add(point(3, 40, 0)); q.isFixed = true; g.addCoincident(q, e) },
          handled: () => { g.addTangent(l, three); three.activateTangentHandle(three.startSketchPoint) },
        }
        const wrong = {
          one: () => fitted(s, [[0, 0]]), closed: () => { fitted(s, [[0, 30], [1, 30]]).isClosed = true }, degree: () => steered(s, [[0, 0], [1, 2], [3, 0], [4, 4], [5, 5]], 4), lone: () => steered(s, [[0, 0]]),
          beyond: () => ellipse(s, [0, 0], [3, 0], [4, 1]), flat: () => ellipse(s, [0, 0], [3, 0], [2, 0]), level: () => ellipse(s, [2, 3], [2.5, 3.5], [1, 5]), skew: () => oval(s, [0, 0], [3, 0], [0.5, 1], 0.5, 1.2), full: () => oval(s, [0, 0], [3, 0], [0, 1], 0, 2 * Math.PI),
          off: () => c.sketchEllipticalArcs.addByEndPoints(point(0, 0, 0), vector(3, 0, 0), vector(0, 1, 0), point(5, 1, 0), point(1, 2, 0)), away: () => g.addTangent(far, f), circle: () => g.addTangent(circle(s, 40, 0, 1), f),
          equal: () => g.addEqual(circle(s, 50, 0, 1), e), middle: () => g.addMidPoint(s.sketchPoints.add(point(3, 4, 0)), f), concentric: () => g.addConcentric(circle(s, 60, 0, 1), f), again: () => g.addTangent(l, three),
          radius: () => s.sketchDimensions.addRadialDimension(e, point(0, 0, 0)), arcs: () => s.sketchDimensions.addEllipseMajorRadiusDimension(a, point(0, 0, 0)), smooth: () => g.addSmooth(l, f),
        }
        const each = (all) => Object.fromEntries(Object.entries(all).map(([name, f]) => [name, says(f)]))
        return [each(fusion), each(wrong), extrude(plain, "5 mm").bodies.item(0).volume]"#,
    );
    for (name, says) in got[0].as_object().unwrap() {
        assert!(says.as_str().unwrap().starts_with("NEEDS_FUSION: "), "{name}: {says}");
    }
    for (name, says) in got[1].as_object().unwrap() {
        let says = says.as_str().unwrap();
        assert!(!says.starts_with("nothing") && !says.starts_with("INTERNAL"), "{name}: {says}");
    }
    is(&got[2], json!(0.5));
}

/// The axes of an ellipse stay on its centre, whatever is done to that.
#[test]
fn an_ellipse_stays_in_one_piece() {
    let got = script(
        r#"
        const all = (e) => [e.centerSketchPoint, e.majorAxisLine.startSketchPoint, e.majorAxisLine.endSketchPoint].map(at), out = []
        { const s = sketch(), e = ellipse(s); e.centerSketchPoint.isFixed = true; out.push(e.centerSketchPoint.move(vector(0.7, 0.3, 0)), all(e)) }
        { const s = sketch(), e = ellipse(s), q = s.sketchPoints.add(point(4, 4, 0)); e.centerSketchPoint.isFixed = true; q.merge(e.centerSketchPoint); out.push(all(e)) }
        return out"#,
    );
    is(&got, json!([true, [[2, 3], [-1, 3], [5, 3]], [[4, 4], [1, 4], [7, 4]]]));
}

/// Each says what helps, and that does help.
#[test]
fn what_is_refused_says_what_to_do() {
    let got = script(
        r#"
        const s = sketch(), g = s.geometricConstraints, hint = (f) => { try { f(); return "nothing" } catch (e) { return `${e.code}: ${e.hint}` } }
        const fixed = (q) => { q.isFixed = true; return q }, out = []
        { const q = fixed(s.sketchPoints.add(point(3, 40, 0))), e = ellipse(s); out.push(hint(() => g.addCoincident(q, e))); q.isFixed = false; g.addCoincident(q, e) }
        { const l = line(s, point(0, 20, 0), point(5, 21, 0)), e = ellipse(s); fixed(l.startSketchPoint); fixed(l.endSketchPoint)
          out.push(hint(() => g.addTangent(l, e))); fixed(e.centerSketchPoint); out.push(hint(() => g.addTangent(l, e)))
          fixed(e.majorAxisLine.endSketchPoint); l.endSketchPoint.isFixed = false; g.addTangent(l, e) }
        { const e = ellipse(s, [50, 0], [52, 1], [49.5, 1]); out.push(hint(() => g.addHorizontal(e.majorAxisLine))); fixed(e.centerSketchPoint); g.addHorizontal(e.majorAxisLine) }
        { const q = s.sketchPoints.add(point(30, 5, 0)), a = oval(s, [30, 0], [3, 0], [0, 1], 0.5, 1.2), up = () => g.addVerticalPoints(q, a.startSketchPoint)
          fixed(q); fixed(a.centerSketchPoint); out.push(hint(up)); fixed(a.startSketchPoint); fixed(a.endSketchPoint); q.isFixed = false; up() }
        { const e = ellipse(s, [70, 0], [73, 0], [70, 1]), c = e.centerSketchPoint, end = fixed(e.minorAxisLine.endSketchPoint), move = () => c.move(vector(1, 0, 0)); out.push(hint(move)); end.isFixed = false; move() }
        return out"#,
    );
    let starts = [
        "Let go of the point",
        "Fix its centre and an end",
        "Fix its centre and an end",
        "Fix its centre first",
        "Fix its centre and both",
        "Let go of that end",
    ];
    for (i, start) in starts.iter().enumerate() {
        assert!(got[i].as_str().unwrap().starts_with(&format!("NEEDS_FUSION: {start}")), "{}", got[i]);
    }
}

/// The area and the centroid are those of the curves, and not of the straight pieces they are taken as.
#[test]
fn a_profile_with_an_ellipse_round_it_is_measured() {
    let got = script(
        r#"
        const s = sketch(), e = ellipse(s); circle(s, 3, 3, 0.5); const half = oval(s, [20, 1], [3, 0], [0, 2], 0, Math.PI); line(s, half.startSketchPoint, half.endSketchPoint)
        return s.profiles.toArray().map((p) => p.areaProperties()).map((a) => [a.area, a.centroid.x, a.centroid.y]).sort((p, q) => p[0] - q[0])"#,
    );
    let pi = std::f64::consts::PI;
    let ring = pi * (4.5 - 0.25);
    is(
        &got,
        json!([
            [pi * 0.25, 3, 3],
            [pi * 3.0, 20, 1.0 + 8.0 / (3.0 * pi)],
            [ring, (pi * 4.5 * 2.0 - pi * 0.25 * 3.0) / ring, 3],
        ]),
    );
}

/// With a circle cut where it begins, and a part of an ellipse that was typed in to six decimals.
#[test]
fn a_profile_beside_an_ellipse_is_what_is_drawn() {
    let got = script(
        r#"
        const s = sketch(); circle(s, 0, 0.3, 1); line(s, point(1, 0.1 + 0.2, 0), point(-1, 0.1 + 0.2, 0)); ellipse(s, [5, 5], [6, 5], [5, 5.5])
        const half = s.profiles.toArray().find((p) => p.areaProperties().area < 4)
        const t = sketch(), k = Math.PI / 6; ellipse(t, [0, 0], [2 * Math.cos(k), 2 * Math.sin(k)], [-Math.sin(k), Math.cos(k)])
        oval(t, [0, 0], [1.732051, 1], [-0.5, 0.866025], 0, Math.PI); circle(t, 1.488825, 0.98328, 0.2)
        return [extrude(half, "10 mm").bodies.item(0).volume, t.profiles.toArray().reduce((sum, p) => sum + p.areaProperties().area, 0)]"#,
    );
    let pi = std::f64::consts::PI;
    assert!(near(&got, &json!([pi / 2.0, pi * 2.0]), 1e-5), "{got}");
}

/// Three ellipses that touch, of which the small one came out both inside and outside another. A feature of
/// another sketch is none the worse for it.
#[test]
fn regions_that_cannot_be_told_apart_are_refused() {
    let got = script(
        r#"
        const s = sketch(), draw = (x, y, u, v, r) => { const l = Math.hypot(u, v); ellipse(s, [x, y], [x + u, y + v], [x - v / l * r, y + u / l * r]) }
        draw(0.7521731909322571, 0.12374391827353204, -3.8701838822890093, 0.13814879223738274, 1.1185497260406134)
        draw(0.7520183051080254, 0.12485924178408858, -3.874026253356439, 0.1382859482326631, 1.1196602373846578)
        draw(0.7381055295524945, -0.27035606227427933, -2.505728853539018, 0.08944366090069078, 0.7241987481484812)
        return [says(() => s.profiles.count), box(0, 0, 1, 1, "10 mm").bodies.item(0).volume]"#,
    );
    assert!(got[0].as_str().unwrap().starts_with("NEEDS_FUSION: "), "{got}");
    is(&got[1], json!(1));
}

/// A dimension is no way round what cannot be moved by hand, and does not turn an ellipse inside out.
#[test]
fn a_dimension_does_not_shape_what_it_does_not_measure() {
    for text in [
        "const s = sketch(), a = oval(s, [30, 0], [3, 0], [0, 1], 0.5, 1.2); a.centerSketchPoint.isFixed = true
        s.sketchDimensions.addDistanceDimension(a.centerSketchPoint, a.startSketchPoint, F.DimensionOrientations.AlignedDimensionOrientation, point(1, 1, 0)).parameter.value += 0.3",
        "const s = sketch(), e = ellipse(s, [0, 0], [2, 1], [-0.5, 1])
        s.sketchDimensions.addDistanceDimension(e.minorAxisLine.startSketchPoint, e.majorAxisLine.endSketchPoint, F.DimensionOrientations.VerticalDimensionOrientation, point(1, 1, 0)).parameter.value = 4",
    ] {
        let host = open();
        built(&host, &format!("{SHORT}\n{text}"));
        assert_eq!(host.model().first_issue().map(|issue| issue.code), Some("NEEDS_FUSION"), "{text}");
    }
}

/// Not of the straight pieces it is taken as.
#[test]
fn a_profile_ends_where_its_curves_do() {
    let got = script(
        r#"
        const s = sketch(), a = oval(s, [1, 2], [30, 0], [0, 10], 0.5, 1.2); line(s, a.endSketchPoint, a.startSketchPoint)
        const { minPoint: p, maxPoint: q } = s.profiles.item(0).boundingBox, [[l], [r]] = [a.endSketchPoint, a.startSketchPoint].map(at)
        return [p.x - l, p.y - at(a.startSketchPoint)[1], q.x - r, q.y]"#,
    );
    is(&got, json!([0, 0, 0, 12]));
}

/// The Mahitos before this one refuse such a document with words.
#[test]
fn only_sketches_with_them_need_the_fourth_format() {
    let format = |text: &str| {
        let host = open();
        built(&host, &format!("{SHORT}\n{text}"));
        let text = host.model().doc.to_json();
        assert_eq!(mahito_model::Document::from_json(&text).map(|d| d.to_json()).as_ref(), Ok(&text));
        serde_json::from_str::<Json>(&text).unwrap()["mahito"].clone()
    };
    assert_eq!(format("circle(sketch(), 0, 0, 1)"), 1);
    for draw in ["ellipse(s)", "oval(s, [0, 0], [3, 0], [0, 1], 0, 1)", "fitted(s, four)", "steered(s, four)"] {
        assert_eq!(format(&format!("const s = sketch(); {draw}")), 4, "{draw}");
        assert_eq!(format(&format!("const s = sketch(); {draw}.deleteMe(); if (s.sketchCurves.count) throw 1")), 1);
    }
}

#[test]
fn an_svg_file_is_drawn_into_a_sketch() {
    let name = format!("mahito-{}.svg", std::process::id());
    let path = std::env::temp_dir().join(&name);
    let file = r#"<svg><path d="M0 0H96V48Q48 96 0 48Z"/><path d="M288 0A96 96 0 0 1 192 96"/><ellipse cx="48" cy="24" rx="24" ry="12"/><circle cx="48" cy="24" r="3"/></svg>"#;
    std::fs::write(&path, file).unwrap();
    let host = open();
    let got = built(
        &host,
        &format!(
            r#"{SHORT}
        const s = sketch(), tried = (scale, name = "{name}") => says(() => s.importSVG(name, 1, 2, scale)), tips = (c) => [at(c.startSketchPoint), at(c.endSketchPoint)]
        const answer = s.importSVG("{name}", 1, 2, 2), [a, b, q, z, arc, e, c] = s.sketchCurves.toArray()
        return {{
          answer, ends: [tips(a), tips(q), tips(arc)], cps: cps(q), profiles: s.profiles.toArray().map((p) => p.areaProperties().area),
          bare: [q.controlPoints.length, q.controlFrameLines.length, q.isControlFrameDisplayed, e.majorAxisLine], axis: [e.majorAxisRadius, e.minorAxisRadius],
          arc: [arc.geometry.normal.z, P(arc.geometry.startPoint), P(arc.geometry.endPoint), arc.geometry.endAngle], points: s.sketchPoints.count,
          held: [s.isFullyConstrained, ...[a, q, arc, e].map((c) => c.isFixed), a.startSketchPoint.isFixed],
          same: says(() => {{ a.isFixed = true }}), free: says(() => {{ a.isFixed = false }}), loose: says(() => {{ a.startSketchPoint.isFixed = false }}),
          none: tried(0), wider: says(() => {{ c.radius = 2 }}), gone: tried(1, "mahito-none.svg"), out: tried(1, "../{name}"), count: s.sketchCurves.count,
        }}"#
        ),
    );
    std::fs::remove_file(&path).unwrap();
    let quarter = std::f64::consts::FRAC_PI_2;
    is(&got["ends"], json!([[[1, 2], [6.08, 2]], [[6.08, -0.54], [1, -0.54]], [[16.24, 2], [11.16, -3.08]]]));
    is(&got["cps"], json!([[6.08, -0.54], [3.54, -3.08], [1, -0.54]]));
    // The parabola has two thirds of the box round it.
    let (hole, oval) = (0.15875 * 0.15875 * std::f64::consts::PI, 1.27 * 0.635 * std::f64::consts::PI);
    let all = 5.08 * 2.54 + 5.08 * 1.27 * 2.0 / 3.0;
    assert!(near(&got["profiles"], &json!([all - oval, oval - hole, hole]), 1e-6), "{got}");
    is(&got["bare"], json!([0, 0, false, null]));
    is(&got["axis"], json!([1.27, 0.635]));
    // An arc runs to the right.
    is(&got["arc"], json!([-1, [16.24, 2], [11.16, -3.08], quarter]));
    // The origin, four corners, the ends and the centre of the arc, the centre of the ellipse and the
    // circle, which are one's own each, and where those two start.
    is(&json!([got["answer"], got["points"], got["count"]]), json!([true, 12, 7]));
    assert_eq!(got["held"], json!([true, true, true, true, true, true]));
    for (what, code) in [
        ("same", "nothing"),
        ("free", "NEEDS_FUSION"),
        ("loose", "NEEDS_FUSION"),
        ("wider", "NEEDS_FUSION"),
        ("none", "TYPE_ERROR"),
        ("gone", "FILE_ERROR: mahito-none.svg could not"),
        ("out", "OUTSIDE_PROJECT"),
    ] {
        assert!(got[what].as_str().unwrap().starts_with(code), "{what}: {}", got[what]);
    }
    // It is in the document, without the file.
    let again = mahito_model::Model::new(serde_json::from_str(&host.model().doc.to_json()).unwrap()).unwrap();
    assert_eq!(again.doc.to_json(), host.model().doc.to_json());
    assert!(again.doc.to_json().contains("\"mahito\": 5"), "{}", again.doc.to_json());
}

/// As Fusion 2707.1.38 has it. The outer edge in the plane of the sketch runs as its curve does, and all others as
/// round a drawn one.
#[test]
fn an_imported_circle_looks_down_and_so_does_its_edge() {
    let name = format!("mahito-down-{}.svg", std::process::id());
    let path = std::env::temp_dir().join(&name);
    // A disc, a square with a round bow, one with a round notch, and one round a hole with a notch.
    let file = r#"<svg><circle cx="60" r="20"/><path d="M110 10h80v80h-80v-20a20 20 0 0 1 0 -40z"/>
        <path d="M210 10h80v80h-80v-20a20 20 0 0 0 0 -40z"/><path d="M310 10h80v80h-80zM330 30v40h40v-10a10 10 0 0 1 0 -20v-10z"/></svg>"#;
    std::fs::write(&path, file).unwrap();
    let host = open();
    let got = built(
        &host,
        &format!(
            r#"{SHORT}
        const s = sketch(), kinds = ["Circle3D", "Arc3D"], x = root.features, out = {{}}
        s.importSVG("{name}", 0, 0, 1)
        const [disc, bow, notch, hole] = [40, 90, 210, 310].map((from) => s.profiles.toArray().find((p) => Math.abs(p.boundingBox.minPoint.x * 96 / 2.54 - from) < 1))
        // Which way the round edges run, from the lowest one: along z, or along x for those that are not level.
        const runs = (f) => f.bodies.item(0).edges.toArray().map((e) => e.geometry).filter((g) => kinds.includes(g.objectType.split("::").pop()))
          .map((g) => [Math.round(g.center.z * 1e6), Math.round(g.normal.z + g.normal.x)]).sort((a, b) => a[0] - b[0]).map(([, way]) => way)
        const swept = (list, profile, set) => {{ const i = list.createInput(profile, NEW); set(i); return runs(list.add(i)) }}
        const taller = (p, d, taper) => swept(x.extrudeFeatures, p, (i) => {{ i.setDistanceExtent(false, value(d)); if (taper) i.taperAngle = value(taper) }})
        out.up = [disc, notch, bow, hole].map((p) => taller(p, 1)); out.below = [disc, notch, bow, hole].map((p) => taller(p, -1))
        out.taper = ["5 deg", "-5 deg"].map((t) => taller(disc, 1, t))
        out.symmetric = swept(x.extrudeFeatures, disc, (i) => i.setSymmetricExtent(value(1), true))
        out.revolved = ["90 deg", "-90 deg"].map((a) => {{ const l = x.revolveFeatures, i = l.createInput(disc, root.yConstructionAxis, NEW); i.setAngleExtent(false, value(a)); return runs(l.add(i)) }})
        out.path = [2, -2].map((to) => {{ const t = sketch(XZ), at = (z) => t.modelToSketchSpace(point(60 / 96 * 2.54, 0, z)); return runs(sweep(disc, line(t, at(0), at(to)))) }})
        const turned = s.sketchCurves.sketchCircles.item(0), edge = disc.profileLoops.item(0).profileCurves.item(0)
        out.curves = [turned.geometry, turned.worldGeometry, edge.geometry].map((g) => g.normal.z)
        // One that is drawn the other way round looks down too.
        const d = sketch(), arc = d.sketchCurves.sketchArcs.addByCenterStartEnd(point(0, 0, 0), point(0, 1, 0), point(1, 0, 0), C.Vector3D.create(0, 0, -1))
        line(d, arc.startSketchPoint, arc.endSketchPoint)
        out.drawn = [arc.geometry.normal.z, at(arc.startSketchPoint), at(arc.endSketchPoint), taller(prof(d), 1)]
        return out"#
        ),
    );
    std::fs::remove_file(&path).unwrap();
    is(&got["curves"], json!([-1, -1, -1]));
    is(&got["up"], json!([[-1, 1], [-1, -1], [-1, 1], [1, 1]]));
    is(&got["below"], json!([[-1, -1], [1, -1], [-1, -1], [-1, 1]]));
    is(&got["taper"], json!([[-1, -1], [-1, -1]]));
    is(&got["symmetric"], json!([-1, 1]));
    is(&got["revolved"], json!([[-1, -1], [-1, -1]]));
    is(&got["path"], json!([[-1, 1], [-1, -1]]));
    is(&got["drawn"], json!([-1, [0, 1], [1, 0], [-1, 1]]));
}

const SOLID: &str = r#"
const up = (s, h = 2, op = NEW) => extrude(prof(s), h, op)
const wave = (s) => { const c = fitted(s, [[0, 2], [1, 3], [4, 2], [6, 3.5]]), a = line(s, c.startSketchPoint, point(0, 0, 0)), b = line(s, a.endSketchPoint, point(6, 0, 0)); line(s, b.endSketchPoint, c.endSketchPoint) }
const curved = (b) => b.faces.toArray().find((f) => !isPlane(f))
const name = (o) => o.objectType.split("::").pop()
"#;

fn solid(text: &str) -> Json {
    script(&format!("{SOLID}\n{text}"))
}

/// Of an ellipse the sides are where Fusion says, also where the axis drawn first is the shorter one.
#[test]
fn an_elliptical_face_tells_its_axes() {
    let got = solid(
        r#"
        const s = sketch(); ellipse(s, [1, 2], [1, 3], [4, 2]); const b = up(s).bodies.item(0), g = curved(b).geometry, e = b.edges.toArray().map((e) => e.geometry)
        return [name(g), g.surfaceType === C.SurfaceTypes.EllipticalCylinderSurfaceType, P(g.origin), Math.abs(g.axis.z), Math.abs(g.majorAxis.x), g.majorRadius, g.minorRadius,
          e.map((e) => [name(e), P(e.center), Math.abs(e.majorAxis.x), e.majorRadius, e.minorRadius]), b.volume]"#,
    );
    let edge = json!(["Ellipse3D", [1, 2], 1, 3, 1]);
    is(&got, json!(["EllipticalCylinder", true, [1, 2], 1, 1, 3, 1, [edge, edge], 18.84955592153876]));
}

/// The numbers are Fusion's for this one: it has the points of the sketch for its own.
#[test]
fn a_face_from_a_spline_is_made_of_its_points() {
    let got = solid(
        r#"
        const s = sketch(); wave(s); const b = up(s).bodies.item(0), g = curved(b).geometry, drawn = cps(s.sketchCurves.sketchFittedSplines.item(0))
        const near = (p) => Math.min(...drawn.map(([x, y]) => Math.hypot(x - p.x, y - p.y))), m = measureBody(b)
        return [name(g), [g.degreeU, g.degreeV].sort(), [g.controlPointCountU, g.controlPointCountV].sort(), Math.max(...g.controlPoints.map(near)) < 1e-9, m.faces, m.edges]"#,
    );
    let kinds = [json!({ "Nurbs": 1, "Plane": 5 }), json!({ "Line3D": 10, "NurbsCurve3D": 2 })];
    is(&got, json!(["NurbsSurface", [1, 5], [2, 20], true, kinds[0], kinds[1]]));
}

/// Parameters, and what was built on it, go on as with any other body.
#[test]
fn a_body_from_an_ellipse_follows_its_dimensions() {
    let got = solid(
        r#"
        const s = sketch(), e = ellipse(s, [0, 0], [3, 0], [0, 1.5]), wide = s.sketchDimensions.addEllipseMinorRadiusDimension(e, point(0, 4, 0)).parameter
        const b = up(s).bodies.item(0), t = root.sketches.add(flat(b, "z", true)); circle(t, 0, 0, 0.5); extrude(smallest(t), 1, JOIN)
        const all = () => { const m = measureBody(body()); return [m.volume / Math.PI, m.faces, t.profiles.count] }
        const was = all(); wide.value = 2; const wider = all(); wide.value = 3; return [was, wider, all()]"#,
    );
    let kinds = |curved: Json| [curved, json!(2)];
    let oval = kinds(json!({ "Cylinder": 1, "EllipticalCylinder": 1, "Plane": 3 }));
    let round = kinds(json!({ "Cylinder": 2, "Plane": 3 }));
    is(&got, json!([[9.25, oval[0], oval[1]], [12.25, oval[0], oval[1]], [18.25, round[0], round[1]]]));
}

/// To the left or to the right, seen from above: in the sketch, at the edge in its plane and at the other end. Then the
/// same of what is made of that body's upper end, whose curves all go to the left.
#[test]
fn ellipses_and_their_edges_run_as_in_fusion() {
    let got = solid(
        r#"
        const way = (c) => (c.geometry.normal.z > 0 ? "L" : "R"), high = (e) => e.pointOnEdge.z
        const made = (s) => [way(s.sketchCurves.toArray().find((c) => !c.objectType.endsWith("Line"))), ...up(s, 1).bodies.item(0).edges.toArray().filter((e) => !isLine(e)).sort((a, b) => high(a) - high(b)).map(way)].join("")
        const both = (draw) => { const s = sketch(); draw(s); const first = made(s), t = sketch(); t.project(flat(body(root.bRepBodies.count - 1), "z", true)); return `${first} ${made(t)}` }
        const whole = (m, p) => both((s) => ellipse(s, [0, 0], m, p))
        const part = (u, v, from, sweep) => both((s) => { const c = oval(s, [0, 0], u, v, from, sweep); line(s, c.startSketchPoint, c.endSketchPoint) })
        return [
          [whole([2, 0], [0, 1]), whole([2, 0], [0, -1]), whole([1, 0], [0, 2]), whole([1, 0], [0, -2]), whole([1, 0], [0, 1]), whole([1, 0], [0, -1])],
          [part([2, 0], [0, 1], 0.3, 2.2), part([2, 0], [0, 1], 2.5, -2.2), part([2, 0], [0, -1], 0.3, 2.2), part([1, 0], [0, 2], 0.3, 2.2), part([1, 0], [0, -2], 0.3, 2.2), part([1, 0], [0, -1], 0.3, 2.2)]]"#,
    );
    is(
        &got,
        json!([
            ["RRL LLL", "LLL LLL", "RLL LLL", "LRL LLL", "RRL LLL", "LLL LLL"],
            ["LLL LLL", "LLL LLL", "RRL LLL", "LRL LLL", "RLL LLL", "RRL LLL"]
        ]),
    );
}

/// A sketch on the end of a body has its splines, as one curve each that Fusion holds, and they go with the body.
#[test]
fn a_sketch_on_a_spline_body_has_its_splines() {
    let got = solid(
        r#"
        const s = sketch(); wave(s); const b = up(s).bodies.item(0), t = root.sketches.add(flat(b, "z", true)), c = t.sketchCurves.sketchFixedSplines.item(0), from = name(c.referencedEntity)
        const drawn = s.sketchCurves.sketchFittedSplines.item(0); circle(t, 3, 1, 0.4); extrude(t.profiles.toArray().sort((p, q) => area(q) - area(p))[0], 1, JOIN)
        const all = () => { const m = measureBody(body()), bottom = area(prof(s)); return [m.volume - 3 * bottom + 0.16 * Math.PI, m.faces, t.profiles.count, Math.abs(c.length - drawn.length), c.geometry.controlPointCount] }
        const was = all(); drawn.fitPoints.item(3).move(vector(1, 0.5, 0))
        return [was, all(), name(c), c.isReference, c.isFixed, t.sketchPoints.count, t.sketchCurves.sketchControlPointSplines.count, from, at(c.startSketchPoint), at(c.endSketchPoint)]"#,
    );
    let same = json!([0, { "Cylinder": 1, "Nurbs": 1, "Plane": 6 }, 2, 0, 20]);
    is(&got, json!([same, same, "SketchFixedSpline", true, false, 6, 0, "BRepFace", [7, 4], [0, 2]]));
}

/// A cut that comes to slant leaves the end of a body a curve without a formula. What hangs on the splines that were
/// there is left out then, and not made as it was.
#[test]
fn a_spline_that_lost_its_formula_is_not_kept_as_it_was() {
    let got = solid(
        r#"
        const s = sketch(); rect(s, -10, -10, 10, 10); const c = fitted(s, [[1, 1], [4, 1.5], [5, 4], [2, 3]]); c.isClosed = true
        const big = (s) => s.profiles.toArray().sort((p, q) => area(q) - area(p))[0]; extrude(big(s), "40 mm")
        const i = sketch(XZ), a = line(i, point(-20, -2, 0), point(20, -2, 0)), b = line(i, a.endSketchPoint, point(20, -19, 0)), d = line(i, b.endSketchPoint, point(-20, -19, 0)); line(i, d.endSketchPoint, a.startSketchPoint)
        const input = root.features.extrudeFeatures.createInput(prof(i), CUT); input.setSymmetricExtent(value("400 mm"), true); root.features.extrudeFeatures.add(input)
        const t = root.sketches.add(flat(body(), "z", true)); extrude(big(t), "10 mm"); const was = [ma.issues().length, root.bRepBodies.count]
        a.endSketchPoint.move(vector(0, -0.01, 0)); c.fitPoints.item(2).move(vector(2, 3, 0))
        const slanted = [ma.issues().map((i) => i.name), root.bRepBodies.count], on = root.sketches.add(flat(body(), "z", true))
        return [was, slanted, says(() => extrude(big(on), "10 mm"))]"#,
    );
    let why = "NEEDS_FUSION: Extrude4: A profile over an edge without a formula, which its sketch lacks, is not something Mahito's own kernel can do.";
    assert_eq!(got, json!([[0, 2], [["Sketch3", "Extrude3"], 1], why]));
}

/// A spline that is projected runs as its edge does. When the body comes to go down, one that was projected by itself
/// turns round, and the line from its start stays where it is.
#[test]
fn a_projected_spline_keeps_its_way_along_the_face() {
    let got = solid(
        r#"
        const s = sketch(); wave(s); const e = up(s, 1), b = e.bodies.item(0), low = (e) => Math.abs(e.pointOnEdge.z) < 1e-6
        const wavy = b.edges.toArray().filter((e) => !isLine(e)), all = [wavy.find(low), wavy.find((e) => !low(e))].map((edge) => {
          const t = sketch(), c = t.project(edge).item(0); return [c, line(t, c.startSketchPoint, point(9, 9, 0))] })
        const look = () => all.map(([c, l]) => [at(c.startSketchPoint)[0], at(c.endSketchPoint)[0], cps(c)[0][0], at(l.startSketchPoint)[0]]), was = look()
        e.extentOne.distance.expression = "-1 cm"; const down = look(); e.extentOne.distance.expression = "1 cm"
        return [was, down, look()]"#,
    );
    let was = json!([[0, 6, 0, 0], [6, 0, 6, 6]]);
    is(&got, json!([was, [[6, 0, 6, 0], [0, 6, 0, 6]], was]));
}

/// Where Fusion makes something that Mahito has no exact way to, or nobody has looked what it is.
#[test]
fn what_cannot_be_made_of_them_is_refused() {
    for (what, text) in [
        (
            "Tapering a profile with an ellipse or a spline round it",
            "const i = root.features.extrudeFeatures.createInput(prof(s), NEW); i.setOneSideExtent(F.DistanceExtentDefinition.create(value(2)), F.ExtentDirections.PositiveExtentDirection, value('5 deg')); root.features.extrudeFeatures.add(i)",
        ),
        (
            "Sweeping a profile with an ellipse or a spline round it",
            "const t = sketch(XZ); sweep(prof(s), line(t, point(0, 0, 0), point(0, -4, 0)))",
        ),
        (
            "Hollowing out a solid with ",
            "up(s); const i = root.features.shellFeatures.createInput(collection([flat(body(), 'z', true)]), false); i.insideThickness = value('1 mm'); root.features.shellFeatures.add(i)",
        ),
        (
            "A construction plane or axis on an elliptical or a free-form face",
            "up(s); const i = root.constructionAxes.createInput(); i.setByCircularFace(curved(body())); root.constructionAxes.add(i)",
        ),
    ] {
        for draw in ["ellipse(s)", "fitted(s, [[0, 0], [3, 1], [4, 4], [1, 3]]).isClosed = true"] {
            let got = solid(&format!("const s = sketch(); {draw}; return says(() => {{ {text} }})"));
            let said = got.as_str().unwrap();
            assert!(said.starts_with("NEEDS_FUSION: ") && said.contains(what), "{draw}: {said}");
        }
    }
}

/// STEP has a kind of its own for each of these but the elliptical cylinder, which is told as what it is swept from.
#[test]
fn step_files_have_ellipses_and_splines() {
    let host = open();
    built(&host, &format!("{SHORT}\n{SOLID}\nup(ellipse(sketch()).parentSketch); const s = sketch(); wave(s); up(s)"));
    let model = host.model();
    let bodies = model.bodies().iter().map(|b| Part { name: b.id.clone(), brep: b.brep().clone() }).collect();
    let text = step(&[Product { name: "test".into(), bodies, children: Vec::new() }]).unwrap();
    let count = |what: &str| text.lines().filter(|l| l.contains(what)).count();
    assert_eq!(
        ["=ELLIPSE(", "=SURFACE_OF_LINEAR_EXTRUSION(", "=B_SPLINE_SURFACE_WITH_KNOTS(", "=B_SPLINE_CURVE_WITH_KNOTS("]
            .map(count),
        [3, 1, 1, 2]
    );
    // The first curve of the elliptical side is one round its own axis, with the longer half axis first.
    assert!(text.lines().any(|l| l.contains("=ELLIPSE(") && l.ends_with(",30.,15.);")), "{text}");
}
