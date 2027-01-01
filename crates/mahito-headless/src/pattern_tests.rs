//! What patterns and mirrors come to, measured in Fusion 2707.1.38.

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
    const mirrored = (what, plane) => { const all = root.features.mirrorFeatures; return all.add(all.createInput(collection(what), plane)) }
    const total = () => root.bRepBodies.toArray().map((b) => Math.round(b.volume * 1e6) / 1e6)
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

/// Plates of 10 x 4 x 1 cm with something on them, and what is done to that.
const PLATES: &str = r#"
    const level = (z) => { const i = root.constructionPlanes.createInput(); i.setByOffset(XY, value(z)); return sketch(root.constructionPlanes.add(i)) }
    const plate = () => box(0, 0, 10, 4, "10 mm").bodies.item(0)
    const block = (x, y, size, op = JOIN) => { const s = level("10 mm"); rect(s, x, y, x + size, y + size); return extrude(prof(s), value(`${size} cm`).stringValue, op) }
    const boss = () => block(1, 1.5, 1)
    const X = root.xConstructionAxis, Y = root.yConstructionAxis
    const three = (...what) => row(what, X, "3", "30 mm")
    const half = (x) => { const i = root.constructionPlanes.createInput(); i.setByOffset(YZ, value(x)); return root.constructionPlanes.add(i) }
    const hollow = (b, thickness) => { const all = root.features.shellFeatures, i = all.createInput(collection([flat(b, "z", true)]), false); i.insideThickness = value(thickness); return all.add(i) }
    const tool = () => { const s = level("-10 mm"); rect(s, 1, 1, 2, 2); return extrude(prof(s), "30 mm") }
    const joined = (target, t, op) => { const all = root.features.combineFeatures, i = all.createInput(target, collection([t.bodies.item(0)])); i.operation = op; return all.add(i) }
"#;

/// Volumes measured in Fusion.
#[test]
fn copies_have_what_was_done_to_the_original() {
    for (script, volumes) in [
        ("const p = plate(), b = boss(); three(b, fillet([edge(p, 1, 1.5, 1.5)], '2 mm'))", json!([42.974248])),
        // Whatever order they are picked in.
        ("const p = plate(), b = boss(); three(fillet([edge(p, 1, 1.5, 1.5)], '2 mm'), b)", json!([42.974248])),
        // The edge at its foot, which is one of the plate as well.
        ("const p = plate(), b = boss(); three(b, fillet([edge(p, 1.5, 1.5, 1)], '2 mm'))", json!([43.025752])),
        ("const p = plate(), b = boss(); three(b, chamfer([edge(p, 1.5, 1.5, 2)], '2 mm'))", json!([42.94])),
        (
            "const p = plate(), b = boss(); mirrored([b, fillet([edge(p, 1, 1.5, 1.5)], '2 mm')], half('50 mm'))",
            json!([41.982832]),
        ),
        (
            "const b = box(0, 0, 2, 2, '20 mm'); three(b, hollow(b.bodies.item(0), '2 mm'))",
            json!([3.392, 3.392, 3.392]),
        ),
        ("const p = plate(), t = tool(); three(t, joined(p, t, CUT))", json!([37])),
        ("const p = plate(), t = tool(); three(t, joined(p, t, JOIN))", json!([46])),
    ] {
        let host = open();
        assert_eq!(told(&host, &format!("{PLATES}{script}; return total()")), volumes, "{script}");
        assert!(host.model().doc.to_json().starts_with("{\n  \"mahito\": 5,"));
    }
}

/// What a pattern added is repeated, and only that.
#[test]
fn patterns_of_patterns_have_what_the_first_one_added() {
    for (script, volume) in [
        ("const b = block(0.2, 1.5, 1), r = row([b], X, '2', '20 mm'); row([r], X, '2', '50 mm')", 43.0),
        ("const b = block(0.2, 1.5, 1), r = row([b], X, '2', '20 mm'); row([b, r], X, '2', '50 mm')", 44.0),
        ("const b = block(0.2, 0.2, 0.5), r = row([b], X, '3', '30 mm'); row([r], Y, '3', '12 mm')", 40.875),
        ("const b = block(0.2, 0.2, 0.5), r = row([b], X, '3', '30 mm'); row([b, r], Y, '3', '12 mm')", 41.125),
        ("const b = block(1, 1.5, 0.5), m = mirrored([b], half('30 mm')); mirrored([m], half('50 mm'))", 40.375),
        ("const b = block(1, 1.5, 0.5), m = mirrored([b], half('30 mm')); mirrored([b, m], half('50 mm'))", 40.5),
        // The fillets of the copies are repeated with them.
        (
            "const b = boss(), f = fillet([edge(p, 1, 1.5, 1.5)], '2 mm'), r = row([b, f], X, '2', '20 mm'); row([b, f, r], X, '2', '40 mm')",
            40.0 + 4.0 * (1.0 - (1.0 - std::f64::consts::FRAC_PI_4) * 0.04),
        ),
        // So is what was done to the walls that a shell made.
        (
            "const b = block(1, 1, 2, NEW), s = hollow(b.bodies.item(0), '5 mm'), f = fillet([edge(b.bodies.item(0), 1.5, 1.5, 2.25)], '2 mm'); \
             const r = row([b, s, f], X, '2', '30 mm'); mirrored([b, s, f, r], half('100 mm'))",
            40.0 + 4.0 * (8.0 - 1.5 + (1.0 - std::f64::consts::FRAC_PI_4) * 0.04 * 1.5),
        ),
    ] {
        let said =
            told(&open(), &format!("{PLATES}const p = plate(); {script}; return total().reduce((a, b) => a + b)"));
        assert!((said.as_f64().unwrap() - volume).abs() < 5e-6, "{script}: {said}, wanted {volume}");
    }
}

/// Fusion warns of these alone, or does nothing. Here they say what else to repeat.
#[test]
fn what_works_on_something_else_is_not_repeated_alone() {
    for (script, wants) in [
        ("boss(); three(fillet([edge(p, 1, 1.5, 1.5)], '2 mm'))", "'Extrude2'"),
        ("boss(); three(chamfer([edge(p, 1.5, 1.5, 2)], '2 mm'))", "'Extrude2'"),
        // The foot is made by the boss and not by the plate.
        ("boss(); three(fillet([edge(p, 1.5, 1.5, 1)], '2 mm'))", "'Extrude2'"),
        ("three(hollow(p, '2 mm'))", "'Extrude1'"),
        ("const t = tool(); three(joined(p, t, CUT))", "'Extrude2'"),
        // On a copy it is the pattern that made it.
        (
            "const b = boss(); row([b], X, '2', '30 mm'); row([b, fillet([edge(p, 4, 1.5, 1.5)], '2 mm')], X, '2', '50 mm')",
            "'R-Pattern1'",
        ),
    ] {
        let said = told(
            &open(),
            &format!(
                "{PLATES}const p = plate(), n = p.volume; try {{ {script}; return 'made' }} catch (x) {{ return x.message }}"
            ),
        );
        assert!(
            said.as_str().is_some_and(|said| said.contains(wants) && said.contains("is done to something")),
            "{script}: {said}"
        );
    }
}

/// Where something else covers an edge, nothing is done to what is left beside it.
#[test]
fn copies_are_not_worked_on_elsewhere() {
    let groove = "const s = level('15 mm'); rect(s, 1.4, 1, 1.6, 3); const c = extrude(prof(s), '10 mm', CUT)";
    for (script, wanted) in [
        // The left half of the edge is rounded, and in the copy only the right one is free.
        (
            format!(
                "{groove}; const f = fillet([edge(p, 1.2, 1.5, 2)], '1 mm'); post(5.5, 6.5); row([b, c, f], X, '2', '50 mm')"
            ),
            "does not reach the middle of the original's",
        ),
        (
            "const f = fillet([edge(p, 1.5, 1.5, 2)], '1 mm'); post(5.5, 7.5); row([b, f], X, '2', '50 mm')".into(),
            "where a copy has no such edge as the original",
        ),
        // Without the other boss there is no edge between the two, and off the plate none at its foot.
        (
            "const d = block(2, 1.7, 1); const f = fillet([edge(p, 2, 1.7, 1.5)], '1 mm'); row([b, f], X, '2', '50 mm')".into(),
            "Repeat 'Extrude3' too",
        ),
        (
            "const f = fillet([edge(p, 1.5, 1.5, 1)], '1 mm'); row([b, f], X, '2', '200 mm')".into(),
            "Repeat 'Extrude1' too",
        ),
    ] {
        let script = format!(
            "{PLATES}const p = plate(), b = boss(), post = (x0, x1) => {{ const s = level('10 mm'); rect(s, x0, 1, x1, 3); extrude(prof(s), '20 mm', JOIN) }}
             try {{ {script}; return 'done' }} catch (x) {{ return x.message }}"
        );
        let said = told(&open(), &script);
        assert!(said.as_str().is_some_and(|said| said.contains(wanted)), "{script}: {said}");
    }
}

/// A corner of a hole through 10 mm, repeated where the plate is thicker and thinner: what the two take away.
#[test]
fn a_copied_edge_is_rounded_over_its_whole_length() {
    let pocket = |thick: f64| {
        told(
            &open(),
            &format!(
                r#"const plate = box(0, 0, 5, 4, "10 mm").bodies.item(0); box(5, 0, 10, 4, "{thick} mm", JOIN)
                const s = sketch(); rect(s, 1, 1, 2, 2); const i = root.features.extrudeFeatures.createInput(prof(s), CUT)
                i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); const cut = root.features.extrudeFeatures.add(i)
                const round = fillet([edge(plate, 1, 1, 0.5)], "2 mm")
                try {{ row([cut, round], root.xConstructionAxis, "2", "60 mm", second(root.yConstructionAxis)) }} catch (e) {{ return e.message }}
                return Math.round((20 + 2 * {thick} - plate.volume) * 1e5) / 1e5"#
            ),
        )
    };
    assert_eq!([pocket(20.0), pocket(15.0)], [json!(2.97425), json!(2.47854)]);
    // Fusion finds no edge there either.
    let thin = pocket(5.0);
    assert!(thin.as_str().is_some_and(|why| why.contains("does not reach the middle")), "{thin}");
}

/// Fusion does not turn a circle further than once round either. A document in which one does keeps its shape.
#[test]
fn a_circle_goes_round_once_at_most() {
    let host = open();
    let on = |script: &str| told(&host, script);
    on(&format!(
        "{SIDES}const all = root.features.circularPatternFeatures, i = all.createInput(collection([box(2, 0, 3, 1, '10 mm').bodies.item(0)]), root.zConstructionAxis)
         design.userParameters.add('turn', value('90 deg'), 'deg', ''); i.quantity = value('3'); i.totalAngle = value('turn'); all.add(i)"
    ));
    let angle = "root.features.circularPatternFeatures.item(0).totalAngle";
    let bodies = "const f = root.features.circularPatternFeatures.item(0); return [f.healthState, f.errorOrWarningMessage, root.bRepBodies.count]";
    let failed = json!([2, "A circular pattern goes round by at most 360 degrees, and by more than none.", 1]);
    for (of, wrong) in [
        ("design.userParameters.itemByName('turn')", "-400 deg"),
        (angle, "400 deg"),
        (angle, "361 deg"),
        (angle, "0 deg"),
    ] {
        assert_eq!(on(&format!("{of}.expression = '{wrong}'; {bodies}")), failed, "{wrong}");
        // Also once it is saved, and whatever else is changed.
        let text = host.model().doc.to_json();
        assert!(text.starts_with("{\n  \"mahito\": 5,"));
        let again = Arc::new(Headless::new(Model::new(Document::from_json(&text).unwrap()).unwrap(), false));
        assert_eq!(told(&again, &format!("sketch(); {bodies}")), failed);
        assert_eq!(on(&format!("{of}.expression = '-360 deg'; {bodies}")), json!([0, "", 3]));
    }
    assert!(host.model().doc.to_json().starts_with("{\n  \"mahito\": 1,"));

    let older = host.model().doc.to_json().replace("\"-360 deg\"", "\"400 deg\"");
    let model = Model::new(Document::from_json(&older).unwrap()).unwrap();
    assert!(model.first_issue().is_none());
    let host = Arc::new(Headless::new(model, false));
    let on = |script: &str| told(&host, script);
    let far = "root.bRepBodies.item(1).physicalProperties.centerOfMass.x";
    let was = on(&format!("return {far}"));
    assert_eq!(on(&format!("box(20, 0, 21, 1, '10 mm'); return {far}")), was);
    assert_eq!(on(&format!("{angle}.name = 'other'; return {far}")), was);
    assert_eq!(on(&format!("{angle}.expression = '90 deg'; return r3({far})")), json!(1.414));
}

/// Components for the tests of patterns of them.
const PARTS: &str = r#"
    const put = (x, y, z) => { const m = C.Matrix3D.create(); m.translation = vector(x, y, z); return m }
    const bolt = (x, y, z) => {
        const o = root.occurrences.addNewComponent(put(x, y, z)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
        own.name = "screw"; rect(s, -0.5, -0.5, 0.5, 0.5); own.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)
        return o
    }
    const ring = (what, count) => {
        const all = root.features.circularPatternFeatures, input = all.createInput(collection(what), root.zConstructionAxis)
        input.quantity = value(count); return all.add(input)
    }
    const parts = () => root.occurrences.toArray().map((o) => { const m = o.transform2; return [o.name, ...[m.getCell(0, 3), m.getCell(1, 3), m.getCell(0, 0), m.getCell(1, 0)].map(r3), o.isGroundToParent] })
"#;

/// More of the same component, turned along in a circle.
#[test]
fn patterns_of_components_place_more_of_them() {
    let on = |script: &str| told(&open(), &format!("{PARTS}{script}"));
    let said = on(r#"
        const o = bolt(2, 0, 0), f = row([o], root.xConstructionAxis, "3", "30 mm"), was = parts()
        f.quantityOne.expression = "4"; const now = parts(); f.quantityOne.expression = "2"
        return [was, now, parts().length, root.bRepBodies.count, o.component.bRepBodies.count, f.inputEntities.item(0).name, root.allOccurrences.count]"#);
    let row =
        |n: usize| (0..n).map(|k| json!([format!("screw:{}", k + 1), 2 + 3 * k, 0, 1, 0, true])).collect::<Vec<_>>();
    assert_eq!(said, json!([row(3), row(4), 2, 0, 1, "screw:1", 2]));
    let said = on(r#"ring([bolt(2, 0, 0)], "4"); return parts()"#);
    assert_eq!(
        said,
        json!([
            ["screw:1", 2, 0, 1, 0, true],
            ["screw:2", 0, 2, 0, 1, true],
            ["screw:3", -2, 0, -1, 0, true],
            ["screw:4", 0, -2, 0, -1, true]
        ])
    );
    let said = on(r#"
        const o = bolt(2, 0, 0), p = root.occurrences.addExistingComponent(o.component, put(2, 5, 0))
        row([o, p], root.xConstructionAxis, "2", "30 mm"); return parts().map((p) => p.slice(0, 3))"#);
    assert_eq!(said, json!([["screw:1", 2, 0], ["screw:2", 2, 5], ["screw:3", 5, 0], ["screw:4", 5, 5]]));
    // Place by place, also when there are more of them later.
    for count in ["value('3')", "value('2')"] {
        let said = on(&format!(
            "const o = bolt(0, 0, 0), p = root.occurrences.addExistingComponent(o.component, put(0, 5, 0)), all = root.features.rectangularPatternFeatures
             const i = all.createInput(collection([o, p]), root.xConstructionAxis, {count}, value('30 mm'), SPACING); all.add(i).quantityOne.expression = '3'
             return parts().map((p) => p.slice(0, 3))"
        ));
        let wanted: Vec<_> = (0..6).map(|k| json!([format!("screw:{}", k + 1), k / 2 * 3, k % 2 * 5])).collect();
        assert_eq!(said, json!(wanted));
    }
    // A change to the component is in all of them, and one copy that is deleted takes the others along.
    let said = on(r#"
        const o = bolt(2, 0, 0); row([o], root.xConstructionAxis, "3", "30 mm")
        o.component.features.extrudeFeatures.item(0).extentOne.distance.expression = "20 mm"
        const high = root.occurrences.toArray().map((p) => r3(p.preciseBoundingBox.maxPoint.z)), all = root.physicalProperties.volume
        root.occurrences.item(2).deleteMe(); return [high, r3(all), parts().length, root.features.count]"#);
    assert_eq!(said, json!([[2, 2, 2], 6, 1, 0]));
}

/// As many as there are copies of the part that the two are in.
#[test]
fn copies_of_components_have_their_threads() {
    let found = told(
        &open(),
        r#"
        const o = root.occurrences.addNewComponent(C.Matrix3D.create()), own = o.component, threads = own.features.threadFeatures, e = own.features.extrudeFeatures
        const s = own.sketches.add(own.xYConstructionPlane); circle(s, 0, 0, 0.25); const bar = e.addSimple(s.profiles.item(0), value("20 mm"), NEW).bodies.item(0)
        threads.add(threads.createInput(barrel(bar, 0.25), screw("M5x0.8", "6g", false)))
        const n = own.sketches.add(own.xYConstructionPlane); circle(n, 0, 0, 0.5); circle(n, 0, 0, 0.2)
        const nut = e.addSimple(n.profiles.toArray().find((p) => p.profileLoops.count === 2), value("10 mm"), NEW).bodies.item(0)
        threads.add(threads.createInput(barrel(nut, 0.2), screw("M5x0.8", "6H", true)))
        row([o], root.xConstructionAxis, "3", "30 mm")
        const { overlaps, threads: shared } = ma.interference(); return [root.occurrences.count, overlaps.length, shared.map((t) => r3(t.length))]"#,
    );
    assert_eq!(found, json!([3, 0, [1, 1, 1]]));
}

/// What nobody measured of a copy is not guessed.
#[test]
fn copies_of_components_stay_where_they_are() {
    let host = open();
    let refused = |script: &str, why: &str| {
        let said = told(&host, &format!("{PARTS}try {{ {script}; return 'done' }} catch (x) {{ return x.message }}"));
        assert!(said.as_str().is_some_and(|said| said.contains(why)), "{script}: {said}, wanted {why}");
    };
    told(&host, &format!(r#"{PARTS} row([bolt(2, 0, 0)], root.xConstructionAxis, "3", "30 mm"); return 0"#));
    let all = "const [a, b] = root.occurrences.toArray();";
    refused(&format!("{all} b.transform2 = put(1, 1, 1)"), "Moving or grounding a part that a pattern made");
    refused(&format!("{all} b.isGrounded = true"), "Moving or grounding a part that a pattern made");
    refused(&format!("{all} a.transform2 = put(1, 1, 1)"), "Moving a part that a pattern repeats");
    refused(&format!("{all} a.isGroundToParent = !a.isGroundToParent"), "`isGroundToParent` of a part that a pattern");
    refused(&format!("{all} mirrored([a], root.yZConstructionPlane)"), "Mirroring a component");
    refused(&format!("{all} ring([b], '2')"), "Repeating a part that a pattern made");
    let joint = r#"const flat = (o) => F.JointGeometry.createByPlanarFace(o.bRepBodies.item(0).faces.item(0), null, F.JointKeyPointTypes.CenterKeyPoint)
        const c = root.occurrences.addNewComponent(put(0, 9, 0)), s = c.component.sketches.add(c.component.xYConstructionPlane)
        rect(s, 0, 0, 1, 1); c.component.features.extrudeFeatures.addSimple(s.profiles.item(0), value(1), NEW)"#;
    refused(
        &format!("{all}{joint}; root.joints.add(root.joints.createInput(flat(c), flat(b)))"),
        "A joint on a part that a pattern made",
    );
    // One that a joint moves leaves its copies behind.
    let said = told(
        &open(),
        &format!(
            r#"{PARTS} const o = bolt(2, 0, 0); o.isGroundToParent = false; row([o], root.xConstructionAxis, "3", "30 mm"); {{ {all}{joint}
            root.joints.add(root.joints.createInput(flat(a), flat(c))) }} return parts().map((p) => p.slice(0, 2))"#
        ),
    );
    assert_eq!(said, json!([["screw:1", 0.5], ["screw:2", 5], ["screw:3", 8], ["Component2:1", 0]]));
}

const SIDES: &str = r#"
    const X = root.xConstructionAxis, Y = root.yConstructionAxis, EXTENT = F.PatternDistanceType.ExtentPatternDistanceType
    const cube = () => box(-0.5, -0.5, 0.5, 0.5, "10 mm").bodies.item(0)
    const spots = () => root.bRepBodies.toArray().slice(1).map((b) => at(b).slice(0, 2)).sort(([a, b], [c, d]) => b - d || a - c)
    const both = (i) => { i.isSymmetricInDirectionOne = true }, reach = (i) => { both(i); i.patternDistanceType = EXTENT }
    const without = (made, ids) => { made.timelineObject.rollTo(true); made.suppressedElementsIds = ids; design.timeline.moveToEnd() }
"#;

#[test]
fn a_row_goes_to_both_sides_and_counts_in_whole_numbers() {
    for (script, wanted) in [
        ("row([cube()], X, '3', '20 mm', both)", json!([[-2, 0], [2, 0]])),
        // An even number has one more on the way it goes.
        ("row([cube()], X, '4', '20 mm', both)", json!([[-2, 0], [2, 0], [4, 0]])),
        // The whole length is that to one side.
        ("row([cube()], X, '4', '60 mm', reach)", json!([[-3, 0], [3, 0], [6, 0]])),
        ("row([cube()], X, '5', '60 mm', reach)", json!([[-6, 0], [-3, 0], [3, 0], [6, 0]])),
        (
            "row([cube()], X, '2', '20 mm', (i) => { second(Y, '3', '30 mm')(i); both(i); i.isSymmetricInDirectionTwo = true })",
            json!([[0, -3], [2, -3], [2, 0], [0, 3], [2, 3]]),
        ),
        ("row([cube()], X, '3', '-20 mm')", json!([[-4, 0], [-2, 0]])),
        ("row([cube()], X, '2.4', '20 mm')", json!([[2, 0]])),
        ("row([cube()], X, '2.5', '20 mm')", json!([[2, 0], [4, 0]])),
        ("row([cube()], X, '2.6', '20 mm')", json!([[2, 0], [4, 0]])),
        ("row([cube()], X, '0', '20 mm')", json!([])),
        ("row([cube()], X, '0', '20 mm', second(Y, '3', '20 mm'))", json!([])),
        ("row([cube()], X, '3', '20 mm', second(Y, '0', '20 mm'))", json!([])),
    ] {
        assert_eq!(told(&open(), &format!("{SIDES}{script}; return spots()")), wanted, "{script}");
    }
}

/// Fusion keeps which copy it is, and not its number. The others keep their bodies and names.
#[test]
fn a_pattern_leaves_copies_out() {
    let host = open();
    let bodies = || {
        let ids = host.model().bodies().iter().map(|b| b.id.clone()).collect::<Vec<_>>();
        let names = told(&host, "return root.bRepBodies.toArray().map((b) => b.name)");
        ids.into_iter().enumerate().map(|(k, id)| (id, names[k].clone())).collect::<Vec<_>>()
    };
    told(&host, &format!("{SIDES}row([cube()], X, '4', '20 mm', second(Y, '2', '30 mm'))"));
    let all = bodies();
    let on = |script: &str| {
        told(&host, &format!("{SIDES}const f = root.features.rectangularPatternFeatures.item(0); {script}"))
    };
    let said = on("without(f, [6, 1]); return spots()");
    assert_eq!(said, json!([[4, 0], [6, 0], [0, 3], [2, 3], [6, 3]]));
    assert_eq!(bodies(), [0, 2, 3, 4, 5, 7].map(|k| all[k].clone()));
    let ids = "return ['5', '3', '4'].map((n) => { f.quantityOne.expression = n; return f.suppressedElementsIds })";
    assert_eq!(on(ids), json!([[1, 7], [1, 5], [1, 6]]));
    // One that comes back is a new body, with the next name.
    on("without(f, [])");
    let back = bodies();
    assert_eq!(back.iter().map(|(id, _)| id).collect::<Vec<_>>(), all.iter().map(|(id, _)| id).collect::<Vec<_>>());
    let old = |k: usize| all.iter().any(|(_, name)| *name == back[k].1);
    assert_eq!([0, 1, 2, 3, 4, 5, 6, 7].map(old), [true, false, true, true, true, true, false, true]);
    // All the others: only the original stays. Of a feature a copy is left out too.
    let said = told(
        &open(),
        &format!(
            "{SIDES}const f = row([cube()], X, '3', '20 mm'); without(f, [1, 2]); return [f.healthState, spots()]"
        ),
    );
    assert_eq!(said, json!([0, []]));
    let said = told(
        &open(),
        &format!(
            "{PLATES}const p = plate(), f = three(boss()); f.timelineObject.rollTo(true); f.suppressedElementsIds = [1]; design.timeline.moveToEnd(); return total()"
        ),
    );
    assert_eq!(said, json!([42]));
    // To both sides they are counted from the far side, and it is still the same one when there are more.
    let grown = |script: &str, count: &str| {
        let script = format!(
            "{SIDES}{script}; const was = spots(); {count}.expression = '6'; return [was, f.suppressedElementsIds, spots()]"
        );
        told(&open(), &script)
    };
    assert_eq!(
        grown("const f = row([cube()], X, '4', '20 mm', both); without(f, [0]); without(f, [3])", "f.quantityOne"),
        json!([[[-2, 0], [2, 0]], [4], [[-4, 0], [-2, 0], [2, 0], [6, 0]]])
    );
    let circle = "const all = root.features.circularPatternFeatures, i = all.createInput(collection([box(9.5, -0.5, 10.5, 0.5, '10 mm').bodies.item(0)]), \
                  root.zConstructionAxis); i.quantity = value('4'); const f = all.add(i); without(f, [1, 3])";
    let (x, y) = (5, 8.66);
    assert_eq!(grown(circle, "f.quantity"), json!([[[-10, 0]], [1, 3], [[-x, -y], [x, -y], [-x, y]]]));
}

#[test]
fn what_is_not_known_of_a_pattern_is_refused() {
    for (script, why) in [
        ("const f = row([cube()], X, '3', '20 mm'); f.suppressedElementsIds = [1]", "from just before it"),
        ("without(row([cube()], X, '3', '20 mm'), [0])", "without that of the original"),
        ("without(row([cube()], X, '3', '20 mm'), [3])", "counted from 0, row after row"),
        ("without(row([cube()], X, '3', '20 mm', both), [1])", "without that of the original"),
        (
            "const r = rod(20, 0, 1, '10 mm').bodies.item(0); row([cube()], barrel(r, 1), '2', '20 mm')",
            "a construction axis, a sketch line or a straight edge",
        ),
        (
            "const r = rod(20, 0, 1, '10 mm').bodies.item(0); row([cube()], X, '2', '20 mm', second(r.edges.item(0), '1', '0 mm'))",
            "a construction axis, a sketch line or a straight edge",
        ),
        (
            "const b = box(0, 0, 9, 9, '10 mm'); row([b], X, '2', '20 mm', (i) => { i.patternComputeOption = F.PatternComputeOptions.IdenticalPatternCompute })",
            "not computed with AdjustPatternCompute",
        ),
        (
            "const all = root.features.circularPatternFeatures, i = all.createInput(collection([cube()]), X); i.totalAngle = value('400 deg'); all.add(i)",
            "at most 360 degrees",
        ),
    ] {
        let said = told(&open(), &format!("{SIDES}try {{ {script}; return 'done' }} catch (x) {{ return x.message }}"));
        assert!(said.as_str().is_some_and(|said| said.contains(why)), "{script}: {said}, wanted {why}");
    }
    // Of a body it comes to the same.
    let said = told(
        &open(),
        &format!("{SIDES}row([cube()], X, '2', '20 mm', (i) => {{ i.patternComputeOption = 1 }}); return spots()"),
    );
    assert_eq!(said, json!([[2, 0]]));
}
