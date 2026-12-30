//! Bodies with free-form faces. The numbers come from Fusion 2707.1.38 unless something else is said.

use std::f64::consts::{PI, TAU};

use crate::surface::Flat;
use crate::*;

/// Fusion's own numbers for bodies like these are uncertain by as much.
const FUSION: f64 = 5e-4;

fn clamped(degree: usize, inner: &[f64]) -> Vec<f64> {
    [vec![0.0; degree + 1], inner.to_vec(), vec![1.0; degree + 1]].concat()
}

/// The sides of a loft: `rows` take the place of control points on the way up, each with a curve for
/// every side.
fn sides(rows: &[Vec<NurbsCurve>], degree: usize, inner: &[f64]) -> Vec<Patch> {
    (0..rows[0].len())
        .map(|side| {
            let curves: Vec<NurbsCurve> = rows.iter().map(|row| row[side].clone()).collect();
            let surface = Nurbs::over(&curves, degree, clamped(degree, inner)).unwrap();
            Patch { surface: surface.into(), label: format!("side:{side}").into() }
        })
        .collect()
}

fn try_loft(registry: &mut Registry, rows: &[Vec<NurbsCurve>], degree: usize, inner: &[f64]) -> Result<Solid> {
    let cap = |row: &Vec<NurbsCurve>, up: V3, label: &str, rank: i32| Cap {
        plane: Flat::through(row[0].points[0], up),
        label: label.into(),
        rank,
        up: V3::ZERO,
    };
    let (first, last) = (&rows[0], &rows[rows.len() - 1]);
    sew(registry, &sides(rows, degree, inner), &[cap(first, -V3::Z, "start", -1), cap(last, V3::Z, "end", 1)])
}

fn loft(rows: &[Vec<NurbsCurve>], degree: usize, inner: &[f64]) -> Solid {
    try_loft(&mut Registry::default(), rows, degree, inner).unwrap()
}

/// Straight sides from corner to corner.
fn polygon(z: f64, corners: &[(f64, f64)]) -> Vec<NurbsCurve> {
    let at = |i: usize| v3(corners[i % corners.len()].0, corners[i % corners.len()].1, z);
    (0..corners.len()).map(|i| NurbsCurve::line(at(i), at(i + 1))).collect()
}

fn square(z: f64, r: f64, turn: f64) -> Vec<NurbsCurve> {
    let (s, c) = turn.sin_cos();
    polygon(
        z,
        &[(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)].map(|(x, y)| (r * (x * c - y * s), r * (x * s + y * c))),
    )
}

/// An arc in so many pieces that its angle goes up evenly, as Fusion has it.
fn arc(z: f64, r: f64, start: f64, sweep: f64) -> NurbsCurve {
    const PIECES: usize = 16;
    let mut out = NurbsCurve { degree: 2, knots: vec![0.0; 3], points: vec![], weights: vec![] };
    for i in 0..PIECES {
        let step = sweep / PIECES as f64;
        let piece = NurbsCurve::arc(&Frame::translation(v3(0.0, 0.0, z)), r, start + step * i as f64, step);
        out.points.extend(&piece.points[usize::from(i > 0)..]);
        out.weights.extend(&piece.weights[usize::from(i > 0)..]);
        out.knots.extend([(i + 1) as f64 / PIECES as f64; 2]);
    }
    out.knots.push(1.0);
    if sweep.abs() > TAU - 1e-9 {
        *out.points.last_mut().unwrap() = out.points[0];
    }
    out
}

/// A straight line that goes with such an arc.
fn line_with(arc: &NurbsCurve, a: V3, b: V3) -> NurbsCurve {
    let n = arc.points.len() - 1;
    NurbsCurve { points: (0..=n).map(|i| a.lerp(b, i as f64 / n as f64)).collect(), ..arc.clone() }
}

fn circle(z: f64, r: f64) -> Vec<NurbsCurve> {
    vec![arc(z, r.abs(), if r < 0.0 { 0.0 } else { PI }, TAU)]
}

fn twist() -> Solid {
    loft(&[square(0.0, 2.0, 0.0), square(3.0, 2.0, PI / 6.0)], 1, &[])
}

fn squircle() -> Solid {
    let round: Vec<NurbsCurve> = (0..4).map(|i| arc(3.0, 1.0, (0.75 + 0.5 * f64::from(i)) * PI, PI / 2.0)).collect();
    let flat = square(0.0, 2.0, 0.0).iter().zip(&round).map(|(l, a)| line_with(a, l.points[0], l.points[1])).collect();
    loft(&[flat, round], 1, &[])
}

fn vase() -> Solid {
    let rows = [(0.0, 2.0), (1.9220187, 0.8394519), (3.9220187, 0.6727852), (6.0, 1.5)];
    loft(&rows.map(|(z, r)| circle(z, r)), 3, &[])
}

#[track_caller]
fn near(a: f64, b: f64, room: f64) {
    assert!((a - b).abs() <= room, "{a} is not {b}");
}

/// Volume, area and height of the centre are as given, and the faces and edges are of these kinds.
#[track_caller]
fn is(solid: &Solid, volume: f64, area: f64, centre: V3, kinds: &str) -> Brep {
    let b = Brep::of(solid);
    let mut list: Vec<&str> = (0..b.faces.len()).map(|f| b.surface(f).kind()).collect();
    list.extend(b.edges.iter().map(Edge::kind));
    list.sort_unstable();
    let mut count: Vec<(usize, &str)> = Vec::new();
    for kind in list {
        match count.last_mut() {
            Some((n, last)) if *last == kind => *n += 1,
            _ => count.push((1, kind)),
        }
    }
    let count: Vec<String> = count.iter().map(|(n, kind)| format!("{n} {kind}")).collect();
    println!(
        "V {} ({:+.1e}) A {} ({:+.1e}) c {:.1e}",
        b.volume,
        b.volume - volume,
        b.area,
        b.area - area,
        b.centre.dist(centre)
    );
    assert_eq!(count.join(", "), kinds);
    near(b.volume, volume, FUSION);
    near(b.area, area, FUSION);
    assert!(b.centre.dist(centre) < FUSION, "{:?}", b.centre);
    b
}

#[test]
fn a_loft_between_two_sections() {
    let up = |z: f64| v3(0.0, 0.0, z);
    let b = is(&twist(), 45.85640646, 79.86897121, up(1.5), "12 Line3D, 4 NurbsSurface, 2 Plane");
    // Every section is a square, so there is a formula.
    near(b.volume, 16.0 * (2.0 + (PI / 6.0).cos()), 1e-9);
    assert!(b.bounds.max.dist(v3(2.7320508076, 2.7320508076, 3.0)) < 1e-9);
    let b = is(&squircle(), 26.34412318, 54.55139274, up(1.1339295), "4 Arc3D, 8 Line3D, 4 NurbsSurface, 2 Plane");
    assert!(b.bounds.min.dist(v3(-2.0, -2.0, 0.0)) < 1e-9);
    let one = polygon(0.0, &[(-0.5, 1.0), (-1.0, 0.0), (-2.0, -2.0), (2.0, -2.0), (0.0, 2.0)]);
    let two = polygon(3.0, &[(0.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)]);
    let b = loft(&[one, two], 1, &[]);
    is(&b, 17.5, 43.28547052, v3(-0.0095238, -0.3857143, 1.3285714), "15 Line3D, 4 NurbsSurface, 3 Plane");
}

#[test]
fn a_loft_whose_sides_are_plain() {
    let middle = v3(0.0, 0.0, 1.1785714);
    let b = is(
        &loft(&[square(0.0, 2.0, 0.0), square(3.0, 1.0, 0.0)], 1, &[]),
        28.0,
        57.94733192,
        middle,
        "12 Line3D, 6 Plane",
    );
    near(b.volume, 28.0, 1e-9);
    let b = is(
        &loft(&[circle(0.0, 2.0), circle(3.0, 1.0)], 1, &[]),
        21.99114858,
        45.51172807,
        middle,
        "2 Circle3D, 1 Cone, 2 Plane",
    );
    near(b.volume, 7.0 * PI, 1e-9);
    let b = is(
        &loft(&[circle(0.0, 1.0), circle(3.0, 1.0)], 1, &[]),
        9.42477796,
        25.13274123,
        v3(0.0, 0.0, 1.5),
        "2 Circle3D, 1 Cylinder, 2 Plane",
    );
    near(b.volume, 3.0 * PI, 1e-9);
    // To a point.
    let tip = polygon(3.0, &[(0.0, 0.0); 4]);
    let pyramid = sew(
        &mut Registry::default(),
        &sides(&[square(0.0, 2.0, 0.0), tip], 1, &[]),
        &[Cap { plane: Flat::through(V3::ZERO, V3::Z), label: "start".into(), rank: -1, up: V3::ZERO }],
    );
    is(&pyramid.unwrap(), 16.0, 44.84441020, v3(0.0, 0.0, 0.75), "8 Line3D, 5 Plane");
}

#[test]
fn a_loft_over_more_sections() {
    let rows = [(0.0, 2.0), (1.894838, 0.8414061), (3.894838, 0.6747395), (6.0, 1.5)];
    let b = loft(&rows.map(|(z, r)| square(z, r, 0.0)), 3, &[]);
    let b =
        is(&b, 39.11779895, 88.13578147, v3(0.0, 0.0, 2.5809156), "8 Line3D, 4 NurbsCurve3D, 4 NurbsSurface, 2 Plane");
    for edge in b.edges.iter().filter(|e| e.kind() == "NurbsCurve3D") {
        near(edge.length, 6.5013702, 1e-6);
    }
    let b = is(
        &vase(),
        30.74261145,
        69.22238068,
        v3(0.0, 0.0, 2.5745072),
        "2 Circle3D, 1 NurbsCurve3D, 1 NurbsSurface, 2 Plane",
    );
    near(b.edges.iter().find(|e| e.kind() == "NurbsCurve3D").unwrap().length, 6.2599623, 1e-6);
    let rows = [(0.0, 2.0), (1.3819908, 0.1020376), (3.3819908, -0.064629), (6.0, 1.5)];
    let b = loft(&rows.map(|(z, r)| circle(z, r)), 3, &[]);
    is(&b, 16.76486808, 58.04398914, v3(0.0, 0.0, 2.6914837), "2 Circle3D, 1 NurbsCurve3D, 1 NurbsSurface, 2 Plane");
    let rows = [
        (0.0, 2.0),
        (0.6271405, 1.3934626),
        (1.2938071, 1.0601293),
        (2.0, 1.0),
        (2.6347349, 0.9459551),
        (3.3271578, 1.4469831),
        (4.0, 1.5),
        (4.9867189, 1.577749),
        (5.9867189, 1.4110823),
        (7.0, 1.0),
    ];
    let (a, b) = (0.3108568, 0.5902588);
    let b = loft(&rows.map(|(z, r)| square(z, r, 0.0)), 3, &[a, a, a, b, b, b]);
    let b =
        is(&b, 50.45689081, 99.18127497, v3(0.0, 0.0, 3.4100709), "8 Line3D, 4 NurbsCurve3D, 4 NurbsSurface, 2 Plane");
    for edge in b.edges.iter().filter(|e| e.kind() == "NurbsCurve3D") {
        near(edge.length, 7.8013969, 1e-6);
    }
}
