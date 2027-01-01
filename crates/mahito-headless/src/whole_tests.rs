//! Bodies that are moved, copied, removed, split, scaled and deleted. Fusion 2707.1.38 measured the numbers.

use serde_json::{Value as Json, json};

use crate::tests::{built, open};

const SHORT: &str = r#"
const T = root.features, mm = (x) => value(`${x} mm`), M = C.Matrix3D
const brick = (x0, y0, z0, x1, y1, z1) => { const s = layer(z0); rect(s, x0, y0, x1, y1); return extrude(prof(s), `${(z1 - z0) * 10} mm`).bodies.item(0) }
const move = (bodies, set) => { const i = T.moveFeatures.createInput2(collection(bodies)); set(i); return T.moveFeatures.add(i) }
const copy = (...bodies) => T.copyPasteBodies.add(collection(bodies))
const split = (bodies, tool) => T.splitBodyFeatures.add(T.splitBodyFeatures.createInput(bodies, tool, true))
const divide = (faces, tool) => T.splitFaceFeatures.add(T.splitFaceFeatures.createInput(collection(faces), tool, true))
const scale = (bodies, at, k) => T.scaleFeatures.add(T.scaleFeatures.createInput(collection(bodies), at, value(k)))
const offset = (plane, x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(plane, mm(x * 10)); return root.constructionPlanes.add(i) }
const corner = (b, ...at) => b.vertices.toArray().find((v) => v.geometry.distanceTo(point(...at)) < 1e-6)
const mid = (b) => { const c = b.physicalProperties.centerOfMass; return [c.x, c.y, c.z] }
const turned = (deg, at = [0, 0, 0]) => { const m = M.create(); m.setToRotation(deg * Math.PI / 180, vector(0, 0, 1), point(...at)); return m }
const shifted = (x, y, z) => { const m = M.create(); m.translation = vector(x, y, z); return m }
const all = () => root.bRepBodies.toArray().map((b) => [b.name, b.volume])
const clear = () => { const t = design.timeline; for (let i = t.count - 1; i >= 0; i--) t.item(i).entity.deleteMe(); return [] }
const drill = (x, y, r, z = 5) => { const s = layer(z); circle(s, x, y, r); const i = T.extrudeFeatures.createInput(prof(s), CUT); i.setAllExtent(F.ExtentDirections.NegativeExtentDirection); return T.extrudeFeatures.add(i) }
const areas = (b) => b.faces.toArray().map((f) => f.area).sort((p, q) => p - q)
const says = (f) => { try { f(); return "nothing" } catch (e) { return `${e.code}: ${e.message.replace(/^[A-Za-z]+\d+: /, "")}` } }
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
fn a_body_moves_in_every_way_there_is() {
    let got = script(
        r#"
        const s = sketch(), l = line(s, point(0, 0, 0), point(3, 4, 0)), at = layer(0).sketchPoints.add(point(3, 2, 0)), out = []
        const ways = [
          (i) => i.defineAsFreeMove(turned(30, [1, 0, 0])),
          (i) => i.defineAsTranslateXYZ(mm(5), mm(-3), mm(12.5), true),
          (i) => i.defineAsTranslateAlongEntity(l, mm(5)),
          (i) => i.defineAsRotate(root.zConstructionAxis, value("25 deg")),
          (i, b) => i.defineAsPointToPoint(corner(b, 2, 1, 1), at),
          (i, b) => i.defineAsPointToPosition(corner(b, 2, 1, 1), mm(30), mm(0), mm(0), true),
        ]
        for (const way of ways) { const b = brick(0, 0, 0, 2, 1, 1), f = move([b], (i) => way(i, b)); out.push([...mid(b), b.volume, b.edges.count]); f.deleteMe(); b.deleteMe() }
        return [out, all()]"#,
    );
    is(
        &got,
        json!([
            [
                [0.75, 0.4330127, 0.5, 2, 12],
                [1.5, 0.2, 1.75, 2, 12],
                [1.3, 0.9, 0.5, 2, 12],
                [0.69499866, 0.87577216, 0.5, 2, 12],
                [2, 1.5, -0.5, 2, 12],
                [2, -0.5, -0.5, 2, 12],
            ],
            []
        ]),
    );
}

#[test]
fn what_is_done_to_bodies_follows_and_is_followed() {
    let got = script(
        r#"
        const out = [], b = brick(0, 0, 0, 2, 1, 1), made = T.extrudeFeatures.item(0), here = () => out.push([b.volume, ...mid(b), b.faces.count])
        const f = move([b], (i) => i.defineAsTranslateXYZ(mm(50), mm(0), mm(0), true)), cut = drill(5.5, 0.5, 0.2, 1); here()
        made.extentOne.distance.expression = "20 mm"; here()
        f.definition.xDistance.expression = "52 mm"; here(); f.deleteMe(); out.push([b.volume, cut.healthState])
        clear(); const one = brick(0, 0, 0, 1, 1, 1), two = brick(3, 0, 0, 4, 1, 1); move([two, one], (i) => i.defineAsRotate(root.zConstructionAxis, value("90 deg"))); out.push(mid(one), mid(two))
        clear(); const c = brick(0, 0, 0, 2, 1, 1); const g = move([c], (i) => i.defineAsPointToPosition(corner(c, 2, 1, 1), mm(30), mm(10), mm(10), true)); T.extrudeFeatures.item(0).extentOne.distance.expression = "30 mm"; out.push(mid(c))
        out.push([g.name, g.definition.zDistance.expression, g.bodies.item(0).name])
        return out"#,
    );
    is(
        &got,
        json!([
            [1.87433629, 6.03352219, 0.5, 0.5, 7],
            [3.87433629, 6.01621745, 0.5, 1.01621745, 8],
            [3.87433629, 6.22270443, 0.5, 1.01621745, 8],
            [4, 2],
            [-0.5, 0.5, 0.5],
            [-0.5, 3.5, 0.5],
            [2, 0.5, -0.5],
            ["Move3", "10 mm", "Body4"],
        ]),
    );
}

#[test]
fn a_split_leaves_what_is_behind_the_tool_the_body_it_was() {
    let got = script(
        r#"
        const out = [], bar = (name) => { clear(); const b = brick(0, 0, 0, 5, 1, 1); b.name = name; return b }
        const by = (tool, name = "bar") => { const b = bar(name); split(b, tool()); out.push(all()) }
        by(() => offset(YZ, 3)); by(() => flat(brick(3, 2, 0, 4, 3, 1), "x", false))
        by(() => line(sketch(), point(3, 0, 0), point(3, 1, 0))); by(() => line(sketch(), point(3, 1, 0), point(3, 0, 0)))
        clear(); const plate = brick(0, 0, 0, 4, 4, 1), s = sketch(); plate.name = "plate"; split(plate, circle(s, 1, 1, 0.5)); out.push(all())
        // All the kept pieces come first, and a body that is missed stays as it is.
        bar("one"); const two = brick(0, 2, 0, 4, 3, 1), three = brick(0, 4, 0, 1, 5, 1); two.name = "two"; three.name = "three"; split([three, two, body(0)], offset(YZ, 3)); out.push(all())
        bar("bar"); out.push(says(() => split(body(), offset(YZ, 9))), root.features.splitBodyFeatures.count)
        return out"#,
    );
    is(
        &got,
        json!([
            [["bar", 3], ["bar (1)", 2]],
            [["bar", 2], ["Body4", 1], ["bar (1)", 3]],
            [["bar", 3], ["bar (1)", 2]],
            [["bar", 2], ["bar (1)", 3]],
            [["plate", std::f64::consts::FRAC_PI_4], ["plate (1)", 15.21460184]],
            [["one", 3], ["two", 3], ["three", 1], ["one (1)", 2], ["two (1)", 1]],
            "MODEL_ERROR: What is to split those bodies goes through none of them.",
            0
        ]),
    );
}

#[test]
fn the_pieces_of_a_split_stay_who_they_are() {
    let got = script(
        r#"
        const out = [], b = brick(0, 0, 0, 5, 1, 1), plane = offset(YZ, 3), f = split(b, plane), lid = body(1), here = () => out.push(all(), f.healthState)
        lid.name = "lid"; const cut = drill(4.5, 0.5, 0.2); here()
        for (const at of ["10 mm", "60 mm", "30 mm"]) { plane.definition.offset.expression = at; here() }
        out.push(cut.healthState); return out"#,
    );
    is(
        &got,
        json!([
            [["Body1", 3], ["lid", 1.87433629]],
            0,
            [["Body1", 1], ["lid", 3.87433629]],
            0,
            [["Body1", 4.87433629]],
            2,
            [["Body1", 3], ["lid", 1.87433629]],
            0,
            0
        ]),
    );
}

#[test]
fn copies_are_named_and_removed_bodies_are_gone() {
    let got = script(
        r#"
        const out = [], plate = brick(0, 0, 0, 2, 1, 1), other = brick(3, 0, 0, 4, 1, 1); plate.name = "plate"
        const f = copy(other, plate); out.push(f.name, all(), f.sourceBody.length); const g = copy(body(3)); out.push(body(4).name); g.deleteMe()
        drill(1, 0.5, 0.2, 1); out.push(all()); T.extrudeFeatures.item(0).extentOne.distance.expression = "20 mm"; out.push(all())
        clear(); const a = brick(0, 0, 0, 2, 1, 1); a.name = "a"; const b = brick(3, 0, 0, 4, 1, 1), r = T.removeFeatures.add(a); out.push(r.name, all().length, r.bodies.count)
        const c = brick(0, 0, 0, 4, 1, 0.5); T.combineFeatures; r.isSuppressed = true; out.push(all().map((x) => x[1])); r.deleteMe(); out.push(all().length); return out"#,
    );
    is(
        &got,
        json!([
            "CopyPasteBodies1",
            [["plate", 2], ["Body2", 1], ["Body3", 1], ["plate (1)", 2]],
            2,
            "plate (1) (1)",
            [["plate", 1.87433629], ["Body2", 1], ["Body3", 1], ["plate (1)", 1.87433629]],
            [["plate", 3.87433629], ["Body2", 1], ["Body3", 1], ["plate (1)", 3.87433629]],
            "RemoveBody-a",
            1,
            0,
            [2, 1, 2],
            3
        ]),
    );
}

#[test]
fn faces_are_divided_and_stay_apart() {
    let got = script(
        r#"
        const out = [], slab = () => { clear(); return brick(0, 0, 0, 5, 2, 1) }, here = (b) => out.push([b.faces.count, b.edges.count, b.volume, ...areas(b)])
        let b = slab(); divide([flat(b, "z", true)], offset(YZ, 3)); here(b); drill(3, 1, 0.2); here(b)
        b = slab(); divide([flat(b, "z", true)], offset(YZ, 3)); { const s = sketch(); rect(s, 2, 0, 4, 1); extrude(prof(s), "-10 mm", JOIN) } here(b)
        b = slab(); divide(b.faces.toArray(), offset(YZ, 3)); here(b)
        b = slab(); divide([flat(b, "z", true)], circle(layer(1), 2, 1, 0.5)); here(b)
        clear(); b = rod(0, 0, 1, "30 mm").bodies.item(0); divide([b.faces.toArray().find((f) => !isPlane(f))], offset(XY, 1)); here(b)
        clear(); b = rod(0, 0, 1, "30 mm").bodies.item(0); divide([b.faces.toArray().find((f) => !isPlane(f))], offset(YZ, 0.5)); here(b)
        b = slab(); out.push(says(() => divide([flat(b, "z", true)], offset(YZ, 9)))); return out"#,
    );
    let (pi, tau) = (std::f64::consts::PI, std::f64::consts::TAU);
    is(
        &got,
        json!([
            [7, 15, 10, 2, 2, 4, 5, 5, 6, 10],
            [8, 19, 9.87433629, 1.25663706, 2, 2, 3.93716815, 5, 5, 5.93716815, 9.87433629],
            [11, 27, 12, 1, 1, 2, 2, 2, 2, 4, 5, 6, 7, 8],
            [10, 20, 10, 2, 2, 2, 2, 3, 3, 4, 4, 6, 6],
            [7, 13, 10, pi / 4.0, 2, 2, 5, 5, 9.21460184, 10],
            [4, 3, 9.42477796, pi, pi, tau, 2.0 * tau],
            [4, 8, 9.42477796, pi, pi, tau, 2.0 * tau],
            "MODEL_ERROR: What is to divide those faces goes through none of them.",
        ]),
    );
}

/// The line on each face goes on in that on the next, also where the sides run up.
#[test]
fn lines_that_divide_faces_run_as_in_fusion() {
    let got = script(
        r#"
        const b = brick(0, 0, 0, 5, 2, 1), at = (v) => [v.geometry.x, v.geometry.y, v.geometry.z]; divide(b.faces.toArray(), offset(YZ, 3))
        return b.edges.toArray().map((e) => [at(e.startVertex), at(e.endVertex)]).filter(([p, q]) => p[0] === 3 && q[0] === 3).sort()"#,
    );
    is(&got, json!([[[3, 0, 0], [3, 2, 0]], [[3, 0, 1], [3, 0, 0]], [[3, 2, 0], [3, 2, 1]], [[3, 2, 1], [3, 0, 1]],]));
}

/// The circle of a drilled hole begins on its own side, and has a corner there once its face is divided.
#[test]
fn a_hole_keeps_where_it_begins_in_a_divided_face() {
    let got = script(
        r#"
        const r = (x) => Math.round(x * 1e6) / 1e6 + 0, at = (v) => [r(v.geometry.x), r(v.geometry.y), r(v.geometry.z)].join()
        const made = (way, far, on, tool) => { clear(); const b = brick(0, 0, 0, 4, 4, 4), face = flat(b, way, far), i = T.holeFeatures.createSimpleInput(mm(10)); i.setPositionByPoint(face, point(...on)); i.setDistanceExtent(mm(5)); T.holeFeatures.add(i)
          divide([flat(b, way, far)], tool()); return [b.edges.count, b.vertices.toArray().map(at).filter((v) => v.split(",").some((x) => x === "1.5" || x === "2.5"))] }
        return [made("x", false, [0, 2, 2], () => offset(XZ, 2.2)), made("x", true, [4, 2, 2], () => offset(XZ, 2.2)), made("y", false, [2, 0, 2], () => offset(XY, 2.2)),
          made("y", true, [2, 4, 2], () => offset(XY, 2.2)), made("z", false, [2, 2, 0], () => offset(YZ, 2.2)), made("z", true, [2, 2, 4], () => offset(YZ, 2.2))]"#,
    );
    let begins = ["0,1.5,2", "4,2.5,2", "2,0,1.5", "2,4,2.5", "1.5,2,0", "2.5,2,4"];
    for (made, begins) in got.as_array().unwrap().iter().zip(begins) {
        let corners = made[1].as_array().unwrap();
        assert!(corners.contains(&json!(begins)), "{begins} is not in {corners:?}");
    }
}

/// A body is repeated where it is, and the features that made it as if it had never been moved, split or scaled.
#[test]
fn what_is_repeated_of_a_body_that_moved() {
    let got = script(
        r#"
        const rows = T.rectangularPatternFeatures, out = [], last = () => root.bRepBodies.item(root.bRepBodies.count - 1), maker = () => T.extrudeFeatures.item(T.extrudeFeatures.count - 1)
        const row = (...what) => { const f = rows.add(rows.createInput(collection(what), root.yConstructionAxis, value("2"), mm(30), F.PatternDistanceType.SpacingPatternDistanceType)); out.push([last().volume, ...mid(last())]); f.deleteMe() }
        const right = (b) => move([b], (i) => i.defineAsTranslateXYZ(mm(10), mm(0), mm(0), true)), no = (...what) => out.push(says(() => row(...what)).split("R-Pattern")[1].slice(3, 20))
        let b = brick(70, 20, 0, 72, 21, 1), e = maker(), c = drill(70.5, 20.5, 0.2); const moved = right(b); row(b); row(e, c); no(c); no(moved)
        clear(); b = brick(70, 30, 0, 72, 31, 1); e = maker(); c = fillet([b.edges.toArray().find((x) => mid2(x).join() === "70,31,0.5")], "2 mm"); right(b); row(e, c)
        clear(); b = brick(70, 0, 0, 71, 1, 1); e = maker(); scale([b], root.originConstructionPoint, "1.1"); row(e)
        clear(); b = brick(70, 10, 0, 72, 11, 1); e = maker(); split(b, offset(YZ, 70.5)); row(e)
        clear(); b = brick(0, 0, 0, 2, 1, 1); e = maker(); right(b); c = drill(1.5, 0.5, 0.2); no(e, c); return out"#
            .replace("mid2(x)", "[x.pointOnEdge.x, x.pointOnEdge.y, x.pointOnEdge.z]")
            .as_str(),
    );
    let told = got.as_array().unwrap();
    let near = |i: usize, want: [f64; 4]| {
        let is = |(k, want): (usize, &f64)| (told[i][k].as_f64().unwrap() - want).abs() < 1e-6;
        assert!(want.iter().enumerate().all(is), "{i}: {} is not {want:?}", told[i]);
    };
    near(0, [1.874336, 72.033522, 23.5, 0.5]);
    near(1, [1.874336, 71.033522, 23.5, 0.5]);
    near(4, [1.991416, 71.004118, 33.498037, 0.5]);
    near(5, [1.0, 70.5, 3.5, 0.5]);
    near(6, [2.0, 71.0, 13.5, 0.5]);
    assert_eq!([&told[2], &told[3], &told[7]], ["What Fusion repea", "Repeating 'Move1'", "What Fusion repea"]);
}

/// Sides of an ellipse or a spline go along in whatever is done to their body, but are not divided themselves.
#[test]
fn bodies_with_curved_sides_are_moved_scaled_and_split() {
    let got = script(
        r#"
        const out = [], flats = (b) => b.faces.toArray().filter(isPlane).map((f) => f.area).sort((p, q) => p - q), sides = (b) => b.faces.toArray().filter((f) => !isPlane(f))
        const oval = () => { clear(); const s = sketch(); s.sketchCurves.sketchEllipses.add(point(0, 0, 0), point(3, 0, 0), point(0, 2, 0)); return extrude(prof(s), "10 mm").bodies.item(0) }
        const arch = () => { clear(); const s = sketch(), c = s.sketchCurves.sketchFittedSplines.add(collection([point(-2, 0, 0), point(0, 3, 0), point(2, 0, 0)])); line(s, c.startSketchPoint, c.endSketchPoint); return extrude(prof(s), "10 mm").bodies.item(0) }
        for (const make of [oval, arch]) {
          let b = make(); const was = b.volume, kind = sides(b)[0].geometry.objectType
          move([b], (i) => i.defineAsFreeMove(turned(30, [1, 0, 0]))); scale([copy(b).bodies.item(0)], root.originConstructionPoint, "1.5"); out.push(b.volume / was, body(1).volume / was, sides(body(1))[0].geometry.objectType === kind)
          b = make(); split(b, YZ); out.push(body(0).volume / was, body(1).volume / was)
          b = make(); out.push(says(() => divide(sides(b), YZ)).split(" is not")[0])
        }
        const b = arch(), whole = flats(b).at(-1); divide([flat(b, "z", true)], YZ); out.push(flats(b).slice(0, 2).map((a) => a / whole), b.faces.count, b.edges.count)
        const o = oval(); out.push(says(() => divide([flat(o, "z", true)], YZ)).split(",")[0]); return out"#,
    );
    let curved = "NEEDS_FUSION: Dividing a free-form or an elliptical face";
    let one = json!([1, 3.375, true, 0.5, 0.5, curved, 1, 3.375, true, 0.5, 0.5, curved, [0.5, 0.5], 5, 9]);
    let mut all = one.as_array().unwrap().clone();
    all.push("NEEDS_FUSION: Dividing a face with a round edge".into());
    is(&got, Json::Array(all));
}

#[test]
fn a_scale_is_the_same_in_every_direction() {
    let got = script(
        r#"
        const out = [], holed = () => { clear(); const b = brick(1, 1, 0, 4, 3, 1); drill(2, 2, 0.5); return b }, here = () => out.push(root.bRepBodies.toArray().map((b) => b.volume))
        scale([holed()], root.originConstructionPoint, "1.5"); here(); out.push(mid(body()))
        let b = holed(); scale([b], corner(b, 4, 3, 1), "0.7"); here()
        b = holed(); const f = scale([b, brick(6, 0, 0, 7, 1, 1)], root.originConstructionPoint, "4/3"); out.push(f.scaleFactor.expression)
        f.scaleFactor.expression = "2"; here(); f.scaleFactor.expression = "4/3"; out.push(body(1).volume)
        design.userParameters.add("k", value("2"), "", ""); b = brick(0, 0, 0, 1, 1, 1)
        for (const k of ["k", "0", "-1", "2 mm"]) out.push(says(() => scale([b], root.originConstructionPoint, k)).split(":")[0])
        return out"#,
    );
    is(
        &got,
        json!([
            [17.5992812],
            [3.86296138, 3, 0.75],
            [1.78860843],
            "1.33333",
            [41.71681469, 8],
            64.0 / 27.0,
            "TYPE_ERROR",
            "TYPE_ERROR",
            "TYPE_ERROR",
            "BAD_EXPRESSION"
        ]),
    );
}

#[test]
fn a_move_in_a_part_that_stands_elsewhere() {
    let got = script(
        r#"
        const m = turned(90); m.translation = vector(10, 0, 0); const o = root.occurrences.addNewComponent(m), c = o.component, s = c.sketches.add(c.xYConstructionPlane)
        rect(s, 0, 0, 2, 1); const e = c.features.extrudeFeatures.addSimple(prof(s), mm(10), NEW), b = c.bRepBodies.item(0), out = []
        const by = (set) => { const moves = c.features.moveFeatures, i = moves.createInput2(collection([b])); set(i); const f = moves.add(i); out.push([...mid(b), f.parentComponent.name === c.name]); f.deleteMe() }
        by((i) => i.defineAsFreeMove(shifted(1, 0, 0))); by((i) => i.defineAsTranslateXYZ(mm(10), mm(0), mm(0), false))
        out.push(says(() => by((i) => i.defineAsTranslateXYZ(mm(10), mm(0), mm(0), true)))); return out"#,
    );
    is(
        &got,
        json!([
            [1, -0.5, 0.5, true],
            [2, 0.5, 0.5, true],
            "NEEDS_FUSION: A move along the axes of the root in a component that stands elsewhere is not something Mahito's own kernel can do."
        ]),
    );
}

#[test]
fn deleting_a_body_deletes_what_made_it() {
    let got = script(
        r#"
        const out = [], names = () => { const t = design.timeline; return Array.from({ length: t.count }, (_, i) => t.item(i).entity.name) }
        const a = brick(0, 0, 0, 2, 1, 1), z = brick(5, 0, 0, 6, 1, 1); drill(1, 0.5, 0.2); a.deleteMe(); out.push(names().filter((n) => n.startsWith("Extrude")), all())
        clear(); const b = brick(0, 0, 0, 5, 1, 1); split(b, offset(YZ, 3)); body(1).deleteMe(); out.push(all(), T.splitBodyFeatures.count)
        clear(); copy(brick(0, 0, 0, 1, 1, 1)); body(1).deleteMe(); out.push(all().length, T.copyPasteBodies.count)
        clear(); const s = sketch(); circle(s, 0, 0, 1); circle(s, 5, 0, 1); extrude(collection([prof(s), prof(s, 1)]), "10 mm"); body(1).deleteMe(); out.push(all(), root.sketches.count)
        clear(); const one = brick(0, 0, 0, 2, 1, 1); brick(5, 0, 0, 6, 1, 1); const d = drill(1, 0.5, 0.2); extrude((() => { const s = sketch(); rect(s, 0.2, 0.1, 5.5, 0.2); return prof(s) })(), "10 mm", CUT)
        one.deleteMe(); out.push(all().map((b) => b[1]), root.sketches.count); clear(); const old = brick(0, 0, 0, 1, 1, 1); copy(old)
        out.push(says(() => old.deleteMe()), all().length); return out"#,
    );
    is(
        &got,
        json!([
            ["Extrude2"],
            [["Body2", 1]],
            [["Body3", 5]],
            0,
            1,
            0,
            [],
            1,
            [1],
            4,
            "NEEDS_FUSION: Deleting a body that other features are built on as well is not something Mahito's own kernel can do.",
            2
        ]),
    );
}

#[test]
fn what_nobody_measured_is_left_to_fusion() {
    let got = script(
        r#"
        const out = [], no = (f) => out.push(says(f).split(" is not something")[0]), b = brick(0, 0, 0, 4, 4, 1), e = T.extrudeFeatures.item(0)
        no(() => move([flat(b, "z", true)], () => {})); no(() => move([b], () => {})); no(() => move([b], (i) => i.defineAsFreeMove(M.create())))
        no(() => split(b, turning(sketch(), point(0, 0, 0), point(2, 0, 0), 1))); no(() => split(b, b))
        no(() => T.splitBodyFeatures.createInput(b, line(sketch(), point(1, 1, 0), point(1, 2, 0)), false))
        // Two legs on one side.
        const table = sketch(); rect(table, 1, -1, 3, 3); extrude(prof(table), "10 mm", CUT); no(() => split(b, offset(XZ, 2)))
        // Through the rim of a hole with a head, of which Fusion alone knows where it begins.
        const far = brick(20, 0, 0, 24, 4, 1), hole = T.holeFeatures.createCounterboreInput(mm(5), mm(9), mm(2)); hole.setPositionByPoint(flat(far, "z", true), point(22, 2, 1)); hole.setDistanceExtent(mm(5)); T.holeFeatures.add(hole)
        no(() => divide([flat(far, "z", true)], offset(YZ, 22))); far.deleteMe()
        // A block that is joined to both parts of a side.
        clear(); divide(brick(0, 0, 0, 5, 2, 1).faces.toArray(), offset(YZ, 3)); no(() => { const s = sketch(); rect(s, 2, 0, 4, 1); extrude(prof(s), "-10 mm", JOIN) })
        return [out, all().length]"#,
    );
    is(
        &got,
        json!([
            [
                "NEEDS_FUSION: Moving or scaling the faces of a body",
                "MODEL_ERROR: The MoveFeatureInput has no definition yet.",
                "MODEL_ERROR: That matrix moves nothing.",
                "NEEDS_FUSION: Splitting along a curve other than a line or a circle",
                "NEEDS_FUSION: Splitting by a body",
                "NEEDS_FUSION: A split by a tool that is not extended",
                "NEEDS_FUSION: A split that leaves several pieces on one side",
                "NEEDS_FUSION: Dividing a face with a round edge, of which nobody knows where it begins,",
                "NEEDS_FUSION: Joining something that goes on in both parts of a divided face"
            ],
            1
        ]),
    );
}
