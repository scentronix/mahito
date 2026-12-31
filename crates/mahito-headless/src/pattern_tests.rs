//! Where patterns put their copies, as measured in Fusion 2707.1.38.

use mahito_model::doc::{AxisRef, Extent, Rectangular, Row, Way, What};
use mahito_model::{Document, Model};
use serde_json::{Value as Json, json};

use super::*;
use crate::tests::{as_in_0_1_4, built, open};

/// Builders for these tests, after those of the parity cases.
const ROWS: &str = r#"
    const SPACING = F.PatternDistanceType.SpacingPatternDistanceType
    const r3 = (v) => Math.round(v * 1e3) / 1e3 + 0
    const at = (b) => { const c = b.physicalProperties.centerOfMass; return [c.x, c.y, c.z].map(r3) }
    const row = (what, along, count, distance, set = () => {}) => {
        const all = root.features.rectangularPatternFeatures
        const input = all.createInput(collection(what), along, value(count), value(distance), SPACING); set(input)
        return all.add(input)
    }
    const second = (axis, count = "1", distance = "0 mm") => (input) => input.setDirectionTwo(axis, value(count), value(distance))
    // The way a row goes, by a small ball of its own.
    const way = (along, set) => {
        const mark = box(100, 100, 100.2, 100.2, "2 mm"), from = at(mark.bodies.item(0)), n = root.bRepBodies.count
        const made = row([mark.bodies.item(0)], along, "2", "10 mm", set)
        const ways = root.bRepBodies.toArray().slice(n).map((b) => at(b).map((v, i) => r3(v - from[i])))
        made.deleteMe(); mark.deleteMe(); return ways
    }
    const edge = (b, x, y, z) => b.edges.toArray().find((e) => e.pointOnEdge.distanceTo(point(x, y, z)) < 1e-6)
"#;

fn told(host: &Arc<Headless>, script: &str) -> Json {
    built(host, &format!("{ROWS}{script}"))
}

const SQUARE: &str = "[[1.433, 0.443], [-0.443, 1.433], [-1.433, -0.443], [0.443, -1.433]]";
const HEXAGON: &str =
    "[[1.1, -1.019], [-0.333, -1.463], [-1.433, -0.443], [-1.1, 1.019], [0.333, 1.463], [1.433, 0.443]]";

/// The way a row goes along each edge of three boxes, by the middle of the edge: one that goes up from the sketch, one
/// that goes down, and one on the XZ plane.
#[test]
fn a_row_goes_along_an_edge_as_in_fusion() {
    let up = json!([
        [[21.5, 2, 0], [-1, 0, 0]],
        [[20, 2, 0.5], [0, 0, -1]],
        [[21.5, 2, 1], [1, 0, 0]],
        [[23, 2, 0.5], [0, 0, 1]],
        [[23, 1, 0], [0, 1, 0]],
        [[23, 1, 1], [0, -1, 0]],
        [[23, 0, 0.5], [0, 0, 1]],
        [[21.5, 0, 0], [1, 0, 0]],
        [[21.5, 0, 1], [-1, 0, 0]],
        [[20, 0, 0.5], [0, 0, 1]],
        [[20, 1, 0], [0, -1, 0]],
        [[20, 1, 1], [0, 1, 0]]
    ]);
    let down = json!([
        [[31.5, 0, 0], [1, 0, 0]],
        [[30, 0, -0.5], [0, 0, 1]],
        [[31.5, 0, -1], [1, 0, 0]],
        [[33, 0, -0.5], [0, 0, -1]],
        [[33, 1, 0], [0, 1, 0]],
        [[33, 1, -1], [0, 1, 0]],
        [[33, 2, -0.5], [0, 0, -1]],
        [[31.5, 2, 0], [-1, 0, 0]],
        [[31.5, 2, -1], [-1, 0, 0]],
        [[30, 2, -0.5], [0, 0, -1]],
        [[30, 1, 0], [0, -1, 0]],
        [[30, 1, -1], [0, -1, 0]]
    ]);
    let upright = json!([
        [[41.5, 0, -2], [-1, 0, 0]],
        [[40, 0.5, -2], [0, -1, 0]],
        [[41.5, 1, -2], [1, 0, 0]],
        [[43, 0.5, -2], [0, 1, 0]],
        [[43, 0, -1], [0, 0, -1]],
        [[43, 1, -1], [0, 0, 1]],
        [[43, 0.5, 0], [0, 1, 0]],
        [[41.5, 0, 0], [1, 0, 0]],
        [[41.5, 1, 0], [-1, 0, 0]],
        [[40, 0.5, 0], [0, 1, 0]],
        [[40, 0, -1], [0, 0, 1]],
        [[40, 1, -1], [0, 0, -1]]
    ]);
    for (made, wanted) in [
        ("box(20, 0, 23, 2, '10 mm')", up),
        ("box(30, 0, 33, 2, '-10 mm')", down),
        ("(() => { const s = sketch(XZ); rect(s, 40, 0, 43, 2); return extrude(prof(s), '10 mm') })()", upright),
    ] {
        let said = told(
            &open(),
            &format!("const b = {made}.bodies.item(0); return {wanted}.map(([p]) => [p, way(edge(b, ...p))[0]])"),
        );
        assert_eq!(said, wanted, "{made}");
    }
}

/// The edges a row goes along of bodies that more was done to, each from where it begins on its first coedge in Fusion
/// to where it ends there. Along the other straight ones it is refused.
#[test]
fn an_edge_keeps_its_way_when_its_body_changes() {
    let plate = "const b = box(0, 0, 4, 3, '10 mm').bodies.item(0);";
    let below = "const b = box(0, 0, 4, 3, '-10 mm').bodies.item(0);";
    let high = "const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value('10 mm')); \
                const s = sketch(root.constructionPlanes.add(i)); rect(s, 0, 0, 2, 3); extrude(prof(s), '10 mm', JOIN)";
    let mixed = "const s = sketch(); line(s, point(0, 0, 0), point(3, 0, 0)); line(s, point(3, 2, 0), point(3, 0, 0)); \
                 line(s, point(3, 2, 0), point(0, 0, 0)); extrude(prof(s), '10 mm')";
    let arc = "const s = sketch(), a = [point(3, 0, 0), point(3, 2, 0), point(0, 2, 0), point(0, 0, 0)]; \
               s.sketchCurves.sketchArcs.addByCenterStartSweep(point(3, 1, 0), a[0], Math.PI); \
               line(s, a[1], a[2]); line(s, a[2], a[3]); line(s, a[3], a[0]); extrude(prof(s), '10 mm')";
    let two =
        "const s = sketch(); rect(s, 0, 0, 1, 2); rect(s, 3, 0, 5, 2); extrude(all(s.profiles.toArray()), '10 mm')";
    for (script, wanted) in [
        (
            format!("{plate} round(edge(b, 4, 3, 0.5))"),
            "0,0,0>0,0,1 0,3,0>0,0,0 0,0,0>4,0,0 0,0,1>0,3,1 4,0,1>0,0,1 0,3,1>0,3,0 4,0,0>4,0,1",
        ),
        (
            format!("{below} round(edge(b, 2, 3, 0))"),
            "0,0,-1>0,0,0 0,3,-1>0,0,-1 0,0,-1>4,0,-1 0,0,0>4,0,0 4,3,-1>0,3,-1 4,0,0>4,0,-1 4,0,-1>4,3,-1",
        ),
        (
            format!("{plate} bevel(edge(b, 2, 3, 1))"),
            "0,0,0>0,0,1 0,3,0>0,0,0 0,0,0>4,0,0 4,0,1>0,0,1 4,3,0>0,3,0 4,0,0>4,0,1 4,0,0>4,3,0",
        ),
        (
            format!("{plate} {high}"),
            "0,3,0>0,0,0 0,0,0>4,0,0 4,3,0>0,3,0 4,0,0>4,0,1 4,0,0>4,3,0 4,3,1>4,0,1 4,3,0>4,3,1",
        ),
        (
            format!("{plate} box(4, 1, 6, 2, '10 mm', JOIN)"),
            "0,0,0>0,0,1 0,3,0>0,0,0 0,0,0>4,0,0 0,0,1>0,3,1 4,0,1>0,0,1 0,3,1>0,3,0 4,3,0>0,3,0 0,3,1>4,3,1 \
             4,0,0>4,0,1 4,3,0>4,3,1",
        ),
        (
            format!("{plate} box(3, 2, 5, 5, '10 mm', CUT)"),
            "0,0,0>0,0,1 0,3,0>0,0,0 0,0,0>4,0,0 0,0,1>0,3,1 4,0,1>0,0,1 0,3,1>0,3,0 4,0,0>4,0,1",
        ),
        (arc.into(), "0,2,0>0,0,0 0,0,0>3,0,0 0,0,1>0,2,1 3,0,1>0,0,1 3,2,0>0,2,0 0,2,1>3,2,1"),
        (
            two.into(),
            "0,0,0>0,0,1 0,2,0>0,0,0 0,0,0>1,0,0 0,0,1>0,2,1 1,0,1>0,0,1 0,2,1>0,2,0 1,2,0>0,2,0 0,2,1>1,2,1 \
             1,0,0>1,0,1 1,0,0>1,2,0 1,2,1>1,0,1 1,2,0>1,2,1 3,0,0>3,0,1 3,2,0>3,0,0 3,0,0>5,0,0 3,0,1>3,2,1 \
             5,0,1>3,0,1 3,2,1>3,2,0 5,2,0>3,2,0 3,2,1>5,2,1 5,0,0>5,0,1 5,0,0>5,2,0 5,2,1>5,0,1 5,2,0>5,2,1",
        ),
        (mixed.into(), "0,0,0>3,0,0 3,2,0>0,0,0 3,0,1>0,0,1 0,0,1>3,2,1 3,0,0>3,2,0 3,2,1>3,0,1"),
    ] {
        let said = told(
            &open(),
            &format!(
                r#"
                const all = (list) => collection(list)
                const round = (e) => {{ const i = root.features.filletFeatures.createInput(); i.addConstantRadiusEdgeSet(all([e]), value("3 mm"), false); root.features.filletFeatures.add(i) }}
                const bevel = (e) => {{ const i = root.features.chamferFeatures.createInput2(); i.chamferEdgeSets.addEqualDistanceChamferEdgeSet(all([e]), value("3 mm"), false); root.features.chamferFeatures.add(i) }}
                {script}
                const edges = root.bRepBodies.toArray().flatMap((b) => b.edges.toArray()).filter((e) => e.geometry.curveType === C.Curve3DTypes.Line3DCurveType)
                return edges.flatMap((e) => {{
                    const ends = [e.startVertex, e.endVertex].map((v) => [v.geometry.x, v.geometry.y, v.geometry.z].map(r3))
                    try {{
                        const goes = way(e)[0].reduce((sum, v, i) => sum + v * (ends[1][i] - ends[0][i]), 0)
                        return [(goes > 0 ? ends : ends.reverse()).join(">")]
                    }} catch {{ return [] }}
                }}).sort()"#
            ),
        );
        let mut wanted: Vec<&str> = wanted.split_whitespace().collect();
        wanted.sort_unstable();
        assert_eq!(said, json!(wanted), "{script}");
    }
}

/// The corners of an outline, the order its sides were drawn in, whether that was backwards, and the corner whose
/// edge goes back to the sketch in Fusion.
#[test]
fn one_corner_goes_back_to_the_sketch() {
    for (corners, order, back, odd) in [
        (SQUARE, &[0, 3, 1, 2][..], false, 2),
        (SQUARE, &[3, 0, 2, 1], false, 1),
        (SQUARE, &[3, 1, 0, 2], true, 3),
        (HEXAGON, &[3, 1, 5, 2, 4, 0], false, 0),
    ] {
        let said = told(
            &open(),
            &format!(
                r#"
                const spots = {corners}, order = {order:?}, back = {back}, s = sketch()
                for (const k of order) {{ const ends = [spots[k], spots[(k + 1) % spots.length]].map(([x, y]) => point(x, y, 0)); line(s, ...(back ? ends.reverse() : ends)) }}
                const b = extrude(prof(s), "10 mm").bodies.item(0)
                return spots.map(([x, y]) => way(edge(b, x, y, 0.5))[0][2])"#
            ),
        );
        let wanted: Vec<i32> = (0..order.len()).map(|k| if k == odd { -1 } else { 1 }).collect();
        assert_eq!(said, json!(wanted), "{corners} {order:?}");
    }
}

/// With a second direction, also for one row, each goes from where the two cross towards its farther end.
#[test]
fn rows_in_two_directions_go_as_in_fusion() {
    let host = open();
    let said = told(
        &host,
        r#"
        const X = root.xConstructionAxis, Y = root.yConstructionAxis, s = sketch(), of = (...p) => line(s, ...p.map(([x, y]) => point(x, y, 0)))
        // Lines of 4 cm that begin before the Y axis, less than half, half and more than half of them.
        const across = [-2.1, -2, -1.9, 0.5].map((a, k) => [of([a, k], [a + 4, k]), of([a + 4, k + 0.1], [a, k + 0.1])].map((l) => way(l, second(Y))[0][0]))
        const alone = [of([5, 20], [8, 20]), of([8, 21], [5, 21])].map((l) => way(l)[0][0])
        const back = of([40, 3], [40, 0]), left = of([45, 8], [42, 8]), slope = of([43, 3], [41, 0]), p1 = of([0, 50], [3, 50]), p2 = of([3, 51], [0, 51])
        const two = [[left, back], [back, left], [X, slope], [p1, p2], [p2, X]].map(([a, b]) => way(a, second(b, "2", "30 mm")))
        const b = box(5, 0, 6, 1, "10 mm").bodies.item(0)
        const edges = [[5.5, 1, 0], [5.5, 1, 1], [5.5, 0, 0], [5.5, 0, 1]].map((p) => way(edge(b, ...p), second(Y))[0][0])
        return { across, alone, two, edges }"#,
    );
    let want = json!({
        "across": [[-1, -1], [1, -1], [1, 1], [1, 1]],
        "alone": [1, -1],
        "two": [
            [[1, 0, 0], [0, -3, 0], [1, -3, 0]],
            [[0, -1, 0], [3, 0, 0], [3, -1, 0]],
            [[1, 0, 0], [1.664, 2.496, 0], [2.664, 2.496, 0]],
            [[1, 0, 0], [-3, 0, 0], [-2, 0, 0]],
            [[-1, 0, 0], [3, 0, 0], [2, 0, 0]],
        ],
        "edges": [1, 1, 1, 1],
    });
    assert_eq!(said, want);
}

/// What is not known is said, and goes with a line or an axis.
#[test]
fn a_row_along_an_edge_that_is_not_known_is_refused() {
    let refused = |script: &str| {
        let why = told(&open(), &format!("{script}; try {{ return way(e, set) }} catch (x) {{ return x.message }}"));
        assert!(why.as_str().is_some_and(|why| why.contains("along an axis or a line of a sketch")), "{script}: {why}");
    };
    let mixed = "const s = sketch(); line(s, point(0, 0, 0), point(1, 0, 0)); line(s, point(1, 1, 0), point(1, 0, 0)); \
                 line(s, point(1, 1, 0), point(0, 0, 0)); const b = extrude(prof(s), '10 mm').bodies.item(0)";
    refused(&format!("{mixed}, e = edge(b, 0, 0, 0.5), set = undefined"));
    refused(
        "const b = box(0, 0, 4, 4, '10 mm').bodies.item(0); box(1, 1, 2, 2, '10 mm', CUT); \
         const e = edge(b, 1, 1, 0.5), set = undefined",
    );
    refused(
        "const b = box(-2, 1, 2, 2, '10 mm').bodies.item(0), e = edge(b, 0, 1, 0), set = second(root.yConstructionAxis)",
    );
    // The edges of the plate round that hole are still those of the plate.
    let said = told(
        &open(),
        "const b = box(0, 0, 4, 4, '10 mm').bodies.item(0); box(1, 1, 2, 2, '10 mm', CUT); \
         return [way(edge(b, 2, 0, 0))[0], way(edge(b, 2, 0, 1))[0]]",
    );
    assert_eq!(said, json!([[1, 0, 0], [-1, 0, 0]]));
}

/// A document from before that goes the way its lines and edges are drawn, and keeps its shape.
#[test]
fn an_older_pattern_keeps_its_way() {
    let host = open();
    told(
        &host,
        r#"
        const b = box(0, 0, 1, 1, "10 mm").bodies.item(0), s = sketch(), l = line(s, point(8, 5, 0), point(5, 5, 0))
        row([b], edge(b, 0.5, 1, 1), "2", "20 mm"); row([b], l, "2", "30 mm", second(root.yConstructionAxis))
        row([b], root.xConstructionAxis, "2", "50 mm"); row([b], l, "2", "60 mm")"#,
    );
    let places = "return root.bRepBodies.toArray().slice(1).map((b) => at(b)[0])";
    assert_eq!(told(&host, places), json!([2.5, 3.5, 5.5, -5.5]));
    let mut doc = host.model().doc;
    assert!(doc.to_json().starts_with("{\n  \"mahito\": 5,"));
    let mut ways = Vec::new();
    for feature in &mut doc.timeline {
        if let What::Rectangular(p) = &mut feature.what {
            ways.extend(std::iter::once(&mut p.one).chain(&mut p.two).map(|row| std::mem::take(&mut row.way)));
        }
    }
    // Only where it says something the document has it.
    assert_eq!(ways, [Way::Fusion, Way::Fusion, Way::Drawn, Way::Drawn, Way::Drawn]);
    let text = doc.to_json();
    assert!(text.starts_with("{\n  \"mahito\": 1,"));
    let older = Arc::new(Headless::new(Model::new(Document::from_json(&text).unwrap()).unwrap(), false));
    assert_eq!(told(&older, places), json!([-1.5, -2.5, 5.5, -5.5]));
    assert_eq!(older.model().doc.to_json(), text);
}

/// Our own rule is asked again after every change. When it no longer knows, the row does not go on as it did.
#[test]
fn a_row_is_left_out_once_its_way_is_not_known() {
    let host = open();
    told(
        &host,
        "const b = box(0, 0, 2, 2, '10 mm'), mark = box(0, 9, 1, 10, '10 mm').bodies.item(0); \
         row([mark], edge(b.bodies.item(0), 1, 2, 1), '2', '40 mm')",
    );
    let doc = host.model().doc;
    let tapered = |way: Option<Way>| {
        let mut doc = doc.clone();
        for feature in &mut doc.timeline {
            match &mut feature.what {
                What::Extrude(e) if feature.id == "f2" => {
                    if let Extent::Distance { taper, .. } = &mut e.extent {
                        taper.expression = "1 deg".into();
                    }
                }
                What::Rectangular(p) => p.one.way = way.clone().unwrap_or(p.one.way.clone()),
                _ => {}
            }
        }
        Model::new(doc).unwrap()
    };
    let model = tapered(None);
    assert_eq!(model.bodies().len(), 2);
    assert!(model.first_issue().is_some_and(|why| why.code == "NEEDS_FUSION"), "{:?}", model.first_issue());
    // What a pull has read of it stays, for as long as it is between the same faces.
    let What::Rectangular(Rectangular { one: Row { axis: AxisRef::Edge(edge), .. }, .. }) = &doc.timeline[4].what
    else {
        panic!("it goes along no edge")
    };
    let [side, end] = edge.between.clone();
    let there = |sides: [&String; 2]| {
        let model = tapered(Some(Way::Read(sides.map(Clone::clone))));
        assert_eq!(model.first_issue(), None);
        model.bodies()[2].brep().centre.x - 0.5
    };
    let [one, other] = [there([&side, &end]), there([&end, &side])];
    assert!((one.abs() - 4.0).abs() < 1e-9 && (one + other).abs() < 1e-9, "{one} {other}");
    let model = tapered(Some(Way::Read([side, "f2:start".into()])));
    assert_eq!(model.bodies().len(), 2);
    let why = model.first_issue().expect("it is another edge");
    assert!(why.code == "NEEDS_FUSION" && why.message.contains("no longer lies between the two faces"), "{why:?}");
}

/// A plate whose front is drawn as two lines. The lines are drawn from the `first` of the five on, the way of the
/// clock if they go `back`, and `up` is how far it is extruded.
const SPLIT: &str = "
    const split = (back, first, up) => {
        const s = sketch(), p = [[0, 0], [2, 0], [6, 0], [6, 4], [0, 4]].map(([x, y]) => s.sketchPoints.add(point(x, y, 0)))
        for (let k = 0; k < 5; k++) { const i = (first + (back ? 5 - k : k)) % 5, ends = [p[i], p[(i + 1) % 5]]; line(s, ...(back ? ends.reverse() : ends)) }
        return [p[1], extrude(prof(s), up).bodies.item(0)]
    }
";

/// Fusion was asked for each: the corner whose edge goes back to the sketch, and the way along the front. It has no
/// rule that is known where the line that was drawn last is a piece of the front.
#[test]
fn a_row_goes_along_a_side_of_several_lines_as_in_fusion() {
    let host = open();
    let script = "const out = []
        for (const back of [false, true]) for (const up of [1, -1]) for (const first of [0, 1, 2, 3, 4]) {
            const [, b] = split(back, first, up), n = (v) => v === 0 ? 0 : v
            if (String(way(edge(b, 3, 0, 0))) !== '1,0,0' || String(way(edge(b, 3, 0, up))) !== `${-up},0,0`) out.push('front')
            const corners = [[0, 0], [6, 0], [6, 4], [0, 4]].filter(([x, y]) => { try { return way(edge(b, x, y, up / 2))[0][2] * up < 0 } catch { return false } })
            out.push(corners.length ? corners[0].map(n) : null)
        }
        return out";
    assert_eq!(
        told(&host, &format!("{SPLIT}{script}")),
        json!([
            // Upwards, then downwards.
            [0, 4],
            null,
            null,
            [6, 0],
            [6, 4],
            [0, 0],
            null,
            null,
            [6, 4],
            [0, 4],
            // Drawn the way of the clock.
            null,
            [6, 4],
            [0, 4],
            [0, 0],
            null,
            null,
            [0, 4],
            [0, 0],
            [6, 0],
            null
        ])
    );
}

/// The front comes apart in two sides, and together again. Fusion goes on along one of them, by a rule that is not
/// known. What a pull has read of any piece counts for the whole.
#[test]
fn a_row_along_a_side_that_comes_apart_waits_for_it() {
    let host = open();
    let script = "const [mid, b] = split(false, 0, 1), mark = box(0, 9, 1, 10, '10 mm').bodies.item(0)
        row([mark], edge(b, 3, 0, 1), '2', '40 mm')
        const goes = (y) => { mid.move(C.Vector3D.create(0, y, 0)); return ma.issues()[0]?.message.slice(0, 35) ?? at(root.bRepBodies.item(2)) }
        return [goes(0), goes(-1.5), goes(1.5)]";
    let ways = json!([[-3.5, 9.5, 0.5], "The side at this edge has come apar", [-3.5, 9.5, 0.5]]);
    assert_eq!(told(&host, &format!("{SPLIT}{script}")), ways);
    let doc = host.model().doc;
    let with = |change: &dyn Fn(&mut Row)| {
        let mut doc = doc.clone();
        for feature in &mut doc.timeline {
            if let What::Rectangular(p) = &mut feature.what {
                change(&mut p.one);
            }
        }
        doc
    };
    let place = |model: &Model| model.bodies()[2].brep().centre.x;
    let AxisRef::Edge(edge) = with(&|_| ())
        .timeline
        .iter()
        .find_map(|f| match &f.what {
            What::Rectangular(p) => Some(p.one.axis.clone()),
            _ => None,
        })
        .unwrap()
    else {
        panic!("it goes along no edge")
    };
    let [side, end] =
        if edge.between[0].contains('+') { edge.between } else { [edge.between[1].clone(), edge.between[0].clone()] };
    let (one, other) = side.split_once('+').expect("the front has the names of both lines");
    for name in [one.to_owned(), format!("f2:side:{other}"), side.clone()] {
        let read = |sides: [&String; 2]| {
            let way = Way::Read(sides.map(Clone::clone));
            place(&Model::new(with(&|row| row.way = way.clone())).unwrap())
        };
        let mut both = [read([&name, &end]), read([&end, &name])];
        both.sort_by(f64::total_cmp);
        assert!((both[0] + 3.5).abs() < 1e-9 && (both[1] - 4.5).abs() < 1e-9, "{name}: {both:?}");
    }
    // As 0.1.4 had it: the front is in pieces, and the row goes along one of them the way it went there.
    let text = with(&|row| row.way = Way::Drawn).to_json();
    let old = Model::new(as_in_0_1_4(&text.replace(&*side, one))).unwrap();
    assert_eq!((old.first_issue(), old.bodies()[0].brep().faces.len()), (None, 7));
    assert!((place(&old) - 4.5).abs() < 1e-9, "{}", place(&old));
}
