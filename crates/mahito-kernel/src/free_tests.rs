//! Bodies with free-form faces. The numbers come from Fusion 2707.1.38 unless something else is said.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use crate::surface::Flat;
use crate::*;

/// As a part of the number. Where Fusion itself is further off, its number is not used.
const FUSION: f64 = 1e-5;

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

/// The twisted square and the vase, half as large.
pub fn lofts(registry: &mut Registry) -> [Solid; 2] {
    let rows = [(0.0, 1.0), (0.96100935, 0.41972595), (1.96100935, 0.3363926), (3.0, 0.75)];
    [
        try_loft(registry, &[square(0.0, 1.0, 0.0), square(1.5, 1.0, PI / 6.0)], 1, &[]).unwrap(),
        try_loft(registry, &rows.map(|(z, r)| circle(z, r)), 3, &[]).unwrap(),
    ]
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
    assert_eq!(count.join(", "), kinds);
    near(b.volume, volume, FUSION * volume);
    near(b.area, area, FUSION * area);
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

fn ends() -> Ends {
    Ends {
        start: "start".into(),
        end: "end".into(),
        ranks: [-1, 1],
        ways: Ways::RANKS,
        up: V3::ZERO,
        unknown: [false; 3],
    }
}

fn cuboid(min: V3, max: V3) -> Solid {
    let p = [v2(min.x, min.y), v2(max.x, min.y), v2(max.x, max.y), v2(min.x, max.y)];
    let sides = (0..4).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 4] }, format!("l{i}").into())).collect();
    prism(&mut Registry::default(), &Frame::WORLD, &Profile::new(vec![sides]), min.z, max.z, 0.0, &ends()).unwrap()
}

/// A rod along x at a height.
fn rod(z: f64, r: f64) -> Solid {
    let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, z), r), "round".into())]]);
    prism(&mut Registry::default(), &Frame::new(V3::ZERO, V3::X, V3::Y), &round, -5.0, 5.0, 0.0, &ends()).unwrap()
}

/// What is left and what is taken away make the whole.
#[track_caller]
fn adds_up(a: &Solid, b: &Solid) {
    let volume = |op: Op| Brep::of(&combine(a, b, op).unwrap()).volume;
    let (whole, other) = (Brep::of(a).volume, Brep::of(b).volume);
    let (less, common, both) = (volume(Op::Difference), volume(Op::Intersection), volume(Op::Union));
    near(less + common, whole, 1e-9 * whole);
    near(both, less + other, 1e-9 * whole);
}

#[test]
fn booleans_with_free_form_faces() {
    let (twist, squircle, vase) = (twist(), squircle(), vase());
    let check = |a: &Solid, b: &Solid, op: Op, volume: f64, area: f64, centre: [f64; 3], kinds: &str| {
        let b = combine(a, b, op).unwrap();
        is(&b, volume, area, centre.into(), kinds).volume
    };
    let hole = rod(1.5, 0.5);
    let volume = check(
        &twist,
        &hole,
        Op::Difference,
        // By an integral over the section of the rod. Fusion has 42.70788256.
        42.708096594,
        90.85059261,
        [0.0, 0.0, 1.4997849],
        "1 Cylinder, 12 Line3D, 2 NurbsCurve3D, 4 NurbsSurface, 2 Plane",
    );
    near(volume, 42.708096594, 1e-9 * volume);
    adds_up(&twist, &hole);
    let bar = cuboid(v3(0.0, -1.0, 1.0), v3(4.0, 1.0, 2.0));
    check(
        &twist,
        &bar,
        Op::Union,
        49.84500231,
        91.69350393,
        [0.2397687, 0.003594, 1.4996783],
        "22 Line3D, 2 NurbsCurve3D, 4 NurbsSurface, 7 Plane",
    );
    adds_up(&twist, &bar);
    let corner = cuboid(v3(0.0, 0.0, 1.0), v3(4.0, 4.0, 4.0));
    check(
        &twist,
        &corner,
        Op::Difference,
        38.25336823,
        80.03458375,
        [-0.1716259, -0.2081796, 1.3985472],
        "19 Line3D, 2 NurbsCurve3D, 4 NurbsSurface, 5 Plane",
    );
    adds_up(&twist, &corner);
    let slab = cuboid(v3(-1.9, -5.0, 1.0), v3(5.0, 5.0, 2.0));
    check(
        &twist,
        &slab,
        Op::Intersection,
        14.53083842,
        44.51058399,
        [0.0619076, -0.0245128, 1.4989326],
        "13 Line3D, 2 NurbsCurve3D, 4 NurbsSurface, 3 Plane",
    );
    adds_up(&twist, &slab);
    let volume = check(
        &squircle,
        &hole,
        Op::Difference,
        // The same way. Fusion has 23.99787393 and 62.24992504.
        23.995952275,
        62.250781696,
        [0.0, 0.0, 1.0994881],
        "4 Arc3D, 1 Cylinder, 8 Line3D, 2 NurbsCurve3D, 4 NurbsSurface, 2 Plane",
    );
    near(volume, 23.995952275, 1e-9 * volume);
    adds_up(&squircle, &hole);
    let half = cuboid(v3(-3.0, 0.0, -1.0), v3(3.0, 3.0, 7.0));
    let volume = check(
        &vase,
        &half,
        Op::Difference,
        // By the formulas of a revolution. Fusion has 15.37110387.
        15.371306072,
        49.608911222,
        [0.0, -0.5802705, 2.5745072],
        "2 Arc3D, 2 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 3 Plane",
    );
    near(volume, 15.371306072, 1e-9 * volume);
    adds_up(&vase, &half);
    // Without the half where the seam is not, and without the other. A face across the seam is two.
    let halves = [0.0, -3.0].map(|x| cuboid(v3(x, -3.0, -1.0), v3(x + 3.0, 3.0, 7.0)));
    let kinds = [
        "4 Arc3D, 2 Line3D, 3 NurbsCurve3D, 2 NurbsSurface, 3 Plane",
        "2 Arc3D, 2 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 3 Plane",
    ];
    for (half, kinds) in halves.iter().zip(kinds) {
        let b = is(
            &combine(&vase, half, Op::Difference).unwrap(),
            15.371306072,
            49.608911222,
            v3(if kinds.starts_with('4') { -0.5802705 } else { 0.5802705 }, 0.0, 2.5745072),
            kinds,
        );
        let free: Vec<f64> =
            (0..b.faces.len()).filter(|&f| b.surface(f).free().is_some()).map(|f| b.faces[f].area).collect();
        near(free.iter().sum(), 24.79374, 1e-4);
        near(free[0], free[free.len() - 1], 1e-9);
        // Each of the two has the seam once.
        for (e, edge) in b.edges.iter().enumerate() {
            let has = |f: u32| b.faces[f as usize].loops.iter().flatten().filter(|(i, _)| *i as usize == e).count();
            assert_eq!(edge.faces.map(has), [1, 1]);
        }
        adds_up(&vase, half);
    }
    // Put together again the side goes all the way round, and is one.
    let [near_half, far_half] = [0, 1].map(|i| combine(&vase, &halves[i], Op::Difference).unwrap());
    is(
        &combine(&near_half, &far_half, Op::Union).unwrap(),
        30.74261145,
        69.22238068,
        v3(0.0, 0.0, 2.5745072),
        "2 Circle3D, 1 NurbsCurve3D, 1 NurbsSurface, 2 Plane",
    );
    let hole = rod(3.0, 0.4);
    check(
        &vase,
        &hole,
        Op::Difference,
        // By an integral. Fusion has 29.75299505.
        29.754444342,
        73.045510539,
        [0.0, 0.0, 2.5604772],
        "2 Circle3D, 1 Cylinder, 5 NurbsCurve3D, 1 NurbsSurface, 2 Plane",
    );
    adds_up(&vase, &hole);
    let other = loft(&[square(1.0, 1.5, 0.2), square(5.0, 1.5, 0.9)], 1, &[]);
    check(
        &twist,
        &other,
        Op::Intersection,
        16.58905312,
        40.24979093,
        [0.0, 0.0, 1.9787368],
        "12 Line3D, 4 NurbsSurface, 2 Plane",
    );
    adds_up(&twist, &other);
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }

    fn within(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }

    fn one_of(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }

    fn place(&mut self, reach: f64) -> V3 {
        v3(self.within(-reach, reach), self.within(-reach, reach), self.within(-reach, reach))
    }

    fn frame(&mut self, o: V3) -> Frame {
        let (z, x) = (self.place(1.0), self.place(1.0));
        Frame::new(o, z, x)
    }

    /// A section on every row: polygons, ellipses or rounded rectangles that turn, shift and grow.
    fn loft(&mut self) -> Vec<Vec<NurbsCurve>> {
        let (kind, corners, rows) = (self.one_of(3), 3 + self.one_of(4), [2, 4][self.one_of(2)]);
        let rough: Vec<f64> = (0..corners).map(|_| self.within(0.7, 1.3)).collect();
        let mut turn = self.within(0.0, TAU);
        (0..rows)
            .map(|row| {
                turn += self.within(-0.5, 0.5) / (rows - 1) as f64;
                let z = 4.0 * row as f64 / (rows - 1) as f64 - 2.0;
                let (wide, long) = (self.within(0.8, 2.0), self.within(0.8, 2.0));
                let aside = v3(self.within(-0.4, 0.4), self.within(-0.4, 0.4), 0.0);
                let at = Frame::rotation(V3::ZERO, V3::Z, turn);
                let put = |p: V3| at.point(v3(p.x * wide, p.y * long, z)) + aside;
                let shaped = |c: NurbsCurve| NurbsCurve { points: c.points.iter().map(|p| put(*p)).collect(), ..c };
                let curves: Vec<NurbsCurve> = match kind {
                    0 => polygon(
                        0.0,
                        &(0..corners)
                            .map(|i| {
                                let (s, c) = (TAU * i as f64 / corners as f64).sin_cos();
                                (rough[i] * c, rough[i] * s)
                            })
                            .collect::<Vec<_>>(),
                    ),
                    1 => circle(0.0, 1.0),
                    _ => (0..4)
                        .flat_map(|i| {
                            let round = Frame::rotation(V3::ZERO, V3::Z, PI * 0.5 * f64::from(i));
                            let bow = NurbsCurve::arc(&Frame::translation(v3(0.6, 0.6, 0.0)), 0.4, 0.0, PI / 2.0);
                            let bow =
                                NurbsCurve { points: bow.points.iter().map(|p| round.point(*p)).collect(), ..bow };
                            let next = Frame::rotation(V3::ZERO, V3::Z, PI * 0.5 * f64::from(i + 1));
                            let (a, b) = (*bow.points.last().unwrap(), next.point(v3(1.0, 0.6, 0.0)));
                            [bow, NurbsCurve::line(a, b)]
                        })
                        .collect(),
                };
                curves.into_iter().map(shaped).collect()
            })
            .collect()
    }

    /// What the feature gets: circles or polygons above each other, the last of which can be a point, and
    /// how it leaves the ends.
    fn sections(&mut self) -> (Vec<Section>, [Leave; 2]) {
        let (corners, count, point) = ([0, 3, 4, 5, 6][self.one_of(5)], 2 + self.one_of(3), self.one_of(4) == 0);
        // Circles beside each other are only made without a condition, and with no point after them.
        let aside = if corners == 0 && count > 2 && point { 0.0 } else { 0.5 };
        let mut z = -2.0;
        let mut turn = self.within(0.0, TAU);
        let mut list: Vec<Section> = (0..count - usize::from(point))
            .map(|_| {
                let plane = Frame::translation(v3(self.within(-aside, aside), self.within(-aside, aside), z));
                z += self.within(0.8, 4.0) / (count - 1) as f64;
                turn += self.within(-0.2, 0.2);
                let r = self.within(0.7, 2.0);
                let corner = |i: usize| {
                    let (s, c) = (turn + TAU * (i % corners) as f64 / corners as f64).sin_cos();
                    v2(r * c, r * s)
                };
                let curves = match corners {
                    0 => vec![Curve::circle(v2(0.0, 0.0), r)],
                    _ => (0..corners).map(|i| Curve::Line { a: corner(i), b: corner(i + 1) }).collect(),
                };
                let named = |(i, c)| (c, format!("side:{i}").into());
                Section::Region { plane, outline: curves.into_iter().enumerate().map(named).collect() }
            })
            .collect();
        let mut leave = [Leave::Free, Leave::Free];
        if point {
            list.push(Section::Point {
                at: v3(self.within(-aside, aside), self.within(-aside, aside), z),
                normal: V3::Z,
            });
            if self.one_of(2) == 0 {
                leave[1] = Leave::Level { weight: self.within(0.4, 1.5) };
            }
        } else if count == 2 && self.one_of(2) == 0 {
            leave[self.one_of(2)] = Leave::Direction { angle: self.within(-0.9, 0.9), weight: self.within(0.4, 1.2) };
            // That takes a section like the first, larger or smaller, right above it.
            let k = self.within(0.5, 1.6);
            if let [Section::Region { plane: low, outline: first }, Section::Region { plane, outline }] = &mut list[..]
            {
                *plane = Frame::translation(v3(low.o.x, low.o.y, plane.o.z));
                let larger = |curve: &Curve| match *curve {
                    Curve::Line { a, b } => Curve::Line { a: a * k, b: b * k },
                    Curve::Arc { c, r, start, sweep } => Curve::Arc { c: c * k, r: r * k, start, sweep },
                };
                *outline = first.iter().map(|(curve, label)| (larger(curve), label.clone())).collect();
            }
        }
        (list, leave)
    }

    /// A box, a rod or a ball that is level with a side of a loft somewhere, a little in or out.
    fn grazing(&mut self, rows: &[Vec<NurbsCurve>], registry: &mut Registry) -> Result<Solid> {
        let patches = sides(rows, rows.len() - 1, &[]);
        let s = &patches[self.one_of(patches.len())].surface;
        let (u, v) = (s.range(0), s.range(1));
        let (u, v) = (self.within(u.0, u.1), self.within(v.0 + 0.1 * (v.1 - v.0), v.1 - 0.1 * (v.1 - v.0)));
        let (p, mut n) = (s.at(u, v).p, s.normal_at(u, v));
        if n.dot(p - v3(0.0, 0.0, p.z)) < 0.0 {
            n = -n;
        }
        let deep = 10.0f64.powf(self.within(-6.0, -1.5)) * [1.0, -1.0][self.one_of(2)];
        let (kind, r, way) = (self.one_of(4), self.within(0.3, 1.5), self.place(1.0));
        let at = Frame::new(p + n * (r - deep), n, way);
        match kind {
            0 => Ok(cuboid(v3(-r, -r, -r), v3(r, r, r)).moved(&at)),
            1 | 2 => {
                let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), r), "round".into())]]);
                prism(registry, &Frame::new(at.o, at.x, at.z), &round, -3.0, 3.0, 0.0, &ends())
            }
            _ => {
                let half = Profile::new(vec![vec![
                    (Curve::Arc { c: v2(0.0, 0.0), r, start: -PI / 2.0, sweep: PI }, "ball".into()),
                    (Curve::Line { a: v2(0.0, r), b: v2(0.0, -r) }, "axis".into()),
                ]]);
                revolve(registry, &at, &half, 0.0, TAU, &ends())
            }
        }
    }

    /// A box, a rod, a ball or another loft, somewhere.
    fn tool(&mut self, registry: &mut Registry) -> Result<Solid> {
        let kind = self.one_of(4);
        let o = self.place(1.8);
        let at = self.frame(o);
        match kind {
            0 => {
                let size = v3(self.within(0.4, 2.5), self.within(0.4, 2.5), self.within(0.4, 2.5));
                Ok(cuboid(-size, size).moved(&at))
            }
            1 => {
                let (r, long) = (self.within(0.2, 1.2), self.within(0.5, 5.0));
                let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), r), "round".into())]]);
                prism(registry, &at, &round, -long, long, 0.0, &ends())
            }
            2 => {
                let r = self.within(0.4, 1.6);
                let half = Profile::new(vec![vec![
                    (Curve::Arc { c: v2(0.0, 0.0), r, start: -PI / 2.0, sweep: PI }, "ball".into()),
                    (Curve::Line { a: v2(0.0, r), b: v2(0.0, -r) }, "axis".into()),
                ]]);
                revolve(registry, &at, &half, 0.0, TAU, &ends())
            }
            _ => {
                let rows = self.loft();
                Ok(try_loft(registry, &rows, rows.len() - 1, &[])?.moved(&at))
            }
        }
    }
}

/// Every edge of a body is on both its surfaces, and so is the curve it is told as.
fn edges_are_on_their_surfaces(b: &Brep) -> [f64; 2] {
    let mut worst = [0.0f64; 2];
    for (i, edge) in b.edges.iter().enumerate() {
        let on = edge.faces.map(|f| b.surface(f as usize));
        let curve = b.spline(i).unwrap();
        let (from, to) = curve.range();
        let along = (0..=60).map(|k| curve.at(from + (to - from) * f64::from(k) / 60.0));
        let off = |p: V3| on.iter().map(|s| s.dist(p).abs()).fold(0.0, |a, b| if b <= a { a } else { b });
        worst[0] = edge.points.iter().map(|p| off(*p)).fold(worst[0], f64::max);
        let bad = along.map(off).fold(0.0, |a, b| if b <= a { a } else { b });
        worst[1] = worst[1].max(bad);
    }
    worst
}

/// Which two bodies `random_body` cuts.
#[derive(Clone, Copy)]
enum Pair {
    Loose,
    Grazing,
    /// The first is what the feature makes.
    Feature,
}

/// More of the same, a range of them, and with `FROM` set to `grazing` those that graze, or to `feature`
/// those of the feature:
/// `SEEDS=0..100 cargo test --release -p mahito-kernel --lib -- --ignored --nocapture random_bodies`
#[test]
#[ignore]
fn random_bodies() {
    let seeds = std::env::var("SEEDS").unwrap_or("0..100".into());
    let (from, to) = seeds.split_once("..").unwrap();
    let pair = match std::env::var("FROM").as_deref() {
        Ok("grazing") => Pair::Grazing,
        Ok("feature") => Pair::Feature,
        _ => Pair::Loose,
    };
    for seed in from.parse::<u64>().unwrap()..to.parse().unwrap() {
        let clock = std::time::Instant::now();
        let told = std::panic::catch_unwind(|| random_body(seed, pair, &[72, 144]));
        println!("{seed}: {} T{}", told.unwrap_or_else(|_| "PANIC".into()), clock.elapsed().as_millis());
    }
}

/// Cuts a random body with another, in facets of each fineness: `ok`, or what is wrong.
fn random_body(seed: u64, pair: Pair, turns: &[usize]) -> String {
    let mut said = Vec::new();
    for &turn in turns {
        let mut dice = Dice(seed * 7919);
        let mut registry = Registry::dividing(turn);
        let mut rows = Vec::new();
        let a = if let Pair::Feature = pair {
            let (sections, leave) = dice.sections();
            loft::loft(&sections, leave, false, &ends()).and_then(|(sides, caps)| sew(&mut registry, &sides, &caps))
        } else {
            rows = dice.loft();
            try_loft(&mut registry, &rows, rows.len() - 1, &[])
        };
        let a = match a {
            Ok(a) => a,
            Err(e) => return format!("loft: {e}"),
        };
        let b = match pair {
            Pair::Grazing => dice.grazing(&rows, &mut registry),
            _ => dice.tool(&mut registry),
        };
        let b = match b {
            Ok(b) => b,
            Err(e) => return format!("tool: {e}"),
        };
        let mut volumes = vec![Brep::of(&a).volume, Brep::of(&b).volume];
        let mut worst = [0.0f64; 2];
        let mut kinds = Vec::new();
        for op in [Op::Difference, Op::Intersection, Op::Union] {
            let c = match combine(&a, &b, op) {
                Ok(c) if c.is_empty() => {
                    volumes.push(0.0);
                    continue;
                }
                Ok(c) => c,
                Err(e) => return format!("{turn} {op:?}: {e}"),
            };
            let brep = Brep::of(&c);
            let off = edges_are_on_their_surfaces(&brep);
            worst = [0, 1].map(|k| if off[k] <= worst[k] { worst[k] } else { off[k] });
            kinds.push((brep.faces.len(), brep.edges.len()));
            volumes.push(brep.volume);
            let rough = c.facet_volume();
            if (rough - brep.volume).abs() > 0.01 * brep.volume.max(1.0) {
                return format!("WRONG {turn} {op:?}: {} but the mesh has {rough}", brep.volume);
            }
        }
        let [a, b, less, common, both] = volumes[..] else { return "?".into() };
        let sums = (less + common - a).abs().max((both - less - b).abs());
        if sums > 1e-7 * a.max(b) {
            return format!("WRONG {turn}: sums off by {sums:.1e}");
        }
        if !(worst[0] < 1e-6 && worst[1] < 1e-6) {
            return format!("WRONG {turn}: points off by {:.1e}, curves by {:.1e}", worst[0], worst[1]);
        }
        said.push((common, less, kinds));
    }
    let [first, .., last] = &said[..] else { return "ok".into() };
    let off = (first.0 - last.0).abs().max((first.1 - last.1).abs());
    if off > 1e-7 * first.1.max(1.0) || off > 1e-10 && first.2 != last.2 {
        return format!("DIFFERENT by {off:.1e}: {:?} {:?}", first.2, last.2);
    }
    "ok".into()
}

#[test]
fn a_few_random_bodies() {
    // In 1094 two lines of a cut come so close that coarse facets join up the wrong ends.
    for seed in [1, 2, 5, 8, 1094] {
        assert_eq!(random_body(seed, Pair::Loose, &[72]), "ok", "seed {seed}");
    }
    // A hair more or less than touching.
    for seed in [2, 4, 7, 171, 284] {
        assert_eq!(random_body(seed, Pair::Grazing, &[72]), "ok", "seed {seed}");
    }
    for seed in [0, 3, 4, 5, 8, 10, 14, 18] {
        assert_eq!(random_body(seed, Pair::Feature, &[72]), "ok", "seed {seed}");
    }
}

/// What is above the plane through `o`.
fn half_space(o: V3, z: V3) -> Solid {
    cuboid(v3(-9.0, -9.0, 0.0), v3(9.0, 9.0, 9.0)).moved(&Frame::from_normal(o, z))
}

fn volume(solid: &Solid) -> f64 {
    Brep::of(solid).volume
}

#[test]
fn what_misses_or_only_touches_a_free_form_body() {
    let twist = twist();
    let whole = volume(&twist);
    // Next to it, in the corner of its box, on top of it, and round all of it.
    let aside = cuboid(v3(4.0, 4.0, 0.0), v3(5.0, 5.0, 1.0));
    let corner = cuboid(v3(2.3, 2.3, 0.1), v3(2.7, 2.7, 0.9));
    let top = cuboid(v3(-1.0, -1.0, 3.0), v3(1.0, 1.0, 4.0));
    for tool in [&aside, &corner, &top] {
        near(volume(&combine(&twist, tool, Op::Difference).unwrap()), whole, 1e-9);
        near(volume(&combine(&twist, tool, Op::Union).unwrap()), whole + volume(tool), 1e-9);
        assert!(combine(&twist, tool, Op::Intersection).unwrap().is_empty());
    }
    let round = cuboid(v3(-4.0, -4.0, -4.0), v3(4.0, 4.0, 4.0));
    assert!(combine(&twist, &round, Op::Difference).unwrap().is_empty());
    near(volume(&combine(&round, &twist, Op::Difference).unwrap()), 512.0 - whole, 1e-9);
}

#[test]
fn a_plane_along_straight_lines_of_a_free_form_side() {
    let twist = twist();
    let (s, c) = (PI / 6.0).sin_cos();
    let (a, b) = (v3(2.0, 2.0, 0.0), v3(2.0 * (c - s), 2.0 * (s + c), 3.0));
    // Through one of the edges, at several angles to the sides.
    for k in 0..12 {
        let turn = Frame::rotation(a, b - a, PI * (0.1 + 0.14 * f64::from(k)));
        adds_up(&twist, &half_space(a, turn.dir((b - a).any_perpendicular())));
    }
    // Through a line in the middle of a side, and level with the side at one end of it.
    let (p, q) = (v3(2.0, 0.0, 0.0), v3(2.0 * c, 2.0 * s, 3.0));
    for way in [v3(1.0, 0.3, 0.0), V3::Y] {
        adds_up(&twist, &half_space(p, (q - p).cross(way)));
    }
    adds_up(&twist, &half_space(v3(0.0, 0.0, 1.5), V3::X));
}

#[test]
fn a_free_form_body_cut_more_than_once() {
    let twist = twist();
    let hole = rod(1.5, 0.5);
    let once = combine(&twist, &hole, Op::Difference).unwrap();
    // The same again takes nothing, and a wider one leaves nothing of the first.
    near(volume(&combine(&once, &hole, Op::Difference).unwrap()), volume(&once), 1e-9);
    let wide = rod(1.5, 0.7);
    let wider = combine(&once, &wide, Op::Difference).unwrap();
    near(volume(&wider), volume(&combine(&twist, &wide, Op::Difference).unwrap()), 1e-9);
    let across = rod(1.7, 0.6).moved(&Frame::rotation(V3::ZERO, V3::Z, PI / 2.0));
    adds_up(&once, &across);
    adds_up(&combine(&once, &across, Op::Difference).unwrap(), &cuboid(V3::ZERO, v3(4.0, 4.0, 4.0)));
    // What was taken apart goes together again, with no edge left where it was cut.
    for tool in [cuboid(v3(0.0, -5.0, 1.0), v3(5.0, 5.0, 2.0)), half_space(v3(0.0, 0.0, 1.0), v3(0.2, 0.1, 1.0))] {
        let rest = combine(&twist, &tool, Op::Difference).unwrap();
        let part = combine(&twist, &tool, Op::Intersection).unwrap();
        let whole = combine(&rest, &part, Op::Union).unwrap();
        is(&whole, 45.85640646, 79.86897121, v3(0.0, 0.0, 1.5), "12 Line3D, 4 NurbsSurface, 2 Plane");
    }
}

#[test]
fn a_moved_or_mirrored_free_form_body_is_the_same() {
    let hole = combine(&vase(), &rod(3.0, 0.4), Op::Difference).unwrap();
    let was = Brep::of(&hole);
    let turned = Frame::new(v3(1.0, 2.0, 3.0), v3(0.3, 0.2, 1.0), v3(1.0, 0.5, 0.0));
    let mirror = Frame { x: -V3::X, ..Frame::translation(v3(7.0, 0.0, 0.0)) };
    for by in [turned, mirror] {
        let now = Brep::of(&hole.moved(&by));
        near(now.volume, was.volume, 1e-9);
        near(now.area, was.area, 1e-9);
        assert!(now.centre.dist(by.point(was.centre)) < 1e-9);
        assert_eq!((now.faces.len(), now.edges.len()), (was.faces.len(), was.edges.len()));
        adds_up(&hole.moved(&by), &cuboid(V3::ZERO, v3(3.0, 3.0, 7.0)));
    }
}

#[test]
fn blends_and_shells_with_free_form_faces() {
    let bar = cuboid(v3(0.0, -1.0, 1.0), v3(4.0, 1.0, 2.0));
    let solid = combine(&twist(), &bar, Op::Union).unwrap();
    let b = Brep::of(&solid);
    let free = |f: u32| b.surface(f as usize).free().is_some();
    // The upright edges at the end of the bar, away from the free-form sides.
    let picks: Vec<u32> = (0..b.edges.len() as u32)
        .filter(|&e| {
            let p = &b.edges[e as usize].points;
            p.iter().all(|p| (p.x - 4.0).abs() < 1e-9) && (p[0].z - p[p.len() - 1].z).abs() > 0.9
        })
        .collect();
    assert_eq!(picks.len(), 2);
    let round = |e: &u32| (*e, Blend::Fillet(0.3), "round".into());
    let made = blend(&mut Registry::default(), &b, &picks.iter().map(round).collect::<Vec<_>>()).unwrap();
    near(volume(&made), b.volume - 2.0 * 0.09 * (1.0 - PI / 4.0), 1e-9);
    let edge = (0..b.edges.len() as u32).find(|&e| b.edges[e as usize].faces.iter().any(|f| free(*f))).unwrap();
    let said = blend(&mut Registry::default(), &b, &[round(&edge)]).unwrap_err();
    assert_eq!(said, KernelError::Unsupported("Blending an edge of a free-form face".into()));
    let said = shell(&b, &[], 0.1).unwrap_err();
    assert_eq!(said, KernelError::Unsupported("Hollowing out a solid with a free-form face".into()));
}

/// As a thread does it. The same comes out as with a cylinder of that size, or nothing.
#[test]
fn a_cylinder_of_a_free_form_body_gets_another_radius() {
    use crate::clearance::tests::{at, rod as upright};
    let made = |body: &Solid, tool: Solid| combine(body, &tool, Op::Difference).unwrap();
    let wider = |solid: &Solid, r: f64| {
        let b = Brep::of(solid);
        let bore = (0..b.faces.len()).find(|&f| b.surface(f).kind() == "Cylinder").unwrap();
        crate::resize(&b, &[bore], r, |_| false).map(|solid| Brep::of(&solid))
    };
    let same = |got: Brep, wanted: &Solid| {
        let wanted = Brep::of(wanted);
        near(got.volume, wanted.volume, 1e-11);
        near(got.area, wanted.area, 1e-11);
        assert_eq!((got.faces.len(), got.edges.len()), (wanted.faces.len(), wanted.edges.len()));
    };
    let up = |r: f64| at(&upright(r, -1.0, 7.0), 0.3, 0.0, 0.0);
    for body in [twist(), vase()] {
        for r in [0.27, 0.33, 0.6] {
            same(wider(&made(&body, up(0.3)), r).unwrap(), &made(&body, up(r)));
        }
        same(wider(&made(&body, rod(1.5, 0.3)), 0.27).unwrap(), &made(&body, rod(1.5, 0.27)));
        assert!(wider(&made(&body, rod(1.5, 0.3)), 0.5).is_err(), "the facets round it are in the way");
    }
    // On the seam its points stay on that.
    let across = made(&vase(), rod(3.0, 0.3));
    let narrower = wider(&across, 0.27).unwrap();
    assert!(edges_are_on_their_surfaces(&narrower)[1] < 1e-6);
    same(narrower, &made(&vase(), rod(3.0, 0.27)));
    // From some radius on it comes out at the neck, where no edge is.
    let bored = made(&vase(), up(0.3));
    let mut out = 0;
    for k in 0..12 {
        let r = 0.6 + 0.01 * f64::from(k);
        let wanted = made(&vase(), up(r));
        if Brep::of(&wanted).edges.len() == 5 {
            same(wider(&bored, r).unwrap(), &wanted);
        } else {
            assert!(wider(&bored, r).is_err());
            out += 1;
        }
    }
    assert!((3..10).contains(&out), "{out}");
}

#[test]
fn distances_and_overlaps_of_free_form_bodies() {
    use crate::clearance::tests::{at, common, far};
    let plate = cuboid(v3(-6.0, -6.0, -2.0), v3(6.0, 6.0, 0.0));
    let block = cuboid(v3(-6.0, -6.0, -1.0), v3(6.0, 6.0, 2.5));
    for (body, base) in [(twist(), 16.0), (vase(), 4.0 * PI)] {
        // It stands on the plate, hangs over it, or is pressed into it a little.
        assert_eq!(common(&plate, &body), None);
        near(far(&plate, &at(&body, 0.0, 0.0, 0.3)).distance, 0.3, 1e-11);
        near(common(&plate, &at(&body, 0.0, 0.0, -0.001)).unwrap().unwrap(), 0.001 * base, 1e-6 * base);
        // It fits in the hole it makes, and in itself.
        let hole = combine(&block, &body, Op::Difference).unwrap();
        near(far(&hole, &body).distance, 0.0, 1e-12);
        assert_eq!(common(&hole, &body), None);
        let volume = Brep::of(&body).volume;
        near(common(&body, &body).unwrap().unwrap(), volume, 1e-9 * volume);
        let above = Brep::of(&combine(&body, &block, Op::Difference).unwrap()).volume;
        near(common(&block, &body).unwrap().unwrap() + above, volume, 1e-7);
    }
}

/// A full circle on every row, in as many arcs as asked: a height and a radius each.
fn round(parts: usize, rows: &[(f64, f64)]) -> Vec<Vec<NurbsCurve>> {
    let turn = TAU / parts as f64;
    let part =
        |z: f64, i: usize| NurbsCurve::arc(&Frame::translation(v3(0.0, 0.0, z)), 1.0, 0.3 + turn * i as f64, turn);
    let sized = |c: NurbsCurve, r: f64| NurbsCurve {
        points: c.points.iter().map(|p| v3(p.x * r, p.y * r, p.z)).collect(),
        ..c
    };
    rows.iter().map(|&(z, r)| (0..parts).map(|i| sized(part(z, i), r)).collect()).collect()
}

/// Its edges are where its surfaces are, and as long as they are told.
#[track_caller]
fn edges_are_right(solid: &Solid) {
    let b = Brep::of(solid);
    let [points, curves] = edges_are_on_their_surfaces(&b);
    assert!(points < 1e-9 && curves < 1e-6, "{points} {curves}");
    for (i, edge) in b.edges.iter().enumerate() {
        let curve = b.spline(i).unwrap();
        let (from, to) = curve.range();
        let along: Vec<V3> = (0..=2000).map(|k| curve.at(from + (to - from) * f64::from(k) / 2000.0)).collect();
        near(edge.length, along.windows(2).map(|w| w[0].dist(w[1])).sum(), 1e-4 * edge.length);
    }
}

/// Where two rods of the same radius meet the edge turns a corner, and there they are level.
#[test]
fn a_tee_of_equal_rods() {
    let upright = crate::clearance::tests::rod(0.5, -3.0, 3.0);
    let tee =
        combine(&combine(&rod(0.0, 0.5), &half_space(V3::ZERO, V3::X), Op::Intersection).unwrap(), &upright, Op::Union);
    edges_are_right(&tee.unwrap());
}

/// Every direction leads away from a tip, so nothing there says which one a point is in.
#[test]
fn a_loft_to_a_rounded_tip() {
    for parts in [1, 2, 4] {
        for (rows, volume) in [
            ([(0.0, 1.5), (1.0, 1.5), (2.0, 0.9), (2.0, 0.0)], 499.0 / 375.0 * 2.25 * PI),
            ([(-2.0, 0.0), (-2.0, 1.95), (2.0, 1.95), (2.0, 0.0)], 4563.0 / 1750.0 * 2.25 * PI),
        ] {
            let caps = [Cap { plane: Flat::through(V3::ZERO, -V3::Z), label: "start".into(), rank: -1, up: V3::ZERO }];
            let caps = if rows[0].1 > 0.0 { &caps[..] } else { &[] };
            let made = |turn: usize| sew(&mut Registry::dividing(turn), &sides(&round(parts, &rows), 3, &[]), caps);
            let body = made(72).unwrap();
            near(Brep::of(&body).volume, volume, 1e-8);
            near(Brep::of(&made(180).unwrap()).volume, volume, 1e-8);
            edges_are_right(&body);
            adds_up(&body, &half_space(v3(0.1, 0.05, 1.0), v3(1.0, 0.2, 0.1)));
        }
    }
}

/// The rod's round side goes through the tip, so there two corners of a cut come to one place.
#[test]
fn a_rod_that_runs_through_a_tip() {
    let start = Cap { plane: Flat::through(V3::ZERO, -V3::Z), label: "start".into(), rank: -1, up: V3::ZERO };
    let rows = [(0.0, 1.5), (1.0, 1.5), (2.0, 0.9), (2.0, 0.0)];
    let body = sew(&mut Registry::default(), &sides(&round(1, &rows), 3, &[]), &[start]).unwrap();
    for (around, down) in [(TAU * 0.375 + 0.5, PI * 0.5 + 0.1), (0.5, PI * 0.375 + 0.1)] {
        let along = v3(f64::sin(down) * f64::cos(around), f64::sin(down) * f64::sin(around), f64::cos(down));
        let frame = Frame::new(V3::Z * 2.0, along, v3(f64::cos(0.3), f64::sin(0.3), 0.0));
        let circle = Profile::new(vec![vec![(Curve::circle(v2(0.7, 0.0), 0.7), "round".into())]]);
        let rod = prism(&mut Registry::default(), &frame, &circle, -6.0, 6.0, 0.0, &ends()).unwrap();
        adds_up(&body, &rod);
        edges_are_right(&combine(&body, &rod, Op::Difference).unwrap());
    }
}

/// It goes through the corner where the side closes. Two flat facets there come to have the same corners, and
/// must not both be cut into triangles along the same line.
#[test]
fn the_mesh_closes_where_a_rod_runs_through_a_corner() {
    let body = loft(&[vec![arc(0.0, 2.0, 0.0, TAU)], vec![arc(3.0, 1.2, 0.0, TAU)]], 1, &[]);
    let along = v3(-0.19205618512371614, -0.6201956702196875, -0.7605733050774774);
    let out = v3(0.979076191798647, -0.06796921604619323, -0.19180718527501792);
    let r = 0.6605548082601742;
    let frame = Frame::new(V3::X * 2.0 + out * r, along, out);
    let circle = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), r), "round".into())]]);
    let rod = prism(&mut Registry::default(), &frame, &circle, -6.0, 6.0, 0.0, &ends()).unwrap();
    let both = Brep::of(&combine(&body, &rod, Op::Union).unwrap());
    assert!(crate::brep::closes(&both.solid.triangles()));
}

/// The next side lies on the same circle past the corner, and is still not where this one ends.
#[test]
fn sides_that_are_arcs_of_one_circle() {
    let rows = [(0.0, 2.0), (1.9220187, 0.8394519), (3.9220187, 0.6727852), (6.0, 1.5)];
    let whole = loft(&round(1, &rows), 3, &[]);
    let tools = [rod(3.0, 0.4), cuboid(v3(-0.3, -0.3, 5.0), v3(0.3, 0.3, 7.0)), half_space(v3(0.0, 0.0, 3.0), V3::Z)];
    for parts in [2, 4] {
        let body = loft(&round(parts, &rows), 3, &[]);
        near(volume(&body), volume(&whole), 1e-9);
        edges_are_right(&body);
        for tool in &tools {
            let cut = combine(&body, tool, Op::Difference).unwrap();
            near(volume(&cut), volume(&combine(&whole, tool, Op::Difference).unwrap()), 1e-8);
            edges_are_right(&cut);
        }
    }
}

/// Near where its two seams cross, a point on one is not on the other.
#[test]
fn a_ring_that_closes_both_ways() {
    let turns = |k: usize| TAU * k as f64 / 8.0;
    let mut rows: Vec<Vec<NurbsCurve>> = (0..8)
        .map(|k| {
            let (s, c) = turns(k).sin_cos();
            let at = Frame::new(v3(1.7 * c, 1.7 * s, 0.0), v3(-s, c, 0.0), v3(c, s, 0.0));
            vec![NurbsCurve::arc(&at, 0.5, 0.0, TAU)]
        })
        .collect();
    let both = rows[1][0].points.iter().zip(&rows[7][0].points).map(|(a, b)| (*a + *b) * 0.5).collect();
    rows[0][0].points = both;
    rows.push(rows[0].clone());
    let inner: Vec<f64> = (1..6).map(|k| f64::from(k) / 6.0).collect();
    let ring = |turn: usize| sew(&mut Registry::dividing(turn), &sides(&rows, 3, &inner), &[]).unwrap();
    near(volume(&ring(72)), volume(&ring(180)), 1e-9);
    edges_are_right(&ring(72));
    let cut = half_space(v3(1.2, 0.0, 0.05), v3(0.3, 0.1, 1.0));
    adds_up(&ring(72), &cut);
    edges_are_right(&combine(&ring(72), &cut, Op::Difference).unwrap());
}

/// A bent pipe in four sides that go on in one another, cut by a rod that comes close to one of the edges
/// between them. A corner of the cut moves past the next point of that edge on the way to its exact place.
#[test]
fn an_edge_between_level_sides_ends_at_its_corner() {
    let at = |t: f64| {
        Frame::new(v3(1.7 * t.cos(), 1.7 * t.sin(), 0.0), v3(-t.sin(), t.cos(), 0.0), v3(t.cos(), t.sin(), 0.0))
    };
    let row = |i: u32| {
        let quarter = |j: u32| NurbsCurve::arc(&at(f64::from(i) * 2.0 / 3.0), 0.6, PI / 2.0 * f64::from(j), PI / 2.0);
        (0..4).map(quarter).collect()
    };
    let cap = |t: f64, rank: i32| {
        let frame = at(t);
        Cap {
            plane: Flat::through(frame.o, frame.z * f64::from(rank)),
            label: format!("cap{rank}").into(),
            rank,
            up: V3::ZERO,
        }
    };
    let rows: Vec<Vec<NurbsCurve>> = (0..4).map(row).collect();
    let pipe = sew(&mut Registry::default(), &sides(&rows, 3, &[]), &[cap(0.0, -1), cap(2.0, 1)]).unwrap();
    let along = v3(-0.3, 0.2, 0.2);
    let frame = Frame::new(v3(1.7, 1.1, 0.6) - along.unit() * 4.0, along, v3(0.1, 1.0, 0.0));
    let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), 0.5), "round".into())]]);
    let rod = prism(&mut Registry::default(), &frame, &round, 0.0, 8.0, 0.0, &ends()).unwrap();
    edges_are_right(&combine(&pipe, &rod, Op::Difference).unwrap());
}

/// The corner of a square that comes in as it goes up: on the way the straight edge there turns from one that
/// stands out into one that lies in.
#[test]
fn a_straight_edge_that_turns_inside_out() {
    let top = polygon(3.0, &[(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-0.4, -0.4)]);
    let body = loft(&[square(0.0, 1.0, 0.0), top], 1, &[]);
    let hole = cuboid(v3(-0.8, -2.0, 1.0), v3(-0.6, 0.0, 1.4));
    adds_up(&body, &hole);
    let cut = combine(&body, &hole, Op::Difference).unwrap();
    assert!(crate::brep::holds_true(&cut));
    // But not if it goes back on its way.
    let on = |p: &V3| p.dist(v3(1.0, 1.0, 0.0).lerp(v3(-0.4, -0.4, 3.0), p.z / 3.0)) < 1e-9;
    let mut along: Vec<usize> = (0..cut.points.len()).filter(|&i| on(&cut.points[i])).collect();
    along.sort_by(|&i, &j| cut.points[i].z.total_cmp(&cut.points[j].z));
    let mut turned = cut.clone();
    turned.points.swap(along[2], along[3]);
    assert!(!crate::brep::holds_true(&turned));
}

/// A plane that almost touches a torus from within cuts it in two rings that come within a hair of each
/// other. A curve through the points of the one must not go round the other as well.
#[test]
fn a_curve_does_not_go_over_to_another_piece() {
    let round = Curve::Arc { c: v2(2.0, 0.0), r: 0.8, start: -PI, sweep: TAU };
    let profile = Profile::new(vec![vec![(round, "round".into())]]);
    let torus = revolve(&mut Registry::default(), &Frame::WORLD, &profile, 0.0, TAU, &ends()).unwrap();
    let way = v3(f64::cos(0.0145), f64::sin(0.0145), 0.0);
    let b = Brep::of(&combine(&torus, &half_space(way * 1.1997, way), Op::Difference).unwrap());
    for (i, edge) in b.edges.iter().enumerate() {
        let curve = b.spline(i).unwrap();
        let (from, to) = curve.range();
        let along: Vec<V3> = (0..=2000).map(|k| curve.at(from + (to - from) * f64::from(k) / 2000.0)).collect();
        near(along.windows(2).map(|w| w[0].dist(w[1])).sum(), edge.length, 0.02 * edge.length);
    }
}

/// Turned, the points on its circles are at other angles than those of a rod.
#[test]
fn a_turned_body_and_a_rod_as_wide_share_their_edge() {
    for parts in [1, 4] {
        let rows = [(0.0, 2.0), (1.9, 0.84), (3.9, 0.67), (6.0, 1.5)];
        let vase = loft(&round(parts, &rows), 3, &[]).moved(&Frame::rotation(V3::ZERO, V3::Z, 0.3));
        let circle = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), 1.5), "round".into())]]);
        let post = prism(&mut Registry::default(), &Frame::WORLD, &circle, 6.0, 7.0, 0.0, &ends()).unwrap();
        let both = combine(&vase, &post, Op::Union).unwrap();
        let b = Brep::of(&both);
        assert_eq!(b.faces.len(), parts + 3);
        near(b.volume, volume(&vase) + 2.25 * PI, 1e-9);
        edges_are_right(&both);
    }
}

/// Most of such a side is in a small part of its parameters.
#[test]
fn a_side_with_uneven_weights() {
    let row = |z: f64, k: f64| {
        let p = |x: f64, y: f64| v3(x * k, y * k, z);
        let corner = vec![p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)];
        let bow = NurbsCurve::new(2, clamped(2, &[]), corner, vec![1.0, 200.0, 1.0]).unwrap();
        vec![bow, NurbsCurve::line(p(0.0, 1.0), p(-1.0, -1.0)), NurbsCurve::line(p(-1.0, -1.0), p(1.0, 0.0))]
    };
    let body = loft(&[row(0.0, 1.0), row(2.0, 1.3)], 1, &[]);
    // A triangle, and what the bow, a hyperbola, takes of the one round its corner. Every section is the
    // same, 1 to 1.3 times as large.
    let (w, root) = (200.0f64, f64::sqrt(200.0 * 200.0 - 1.0));
    let bow = 0.5 * w / (root * root) * (w - w.acosh() / root);
    near(volume(&body), (1.5 + bow) * 2.0 * (1.0 + 1.3 + 1.3 * 1.3) / 3.0, 1e-9);
    adds_up(&body, &cuboid(v3(0.8, 0.7, 0.5), v3(2.0, 2.0, 3.0)));
}

/// Weights whose products are past what numbers hold.
#[test]
fn a_face_that_cannot_be_measured() {
    let mut body = twist();
    let face = body.faces.iter_mut().find(|f| f.surface.free().is_some()).unwrap();
    let line = |z: f64| NurbsCurve { weights: vec![1.0, 1e200], ..NurbsCurve::line(v3(2.0, -2.0, z), v3(2.0, 2.0, z)) };
    face.surface = Surface::Free(Arc::new(Nurbs::over(&[line(0.0), line(3.0)], 1, clamped(1, &[])).unwrap()));
    let said = Brep::of(&body).check_measures().unwrap_err();
    assert_eq!(said, KernelError::Unsupported("A face too uneven to be measured".into()));
}

/// A plane that is only just not level with the sections of a loft does not follow one of its curves.
#[test]
fn a_cut_almost_along_a_section() {
    let oval = |z: f64, wide: f64, long: f64| {
        let round = arc(z, 1.0, PI, TAU);
        let points = round.points.iter().map(|p| v3(p.x * wide, p.y * long, p.z)).collect();
        vec![NurbsCurve { points, ..round }]
    };
    let body = loft(&[oval(0.0, 1.5, 2.0), oval(10.0, 1.0, 3.0)], 1, &[]);
    for lean in [0.0, 4e-7, 1.6e-6, 1e-4] {
        edges_are_right(&combine(&body, &half_space(v3(0.0, 0.0, 5.0), v3(0.0, lean, 1.0)), Op::Difference).unwrap());
    }
}

/// As it is between two spans of a side.
#[test]
fn a_corner_where_a_side_closes_is_refused() {
    let drop = |z: f64, k: f64| {
        let p = [(1.5, 0.0), (0.5, 1.2), (-1.0, 1.0), (-1.0, -1.0), (0.5, -1.2), (1.5, 0.0)];
        let points = p.map(|(x, y)| v3(x * k, y * k, z)).to_vec();
        vec![NurbsCurve::new(3, clamped(3, &[1.0 / 3.0, 2.0 / 3.0]), points, vec![1.0; 6]).unwrap()]
    };
    let said = try_loft(&mut Registry::default(), &[drop(0.0, 1.0), drop(2.0, 0.7)], 1, &[]).unwrap_err();
    assert_eq!(said, KernelError::Unsupported("A side with a crease in it".into()));
}

/// So near that facets have to be split there, which must not fold those of the rod.
#[test]
fn a_rod_beside_a_free_form_body() {
    let oval = |z: f64, wide: f64, long: f64| {
        let round = NurbsCurve::arc(&Frame::translation(v3(0.0, 0.0, z)), 1.0, 0.0, TAU);
        let points = round.points.iter().map(|p| v3(p.x * wide, p.y * long, p.z)).collect();
        vec![NurbsCurve { points, ..round }]
    };
    let rows = [oval(-2.0, 1.5, 0.9), oval(2.0, 1.0, 0.6)];
    let body = loft(&rows, 1, &[]);
    let side = &sides(&rows, 1, &[])[0].surface;
    let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), 0.3), "round".into())]]);
    for (gap, u, v, turn) in
        [(1.05e-3, 0.57, 0.571, 2.603), (2.69e-4, 0.536, 0.558, 0.708), (3.36e-5, 0.386, 0.612, 1.155)]
    {
        let (p, n) = (side.at(u, v).p, side.normal_at(u, v));
        let level = n.cross(V3::Z).unit();
        let along = level * f64::cos(turn) + n.cross(level) * f64::sin(turn);
        let at = Frame::new(p + n * (0.3 + gap), along, n);
        let rod = prism(&mut Registry::default(), &at, &round, -4.0, 4.0, 0.0, &ends()).unwrap();
        near(volume(&combine(&body, &rod, Op::Union).unwrap()), volume(&body) + volume(&rod), 1e-9);
    }
}
