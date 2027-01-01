//! Holes that no sketch has a point for, and those that stop at something. Fusion 2707.1.38 measured the numbers.

use serde_json::{Value as Json, json};

use crate::tests::{built, open};

const SHORT: &str = r#"
const holes = root.features.holeFeatures, D = (x) => value(`${x} mm`)
const block = (pts, h = "10 mm") => { const s = sketch(); let p = line(s, point(...pts[0], 0), point(...pts[1], 0)); const first = p; for (const q of pts.slice(2)) p = line(s, p.endSketchPoint, point(...q, 0)); line(s, p.endSketchPoint, first.startSketchPoint); extrude(prof(s), h); return s }
const FLAT = [[0, 0], [5, 0], [5, 4], [0, 4]], TRI = [[0, 0], [5, 0], [2, 4]]
const top = () => flat(body(), "z", true)
const edgeAt = (x, y, z = 1) => body().edges.toArray().reduce((p, q) => { const off = (e) => e.pointOnEdge.distanceTo(point(x, y, z)); return off(q) < off(p) ? q : p })
const corner = (x, y, z = 1) => body().vertices.toArray().find((v) => v.geometry.distanceTo(point(x, y, z)) < 1e-6)
const drag = (s, from, to) => s.sketchPoints.toArray().find((q) => q.geometry.distanceTo(point(...from, 0)) < 1e-6).move(vector(to[0] - from[0], to[1] - from[1], 0))
const put = (d, set, depth = "5 mm") => { const i = holes.createSimpleInput(D(d)); if (depth) i.setDistanceExtent(value(depth)); set(i); return holes.add(i) }
const beside = (hint, ...by) => (i) => i.setPositionByPlaneAndOffsets(top(), point(...hint, 1), ...by)
const at = (h) => { const o = h.sideFaces.item(0).geometry.origin; return [o.x, o.y] }
const V = () => body().volume
const says = (f) => { try { f(); return "nothing" } catch (e) { return `${e.code}: ${e.message.replace(/^Hole\d+: /, "")}` } }
"#;

fn script(text: &str) -> Json {
    built(&open(), &format!("{SHORT}\n{text}"))
}

fn near(got: &Json, want: &Json) -> bool {
    match (got, want) {
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b)),
        (Json::Number(a), Json::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 2e-8,
        _ => got == want,
    }
}

#[track_caller]
fn is(got: &Json, want: Json) {
    assert!(near(got, &want), "{got}\nis not\n{want}");
}

#[test]
fn a_hole_is_placed_by_edges_a_centre_a_corner_or_a_point() {
    let got = script(
        r#"
        const fresh = (pts, d, set) => { const s = block(pts), h = put(d, set), got = [at(h), V()]; h.deleteMe(); root.features.extrudeFeatures.item(0).deleteMe(); s.deleteMe(); return got }
        return [
          fresh(FLAT, 6, (i) => beside([1, 1], edgeAt(0, 2), D(12), edgeAt(2.5, 0), D(8))(i)),
          fresh(FLAT, 6, (i) => beside([4, 3], edgeAt(5, 2), D(12), edgeAt(2.5, 4), D(8))(i)),
          fresh(FLAT, 4, (i) => beside([0, 1], edgeAt(0, 2), D(12), edgeAt(2.5, 0), D(8))(i))[0],
          fresh(FLAT, 4, (i) => beside([1, 1.3], edgeAt(0, 2), D(12))(i))[0],
          fresh(FLAT, 4, (i) => beside([1, 1], edgeAt(0, 2), D(-1), edgeAt(2.5, 0), D(8))(i))[0],
          fresh(FLAT, 4, (i) => beside([1, 1], edgeAt(0, 2, 0), D(6), edgeAt(2.5, 0, 0), D(7))(i))[0],
          fresh(TRI, 4, (i) => beside([2.2, 1.2], edgeAt(1, 2), D(6))(i))[0],
          fresh(TRI, 4, (i) => beside([2.2, 1.2], edgeAt(1, 2), D(6), edgeAt(3.5, 2), D(5))(i))[0],
          fresh(FLAT, 6, (i) => i.setPositionOnEdge(top(), edgeAt(2.5, 0), F.HoleEdgePositions.EdgeMidPointPosition)),
          fresh(FLAT, 6, (i) => i.setPositionOnEdge(top(), edgeAt(2.5, 0), F.HoleEdgePositions.EdgeStartPointPosition)),
          fresh(FLAT, 6, (i) => i.setPositionOnEdge(top(), edgeAt(2.5, 0), F.HoleEdgePositions.EdgeEndPointPosition))[0],
          fresh(FLAT, 6, (i) => i.setPositionByPoint(top(), corner(5, 4))),
          fresh(FLAT, 6, (i) => i.setPositionByPoint(top(), point(2, 1.5, 3))),
        ]"#,
    );
    is(
        &got,
        json!([
            [[1.2, 0.8], 19.8416394],
            [[3.8, 3.2], 19.8416394],
            [1.2, 0.8],
            [1.2, 1.3],
            [-0.1, 0.8],
            [0.6, 0.7],
            [1.45665631, 1.57167184],
            [2.15249224, 2.96334369],
            [[2.5, 0], 19.9208197],
            [[0, 0], 19.96040985],
            [5, 0],
            [[5, 4], 19.96040985],
            [[2, 1.5], 19.8416394],
        ]),
    );
}

/// The edge of the plate goes through the tip, where two straight edges meet.
#[test]
fn a_hole_on_an_edge_halves_its_tip() {
    let got = script(
        r#"
        block(FLAT); put(6, (i) => i.setPositionOnEdge(top(), edgeAt(2.5, 0), 1)); const m = measure()[0]
        return [m.volume, m.area, m.edges, body().vertices.toArray().some((v) => v.geometry.distanceTo(point(2.5, 0, 0.31974181)) < 1e-8)]"#,
    );
    is(&got, json!([19.9208197, 58.14071868, { "Arc3D": 2, "Line3D": 17 }, true]));
}

/// Each keeps to what holds it, and a point to the middle of its face.
#[test]
fn a_hole_follows_its_face() {
    let got = script(
        r#"
        const follow = (pts, moves, set) => () => {
          const s = block(pts), h = put(2, set), out = [at(h)]
          for (const [from, to] of moves) { drag(s, from, to); out.push(at(h)) }
          h.deleteMe(); root.features.extrudeFeatures.item(0).deleteMe(); s.deleteMe()
          return out
        }
        const on = (x, y) => (i) => i.setPositionByPoint(top(), point(x, y, 1)), wider = [[5, 0], [7, 0]], taller = [[2, 4], [2, 6]]
        return [
          follow(TRI, [wider], on(2, 1)), follow(TRI, [taller], on(2, 1)), follow(TRI, [[[2, 4], [3, 4]]], on(2, 1)),
          follow([[0, 0], [5, 0], [5, 1.5], [2, 1.5], [2, 4], [0, 4]], [[[2, 4], [2.4, 4]], [[5, 0], [6, 0]]], on(1, 1)),
          follow([[1, 0], [5, 1], [4, 5], [0, 4]], [[[5, 1], [6, 1.25]]], on(2, 2)),
          follow(TRI, [wider, taller], (i) => beside([2, 1], edgeAt(1, 2), D(6))(i)),
          follow(TRI, [wider, taller], (i) => beside([2, 1], edgeAt(1, 2), D(6), edgeAt(2.5, 0), D(5))(i)),
          follow(FLAT, [[[5, 0], [6, 0]]], (i) => i.setPositionOnEdge(top(), edgeAt(5, 2), 1)),
        ].map((f) => f())"#,
    );
    is(
        &got,
        json!([
            [[2, 1], [3, 1]],
            [[2, 1], [2, 2]],
            [[2, 1], [2, 1]],
            [[1, 1], [1, 1], [1.5, 1]],
            [[2, 2], [2.5, 2]],
            [[1.33665631, 1.33167184], [1.53665631, 1.73167184], [1.46920998, 2.51026334]],
            [[0.92082039, 0.5], [0.92082039, 0.5], [0.7991222, 0.5]],
            [[5, 2], [5.5, 2]],
        ]),
    );
}

/// On a slope it goes in square to that, and when the slope tilts its point keeps its distance along it.
#[test]
fn a_hole_in_a_slope_tilts_with_it() {
    let got = script(
        r#"
        const s = sketch(XZ), P = [[0, 0], [4, 0], [4, 2], [0, 3]].map(([x, z]) => s.modelToSketchSpace(point(x, 0, z)))
        const L = [line(s, P[0], P[1])]; L.push(line(s, L[0].endSketchPoint, P[2]), line(s, s.sketchPoints.item(s.sketchPoints.count - 1), P[3])); line(s, L[2].endSketchPoint, L[0].startSketchPoint)
        extrude(prof(s), "30 mm")
        const slope = () => body().faces.toArray().find((f) => isPlane(f) && Math.abs(f.geometry.normal.x * f.geometry.normal.z) > 0.01)
        const axis = (h) => { const g = h.sideFaces.item(0).geometry; return [g.origin, g.axis] }
        // How far a point is from the axis.
        const off = (h, x, y, z) => { const [o, d] = axis(h), v = vector(x - o.x, y - o.y, z - o.z); return v.crossProduct(d).length }
        const y = Math.sign(slope().pointOnFace.y), h = put(4, (i) => i.setPositionByPoint(slope(), point(1, y, 2.75)))
        const edge = put(4, (i) => i.setPositionOnEdge(slope(), body().edges.toArray().find((e) => isLine(e) && e.pointOnEdge.distanceTo(point(0, 1.5 * y, 3)) < 1e-6), 1)).sideFaces.item(0).geometry.origin
        const before = off(h, 0.93936609, y, 2.50746437), q = s.sketchPoints.toArray().find((p) => p.worldGeometry.distanceTo(point(4, 0, 2)) < 1e-6)
        const to = s.modelToSketchSpace(point(4, 0, 1)); q.move(vector(to.x - q.geometry.x, to.y - q.geometry.y, 0))
        return [before, off(h, 0.96624216, y, 2.23737043), Math.abs(edge.y)]"#,
    );
    is(&got, json!([0, 0, 1.5]));
}

#[test]
fn a_hole_in_the_centre_of_a_round_edge_follows_it() {
    let got = script(
        r#"
        block(FLAT); const s = sketch(top()), c = s.modelToSketchSpace(point(1.5, 2, 1)); circle(s, c.x, c.y, 1); extrude(smallest(s), "10 mm", JOIN)
        const rims = body().edges.toArray().filter((e) => !isLine(e)).sort((a, b) => b.geometry.center.z - a.geometry.center.z)
        const low = put(2, (i) => i.setPositionAtCenter(top(), rims.at(-1)), "1 mm"), out = [at(low)]
        low.deleteMe(); const h = put(6, (i) => i.setPositionAtCenter(top(), edgeAt(0.5, 2, 2))); out.push(at(h), V()); s.sketchCurves.sketchCircles.item(0).centerSketchPoint.move(vector(-0.5, 0, 0)); out.push(at(h)[1], Math.abs(at(h)[0] - 1.5))
        return out"#,
    );
    is(&got, json!([[1.5, 2], [1.5, 2], 22.98323205, 2, 0.5]));
}

/// The cylinder ends at what it stops at, and the tip is behind that.
#[test]
fn a_hole_stops_at_a_plane_or_a_face() {
    let got = script(
        r#"
        const stops = (z, set = () => {}) => { const s = block(FLAT), level = layer(z).referencePlane, h = put(6, (i) => { i.setPositionByPoint(top(), point(2, 2, 1)); i.setOneSideToExtent(level, false); set(i) }, null), got = V(); h.deleteMe(); root.features.extrudeFeatures.item(0).deleteMe(); return got }
        const out = [stops(0.4), stops(0.4, (i) => { i.tipAngle = value("180 deg") })]
        for (const f of root.sketches.toArray()) f.deleteMe()
        block(FLAT)
        const h = put(6, (i) => { i.setPositionByPoint(top(), point(2, 2, 1)); i.setOneSideToExtent(flat(body(), "z", false), true) }, null), how = h.extentDefinition
        out.push(V(), how.objectType, how.toEntity.equals(flat(body(), "z", false)), h.sideFaces.count)
        root.features.extrudeFeatures.item(0).extentOne.distance.expression = "20 mm"; out.push(V())
        return out"#,
    );
    let drilled = std::f64::consts::PI * 0.09;
    is(
        &got,
        json!([
            19.81336506,
            19.830354,
            19.71725666,
            "adsk::fusion::OneSideToExtentDefinition",
            true,
            1,
            40.0 - 2.0 * drilled
        ]),
    );
}

/// A face that it stops at counts as a plane without an end, for the hole and for its copies.
#[test]
fn a_hole_stops_at_the_level_of_a_face_that_is_not_under_it() {
    let got = script(
        r#"
        const upto = (x, z, face, input = holes.createSimpleInput(D(6))) => { input.setPositionByPoint(flat(body(root.bRepBodies.count - 1), "z", true), point(x, 2, z)); input.setOneSideToExtent(face, false); return holes.add(input) }
        const last = () => body(root.bRepBodies.count - 1)
        box(0, 0, 5, 4, "20 mm"); box(0, 0, 2, 4, "5 mm", CUT); upto(2, 2, last().faces.toArray().find((f) => isPlane(f) && Math.abs(f.centroid.z - 0.5) < 1e-6))
        const out = [last().volume]
        box(10, 0, 15, 4, "10 mm"); const tapped = holes.createSimpleInput(D(5)); tapped.setToTappedHole(root.features.threadFeatures.createThreadInfo(true, "ISO Metric profile", "M6x1", "6H"))
        upto(12, 1, flat(last(), "z", false), tapped); out.push(last().volume)
        box(20, 0, 25, 4, "20 mm"); box(23, 0, 25, 4, "-5 mm", JOIN); const h = upto(21, 2, flat(last(), "z", false), holes.createSimpleInput(D(4)))
        const row = (what, axis, by) => { const rows = root.features.rectangularPatternFeatures; return rows.add(rows.createInput(collection([what]), axis, value("2"), D(by), F.PatternDistanceType.SpacingPatternDistanceType)) }
        const side = row(h, root.xConstructionAxis, 30); out.push(last().volume)
        return [...out, says(() => row(h, root.zConstructionAxis, -5)), says(() => row(side, root.zConstructionAxis, -5))]"#,
    );
    let refused = "Repeating a hole that stops at something else there";
    is(&json!([got[0], got[1], got[2]]), json!([35.56739052, 19.80089194, 43.43451332]));
    for said in [&got[3], &got[4]] {
        assert!(said.as_str().unwrap().contains(refused), "{said}");
    }
}

#[test]
fn a_placed_hole_has_a_head_and_bodies_of_its_own() {
    let got = script(
        r#"
        block(FLAT); const i = holes.createCounterboreInput(D(4), D(10), D(3)); i.setDistanceExtent(D(8)); i.setPositionByPoint(top(), corner(5, 4)); const h = holes.add(i), bored = V()
        h.deleteMe(); box(0, 0, 5, 4, "-10 mm"); const low = body(1), on = top()
        const only = put(6, (i) => { i.setPositionByPoint(on, point(2, 2, 1)); i.setAllExtent(0); i.participantBodies = [low] }, null)
        const out = [bored, V(), low.volume, only.participantBodies.count]
        only.deleteMe(); const both = put(6, (i) => { i.setPositionByPoint(on, point(2, 2, 1)); i.setOneSideToExtent(flat(low, "z", false), false) }, null)
        return [...out, V(), low.volume, both.participantBodies.count]"#,
    );
    is(&got, json!([19.92412873, 20, 19.71725666, 1, 19.71725666, 19.71725666, 2]));
}

/// The normal of a construction plane looks out of the body for it, and it can go the other way.
#[test]
fn a_hole_from_a_construction_plane_goes_up_and_down_with_it() {
    let got = script(
        r#"
        const make = root.constructionPlanes.createInput(); make.setByOffset(XY, value("10 mm")); const level = root.constructionPlanes.add(make)
        box(0, 0, 5, 4, "20 mm"); const h = put(4, (i) => i.setPositionByPoint(level, point(1, 1.5, 5))), up = put(4, (i) => { i.setPositionByPoint(XY, point(3, 1.5, 1)); i.isDefaultDirection = false })
        const reach = (h) => { const b = h.sideFaces.item(0).boundingBox; return [b.minPoint.z, b.maxPoint.z] }, out = [at(h), reach(h), reach(up), up.isDefaultDirection, h.position.z]
        level.definition.offset.expression = "15 mm"
        return [...out, at(h), reach(h)]"#,
    );
    is(&got, json!([[1, 1.5], [0.5, 1], [0, 0.5], false, 1, [1, 1.5], [1, 1.5]]));
}

/// It goes square onto the plane from where it was, and not from where it was first.
#[test]
fn a_hole_on_a_plane_that_tilts_goes_along() {
    let got = script(
        r#"
        const hinge = line(sketch(), point(0, 0, 0), point(0, 4, 0)), make = root.constructionPlanes.createInput(); make.setByAngle(hinge, value("0 deg"), XY); const on = root.constructionPlanes.add(make)
        box(0, 0, 5, 4, "20 mm"); box(0, 0, 5, 4, "-40 mm", JOIN); const h = put(3, (i) => { i.setPositionByPoint(on, point(2, 1, 0)); i.isDefaultDirection = false })
        return ["10 deg", "30 deg", "0 deg"].map((a) => { on.definition.angle.expression = a; return [h.position.x, h.position.y, h.position.z] })"#,
    );
    let [(s1, c1), (_, c2), (s3, c3)] = [10f64, 20.0, 30.0].map(|a| a.to_radians().sin_cos());
    let (one, two) = (2.0 * c1, 2.0 * c1 * c2);
    is(&got, json!([[one * c1, 1, -one * s1], [two * c3, 1, -two * s3], [two * c3, 1, 0]]));
}

#[test]
fn what_fusion_or_nobody_knows_a_place_for_is_refused() {
    let got = script(
        r#"
        block(FLAT); const e = (x, y, z) => edgeAt(x, y, z), try_ = (set, depth) => says(() => put(4, set, depth))
        const slant = (() => { const s = layer(0.4), i = root.constructionPlanes.createInput(); i.setByAngle(line(s, point(2, 0, 0), point(2, 4, 0)), value("15 deg"), XY); return root.constructionPlanes.add(i) })()
        const out = [
          try_(beside([1, 1], e(0, 2), D(12), e(5, 2), D(12))), try_(beside([1, 1], e(0, 0, 0.5), D(12))), try_((i) => i.setPositionAtCenter(top(), e(0, 2))),
          try_((i) => { i.setPositionByPoint(top(), point(2, 2, 1)); i.setOneSideToExtent(slant, false) }, null), try_((i) => { i.setPositionByPoint(top(), point(2, 2, 1)); i.setOneSideToExtent(top(), false) }, null),
          try_((i) => i.setPositionByPoint(top(), point(9, 9, 1))),
        ]
        box(10, 0, 15, 4, "10 mm"); fillet([body(1).edges.toArray().find(along("z"))], "10 mm")
        const arc = body(1).edges.toArray().find((e) => !isLine(e) && e.pointOnEdge.z > 0.9)
        out.push(try_(beside([1, 1], arc, D(12))), try_((i) => i.setPositionOnEdge(flat(body(1), "z", true), arc, 1)))
        return [out, design.timeline.toArray?.().length ?? 0, root.features.holeFeatures.count]"#,
    );
    let said = got[0].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect::<Vec<_>>();
    let begins = [
        "MODEL_ERROR: The two edges are parallel",
        "MODEL_ERROR: That edge is not parallel",
        "MODEL_ERROR: That edge is straight",
        "NEEDS_FUSION: A hole that stops at a plane or a face that slants",
        "MODEL_ERROR: What the hole is to stop at is not in front of it",
        "MODEL_ERROR: ",
        "MODEL_ERROR: That edge is not straight",
        "MODEL_ERROR: That edge is not straight",
    ];
    for (said, begins) in said.iter().zip(begins) {
        assert!(said.starts_with(begins), "{said:?} is not {begins:?}");
    }
    assert_eq!((said.len(), &got[2]), (begins.len(), &json!(0)));
}
