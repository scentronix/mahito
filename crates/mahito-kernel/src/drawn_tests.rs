//! Bodies from profiles with ellipses and splines round them. The numbers come from Fusion 2707.1.38 unless
//! something else is said.

use std::f64::consts::{PI, TAU};

use crate::curves::{Drawn, Oval, Stretch};
use crate::*;

fn ends() -> Ends {
    Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO }
}

fn oval(x: f64, y: f64, major: V2, minor: f64, start: f64, sweep: f64) -> Stretch {
    whole(Drawn::Oval(Oval { c: v2(x, y), major, minor, start, sweep }))
}

fn whole(curve: Drawn) -> Stretch {
    Stretch { curve, from: 0.0, to: 1.0 }
}

fn fitted(points: &[(f64, f64)], closed: bool) -> Drawn {
    let points = points.iter().map(|(x, y)| v2(*x, *y)).collect();
    Drawn::Spline(Fitted::new(points, closed).curve().unwrap())
}

const WAVE: [(f64, f64); 4] = [(0.0, 2.0), (1.0, 3.0), (4.0, 2.0), (6.0, 3.5)];
const BLOB: [(f64, f64); 4] = [(0.0, 0.0), (3.0, 1.0), (4.0, 4.0), (1.0, 3.0)];

/// Curves from end to end, closed by straight lines through more corners.
fn round(first: Vec<Stretch>, corners: &[(f64, f64)]) -> Profile {
    let mut at = first[first.len() - 1].end();
    let start = first[0].start();
    let mut out: Vec<(Stretch, Label)> =
        first.into_iter().enumerate().map(|(i, c)| (c, format!("curve{i}").as_str().into())).collect();
    for p in corners.iter().map(|(x, y)| v2(*x, *y)).chain([start]) {
        if p.dist(at) > 1e-9 {
            out.push((Curve::Line { a: at, b: p }.into(), format!("line{}", out.len()).as_str().into()));
        }
        at = p;
    }
    Profile::new(vec![out])
}

fn polygon(corners: &[(f64, f64)]) -> Profile {
    let [a, b] = [corners[0], corners[1]].map(|(x, y)| v2(x, y));
    round(vec![Curve::Line { a, b }.into()], &corners[2..])
}

fn up(profile: &Profile, height: f64) -> Solid {
    prism(&mut Registry::default(), &Frame::WORLD, profile, 0.0, height, 0.0, &ends()).unwrap()
}

/// Round the x axis, beginning in the plane of the profile.
fn about_x(profile: &Profile, sweep: f64) -> Result<Solid> {
    let axis = Frame { o: V3::ZERO, x: V3::Y, y: V3::Z, z: V3::X };
    revolve(&mut Registry::default(), &axis, &profile.mapped(|p| v2(p.y, p.x), true), 0.0, sweep, &ends())
}

/// Volume and area are as given but for `room` of them, and the faces and edges are of these kinds.
#[track_caller]
fn is(solid: &Solid, volume: f64, area: f64, room: f64, kinds: &str) -> Brep {
    let b = Brep::of(solid);
    let mut list: Vec<&str> = (0..b.faces.len()).map(|f| b.surface(f).kind()).collect();
    list.extend(b.edges.iter().map(Edge::kind));
    list.sort_unstable();
    let count: Vec<String> = list.chunk_by(|a, b| a == b).map(|c| format!("{} {}", c.len(), c[0])).collect();
    assert_eq!(count.join(", "), kinds);
    assert!((b.volume - volume).abs() < room * volume, "{} is not {volume}", b.volume);
    assert!((b.area - area).abs() < room * area, "{} is not {area}", b.area);
    b
}

#[test]
fn an_ellipse_goes_up_as_an_elliptical_cylinder() {
    let kinds = "2 Ellipse3D, 1 EllipticalCylinder, 2 Plane";
    let b = is(
        &up(&round(vec![oval(0.0, 0.0, v2(3.0, 0.0), 1.5, 0.0, TAU)], &[]), 2.0),
        28.274333882,
        57.339678558,
        1e-9,
        kinds,
    );
    assert!(b.edges.iter().all(|e| (e.length - 14.532672331).abs() < 1e-7), "{:?}", b.edges);
    // The same one, drawn from its other axis and the other way round.
    is(
        &up(&round(vec![oval(0.0, 0.0, v2(0.0, 1.5), -3.0, 0.4, TAU)], &[]), 2.0),
        28.274333882,
        57.339678558,
        1e-9,
        kinds,
    );
    let round_one = up(&round(vec![oval(1.0, 0.0, v2(0.0, 2.0), 2.0, 0.0, TAU)], &[]), 2.0);
    is(&round_one, PI * 8.0, PI * 16.0, 1e-12, "2 Circle3D, 1 Cylinder, 2 Plane");
}

#[test]
fn an_elliptical_arc_goes_up() {
    let arc = oval(0.0, 4.0, v2(3.0, 0.0), 1.5, 0.4, 1.8);
    let kinds = "2 EllipticalArc3D, 1 EllipticalCylinder, 4 Line3D, 3 Plane";
    let b = is(&up(&round(vec![arc], &[]), 2.0), 3.717685661, 22.435813759, 1e-9, kinds);
    let long = b.edges.iter().find(|e| e.kind() == "EllipticalArc3D").unwrap().length;
    assert!((long - 4.786957407).abs() < 1e-7, "{long}");
}

#[test]
fn splines_go_up() {
    let wave = round(vec![whole(fitted(&WAVE, false))], &[(6.0, 0.0), (0.0, 0.0)]);
    is(&up(&wave, 2.0), 29.965519411, 67.960550616, 2e-5, "10 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 5 Plane");
    let blob = round(vec![whole(fitted(&BLOB, true))], &[]);
    is(&up(&blob, 2.0), 25.046420876, 52.411875484, 2e-5, "1 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 2 Plane");
    let points = [(0.0, 0.0), (2.0, 3.0), (5.0, 2.0), (4.0, -2.0), (0.0, 0.0)].map(|(x, y)| v3(x, y, 0.0));
    let knots = vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0];
    let drop = Drawn::Spline(NurbsCurve::new(3, knots, points.to_vec(), vec![1.0; 5]).unwrap());
    let drop = round(vec![whole(drop)], &[]);
    is(&up(&drop, 2.0), 17.85, 40.367885285, 2e-5, "1 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 2 Plane");
}

#[test]
fn ellipses_and_splines_turn_about_an_axis() {
    let ring = round(vec![oval(0.0, 4.0, v2(3.0, 0.0), 1.5, 0.0, TAU)], &[]);
    let quarter = about_x(&ring, PI / 2.0).unwrap();
    is(&quarter, 88.82643961, 119.585807189, 1e-9, "1 Arc3D, 2 Ellipse3D, 1 NurbsSurface, 2 Plane");
    // By Pappus.
    let (area, long) = (PI * 4.5, 14.532672331);
    is(
        &about_x(&ring, TAU).unwrap(),
        TAU * 4.0 * area,
        TAU * 4.0 * long,
        1e-9,
        "1 Circle3D, 1 Ellipse3D, 1 NurbsSurface",
    );
    let wave = round(vec![whole(fitted(&WAVE, false))], &[(6.0, 1.0), (0.0, 1.0)]);
    is(
        &about_x(&wave, PI / 2.0).unwrap(),
        25.356638879,
        68.35294689,
        2e-5,
        "4 Arc3D, 1 Cylinder, 6 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 4 Plane",
    );
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    /// Others for each turn, and nothing like those of the one before.
    fn new(kind: u32, turn: u64) -> Dice {
        let mut dice = Dice((u64::from(kind) << 32 | turn).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        dice.next(0.0, 1.0);
        dice.0 ^= dice.0 >> 29;
        dice
    }

    fn next(&mut self, low: f64, high: f64) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        low + (high - low) * ((self.0 >> 33) as f64 / (1u64 << 31) as f64)
    }

    fn profile(&mut self) -> Profile {
        let (x, y) = (self.next(-1.0, 1.0), self.next(-1.0, 1.0));
        let turn = self.next(0.0, TAU);
        let way = |a: f64, r: f64| v2(x + r * (a + turn).cos(), y + r * (a + turn).sin());
        let kind = self.next(0.0, 4.0) as usize;
        let major = v2(turn.cos(), turn.sin()) * self.next(0.8, 2.0);
        let minor = self.next(0.3, 1.0);
        match kind {
            0 => round(vec![oval(x, y, major, minor, 0.0, TAU)], &[]),
            1 => round(vec![oval(x, y, major, minor, self.next(0.0, 3.0), self.next(2.0, 5.0))], &[]),
            _ => {
                let n = self.next(4.0, 7.0) as usize;
                let points: Vec<(f64, f64)> =
                    (0..n).map(|i| way(TAU * i as f64 / n as f64, self.next(0.7, 1.8))).map(|p| (p.x, p.y)).collect();
                round(vec![whole(fitted(&points, kind == 2))], &[])
            }
        }
    }

    fn solid(&mut self, registry: &mut Registry) -> Solid {
        let profile = self.profile();
        let kind = self.next(0.0, 5.0) as usize;
        if kind == 0 {
            let axis = Frame { o: v3(-3.0, 0.0, 0.0), ..Frame::WORLD };
            let sweep = self.next(1.0, 5.0);
            return revolve(
                registry,
                &axis,
                &profile.mapped(|p| p + v2(3.0, 0.0), false),
                -0.5 * sweep,
                sweep,
                &ends(),
            )
            .unwrap();
        }
        let lean = v3(self.next(-1.0, 1.0), self.next(-1.0, 1.0), self.next(0.2, 1.0));
        let plane = if kind < 3 { Frame::WORLD } else { Frame::from_normal(V3::ZERO, lean) };
        let low = self.next(-2.0, 0.0);
        prism(registry, &plane, &profile, low, low + self.next(0.5, 3.0), 0.0, &ends()).unwrap()
    }
}

/// Pairs that cross any which way: what they have together and in common is what they have by themselves.
#[test]
fn any_two_of_them_add_up() {
    let mut refused = Vec::new();
    for seed in 0..60 {
        let mut dice = Dice(seed * 7919 + 13);
        let mut registry = Registry::default();
        let (a, b) = loop {
            registry.stale = false;
            let again = dice.0;
            let pair = (dice.solid(&mut registry), dice.solid(&mut registry));
            if !registry.stale {
                break pair;
            }
            dice.0 = again;
        };
        let made = [Op::Union, Op::Intersection, Op::Difference].map(|op| combine(&a, &b, op));
        let [Ok(joined), Ok(common), Ok(left)] = made else {
            let mut refusals = made.iter().filter_map(|m| m.as_ref().err());
            assert!(refusals.all(|e| matches!(e, KernelError::Unsupported(_))), "{seed}: {made:?}");
            refused.push(seed);
            continue;
        };
        let [a, b, joined, common, left] = [&a, &b, &joined, &common, &left].map(volume);
        let near = |p: f64, q: f64| (p - q).abs() < 1e-7 * (a + b);
        assert!(near(joined + common, a + b) && near(left + common, a), "{seed}: {a} {b} {joined} {common} {left}");
    }
    // There a side is only just touched.
    assert_eq!(refused, [19]);
}

fn volume(solid: &Solid) -> f64 {
    if solid.facets.is_empty() { 0.0 } else { Brep::of(solid).volume }
}

/// Bodies whose curved sides are the same for a part, or that stand on each other.
#[test]
fn sides_from_the_same_curve_fit_each_other() {
    #[track_caller]
    fn holds(name: &str, made: Result<Solid>, wanted: f64) {
        let made = volume(&made.unwrap_or_else(|e| panic!("{name}: {e:?}")));
        assert!((made - wanted).abs() < 1e-7 * wanted.max(1.0), "{name}: {made} is not {wanted}");
    }
    let up = |r: &mut Registry, p: &Profile, low: f64, high: f64| {
        prism(r, &Frame::WORLD, p, low, high, 0.0, &ends()).unwrap()
    };
    let wave = fitted(&WAVE, false);
    let below = round(vec![whole(wave.clone())], &[(6.0, 0.0), (0.0, 0.0)]);
    for (name, p) in [
        ("a closed spline", &round(vec![whole(fitted(&BLOB, true))], &[])),
        ("an ellipse", &round(vec![oval(2.0, 2.0, v2(1.0, 1.0), 0.6, 0.0, TAU)], &[])),
        ("an arc", &round(vec![oval(2.0, 2.0, v2(2.0, 1.0), 0.9, 0.3, 2.0)], &[])),
        ("a spline", &below),
    ] {
        let (r, a) = (&mut Registry::default(), p.area());
        let [low, mid, high] = [0.0, 1.0, 2.0].map(|z| up(r, p, z, z + 2.0));
        holds(name, combine(&low, &mid, Op::Union), 3.0 * a);
        holds(name, combine(&low, &high, Op::Union), 4.0 * a);
        holds(name, combine(&low, &mid, Op::Intersection), a);
        holds(name, combine(&low, &mid, Op::Difference), a);
        let plate = polygon(&[(-3.0, -3.0), (8.0, -3.0), (8.0, 8.0), (-3.0, 8.0)]);
        let plate = up(r, &plate, -1.0, 0.0);
        holds(name, combine(&plate, &low, Op::Union), 121.0 + 2.0 * a);
        let pocket = combine(&plate, &up(r, p, -0.4, 0.0), Op::Difference).unwrap();
        holds(name, Ok(pocket.clone()), 121.0 - 0.4 * a);
        holds(name, combine(&pocket, &up(r, p, -1.0, 0.0), Op::Difference), 121.0 - a);
        let half = polygon(&[(-3.0, -3.0), (2.2, -3.0), (2.2, 8.0), (-3.0, 8.0)]);
        let half = combine(&low, &up(r, &half, -2.0, 3.0), Op::Difference).unwrap();
        holds(name, combine(&half, &low, Op::Union), 2.0 * a);
    }

    // On either side of one spline, and on parts of it.
    let r = &mut Registry::default();
    let above = round(vec![whole(wave.clone())], &[(6.0, 5.0), (0.0, 5.0)]);
    let part = |from: f64, to: f64| {
        let part = Stretch { curve: wave.clone(), from, to };
        let (p, q) = (part.start(), part.end());
        round(vec![part], &[(q.x, 0.0), (p.x, 0.0)])
    };
    let parts = [part(0.0, 0.6), part(0.6, 1.0), part(0.3, 1.0)];
    // Each is divided where another one ends once that has been seen.
    parts.iter().for_each(|p| drop(up(r, p, 0.0, 1.0)));
    r.stale = false;
    let [first, rest, over] = parts.map(|p| up(r, &p, 0.0, 2.0));
    let (one, other, higher) = (up(r, &below, 0.0, 2.0), up(r, &above, 0.0, 2.0), up(r, &above, 0.0, 3.0));
    assert!(!r.stale);
    holds("both sides", combine(&one, &other, Op::Union), 60.0);
    holds("a step", combine(&one, &higher, Op::Union), 2.0 * below.area() + 3.0 * above.area());
    holds("nothing in common", combine(&one, &other, Op::Intersection), 0.0);
    holds("end to end", combine(&first, &rest, Op::Union), 2.0 * below.area());
    holds("over each other", combine(&first, &over, Op::Union), 2.0 * below.area());
    // From a plane of its own, on top.
    let r = &mut Registry::default();
    let on = |r: &mut Registry| {
        let high = Frame::translation(V3::Z);
        (up(r, &below, 0.0, 1.0), prism(r, &high, &part(0.0, 0.44), 0.0, 1.0, 0.0, &ends()).unwrap())
    };
    drop(on(r));
    assert!(std::mem::take(&mut r.stale));
    let (low, high) = on(r);
    holds("a part on top", combine(&low, &high, Op::Union), below.area() + part(0.0, 0.44).area());
    let over = round(vec![Stretch { curve: fitted(&BLOB, true), from: 0.7, to: 1.3 }], &[]);
    holds("over the start", Ok(up(r, &over, 0.0, 2.0)), 2.0 * over.area());
}

#[test]
fn what_goes_on_from_the_same_part_of_a_spline_is_one_face() {
    let (curve, corners) = (fitted(&WAVE, false), [(6.0, 0.0), (0.0, 0.0)]);
    let wave = round(vec![whole(curve.clone())], &corners);
    // The same drawn on the back of the plane, and what is left of it up to a line across.
    let back = wave.mapped(|p| v2(p.x, -p.y), true);
    let half = Stretch { curve, from: 0.0, to: 0.5 };
    let middle = half.end().x;
    let half = round(vec![half], &[(middle, 0.0), (0.0, 0.0)]);
    let over = |profile: &Profile, plane: &Frame, from: f64, to: f64| {
        prism(&mut Registry::default(), plane, profile, from, to, 0.0, &ends()).unwrap()
    };
    let up = |from: f64, to: f64| over(&wave, &Frame::WORLD, from, to);
    let one = Brep::of(&up(0.0, 1.0));
    let around = one.area - 2.0 * one.volume;
    let kinds = "10 Line3D, 2 NurbsCurve3D, 1 NurbsSurface, 5 Plane";
    for [a, b, c, d] in [[0.0, 1.0, 1.0, 2.0], [0.0, 1.0, 0.5, 2.0], [0.0, 1.0, -1.0, 0.0], [0.0, 2.0, 0.5, 1.0]] {
        let high = f64::max(b, d) - f64::min(a, c);
        let below = Frame { y: -V3::Y, z: -V3::Z, ..Frame::WORLD };
        for other in [up(c, d), over(&back, &below, -d, -c)] {
            let both = combine(&up(a, b), &other, Op::Union).unwrap();
            is(&both, one.volume * high, 2.0 * one.volume + around * high, 1e-9, kinds);
        }
    }
    let less = Brep::of(&over(&half, &Frame::WORLD, 0.0, 1.0));
    let both = combine(&up(0.0, 1.0), &over(&half, &Frame::WORLD, 1.0, 2.0), Op::Union).unwrap();
    let area = one.area + less.area - 2.0 * less.volume;
    is(&both, one.volume + less.volume, area, 1e-9, "16 Line3D, 4 NurbsCurve3D, 2 NurbsSurface, 7 Plane");
}

/// A face that closes both ways has an edge along each, from one vertex and back to it. Turned a little, the numbers
/// end in other digits, as they do on another computer.
#[test]
fn a_face_that_closes_both_ways_has_one_vertex() {
    let blob = [(55.0, 2.0), (58.0, 3.0), (59.0, 5.0), (56.0, 4.0)];
    let solids = [
        fitted(&blob, true),
        Drawn::Oval(Oval { c: v2(25.0, 4.0), major: v2(3.0, 0.0), minor: 1.5, start: 0.0, sweep: TAU }),
    ]
    .map(|curve| about_x(&round(vec![whole(curve)], &[]), TAU).unwrap());
    let mut wrong = 0;
    for solid in &solids {
        for i in 1..=10 {
            let by =
                Frame::rotation(v3(0.1 * i as f64, 0.0, 0.0), v3(1.0, 0.3, 0.2 * i as f64).unit(), 0.37 * i as f64);
            let brep = Brep::of(&std::sync::Arc::new(solid.moved(&by)));
            wrong += usize::from((brep.vertices.len(), brep.edges.len()) != (1, 2));
        }
    }
    assert_eq!(wrong, 0);
}

/// Arcs of one ellipse in a row make one face, also where one is told by its other axis. Those of two that are
/// 3e-7 cm apart do not, and neither do the halves of a spline.
#[test]
fn pieces_of_one_ellipse_are_one_side_and_those_of_a_spline_are_not() {
    let sides = |curves: Vec<Stretch>| round(curves, &[]).joined().loops[0].len();
    let from = |x: f64| oval(x, 0.0, v2(3.0, 0.0), 1.5, 0.3, 0.9);
    let (on, across) = (oval(0.0, 0.0, v2(3.0, 0.0), 1.5, 1.2, 1.3), v2(0.0, 1.5));
    assert_eq!(sides(vec![from(0.0), on.clone()]), 2);
    assert_eq!(sides(vec![from(0.0), oval(0.0, 0.0, across, 3.0, 1.2 - PI / 2.0, 1.3)]), 2);
    assert_eq!(sides(vec![from(3e-7), on]), 3);
    let halves = [0.0, PI].map(|start| oval(0.0, 0.0, v2(3.0, 0.0), 1.5, start, PI));
    assert_eq!(sides(halves.to_vec()), 1);
    is(
        &up(&round(halves.to_vec(), &[]).joined(), 2.0),
        9.0 * PI,
        57.339678558,
        1e-9,
        "2 Ellipse3D, 1 EllipticalCylinder, 2 Plane",
    );
    let half = |points: &[(f64, f64)]| whole(drawn_to(&points.iter().map(|(x, y)| v2(*x, *y)).collect::<Vec<_>>(), 3));
    let one = half(&[(0.0, 0.0), (0.5, 1.0), (1.25, 1.5), (2.0, 1.5)]);
    assert_eq!(sides(vec![one, half(&[(2.0, 1.5), (2.75, 1.5), (3.5, 1.0), (4.0, 0.0)])]), 3);
}

#[test]
fn a_spline_turned_to_both_sides_has_two_faces() {
    let oval = oval(4.0, 0.0, v2(0.0, 3.0), 1.5, 0.0, TAU);
    let blob = whole(fitted(&BLOB.map(|(x, y)| (x + 2.0, y)), true));
    for (curve, kind) in [(oval, "Ellipse3D"), (blob, "NurbsCurve3D")] {
        let profile = round(vec![curve], &[]);
        let turn =
            |start, sweep| revolve(&mut Registry::default(), &Frame::WORLD, &profile, start, sweep, &ends()).unwrap();
        let one = Brep::of(&turn(0.0, 2.0));
        let kinds = |edges: &str, faces: &str| format!("2 Arc3D, {edges} {kind}, 2 NurbsSurface{faces}");
        is(&turn(-1.2, 2.0), one.volume, one.area, 1e-9, &kinds("3", ", 2 Plane"));
        let around = one.area - 2.0 * profile.area();
        is(&turn(-PI, TAU), one.volume * PI, around * PI, 1e-9, &kinds("2", ""));
    }
}

/// The numbers for one a hundred times as long as wide are the least exact.
#[test]
fn long_and_thin_ellipses_are_measured_too() {
    for (major, minor) in [(10.0, 0.1), (3.0, 2.9999), (0.05, 0.001)] {
        let whole = up(&round(vec![oval(0.0, 0.0, v2(major, 0.0), minor, 0.0, TAU)], &[]), 2.0);
        let block = polygon(&[(0.0, 0.0), (major * 2.0, 0.0), (major * 2.0, 9.0), (0.0, 9.0)]);
        let left = combine(&whole, &up(&block, 2.0), Op::Difference).unwrap();
        for (solid, part) in [(&whole, 1.0), (&left, 0.75)] {
            let off = volume(solid) / (TAU * major * minor * part) - 1.0;
            assert!(off.abs() < 5e-9, "{major} by {minor}: {off:e}");
        }
    }
}

#[test]
fn an_ellipse_has_its_box_however_it_lies() {
    for (major, minor) in [(3.0, 2.0), (2.0, 0.5), (5.0, 0.05), (30.0, 29.9)] {
        let side = up(&round(vec![oval(0.0, 0.0, v2(major, 0.0), minor, 0.0, TAU)], &[]), 4.0);
        let half = round(vec![oval(0.0, 0.0, v2(major, 0.0), minor, 0.0, PI)], &[]);
        let ball = about_x(&half, TAU).unwrap();
        for turn in 0..24 {
            for (solid, axis, deep) in [(&side, V3::Z, 0.0), (&side, v3(1.0, 2.0, 3.0), 0.0), (&ball, V3::Y, minor)] {
                let turned = Frame::rotation(V3::ZERO, axis.unit(), f64::from(turn) * 0.13);
                let b = Brep::of(&solid.moved(&turned)).bounds;
                let [x, y, z] = [V3::X * major, V3::Y * minor, V3::Z * deep].map(|a| turned.dir(a).array());
                let up = if deep == 0.0 { turned.dir(V3::Z * 4.0).array() } else { [0.0; 3] };
                for i in 0..3 {
                    let far = x[i].hypot(y[i]).hypot(z[i]);
                    let off = (b.min.array()[i] + far - up[i].min(0.0)).abs();
                    let off = off.max((b.max.array()[i] - far - up[i].max(0.0)).abs());
                    assert!(off < 1e-9, "{major} {minor} about {axis:?} by {turn}, {i}: {off:e}");
                }
            }
        }
    }
}

/// How far the volumes of a profile's extrusion and of its turn about the y axis are off, by the curves of the
/// profile. None where one is refused.
fn off_by_its_curves(profile: &Profile, height: f64, sweep: f64) -> [Option<f64>; 2] {
    let moments = profile.curves().map(|(c, _)| c.moments());
    let (area, sum) = moments.fold((0.0, v2(0.0, 0.0)), |s, m| (s.0 + m.0, s.1 + m.1));
    let up = prism(&mut Registry::default(), &Frame::WORLD, profile, 0.0, height, 0.0, &ends());
    let axis = Frame { o: V3::ZERO, x: V3::X, y: -V3::Z, z: V3::Y };
    let turned = revolve(&mut Registry::default(), &axis, profile, 0.0, sweep, &ends());
    let off = |solid: Result<Solid>, right: f64| {
        let b = Brep::of(&solid.ok()?);
        b.check_measures().ok()?;
        // Of something tiny no more digits are right than of something larger.
        Some((b.volume - right) / right.max(1e-3))
    };
    [off(up, area * height), off(turned, sum.x * sweep)]
}

#[test]
fn thin_ones_and_those_far_from_their_axis() {
    let ring = |r: f64, a: f64, b: f64| round(vec![oval(r, 0.0, v2(0.0, a), b, 0.0, TAU)], &[]);
    let mut list = vec![ring(10.0, 0.1, 0.05), ring(10.0, 0.1, 0.0999), ring(2.0, 1.0, 0.02), ring(10.0, 0.3, 0.2)];
    let leaf = [(0.0, -1.0), (0.3, -0.4), (0.25, 0.4), (0.0, 1.0), (-0.2, 0.0)];
    for (size, r) in [(0.4, 10.0), (1.0, 40.0)] {
        list.push(round(vec![whole(fitted(&leaf.map(|(x, y)| (r + size * x, size * y)), true))], &[]));
    }
    for h in [0.02, 0.002] {
        let blade = [(0.0, 0.0), (1.0, 0.4 + h), (2.0, 0.4 + h), (3.0, 0.0), (2.0, 0.4 - h), (1.0, 0.4 - h)];
        list.push(round(vec![whole(fitted(&blade.map(|(x, y)| (x + 4.0, y)), true))], &[]));
    }
    // It begins just before the tip, and the search for a point beyond that has to get round it.
    list.push(round(vec![oval(4.0, 0.0, v2(0.16, 0.12), 0.002, 6.23, 1.25)], &[]));
    for (i, profile) in list.iter().enumerate() {
        let off = off_by_its_curves(profile, 1.0, TAU);
        assert!(off.iter().all(|off| off.is_some_and(|off| off.abs() < 1e-9)), "{i}: {off:?}");
    }
}

/// Ellipses and splines, from as wide as long to a thousandth of that, and as far as a hundred times their size from
/// the axis they turn about.
fn thin(kind: u32, dice: &mut Dice) -> ([Option<f64>; 2], f64) {
    let thin = 10f64.powf(dice.next(-3.0, 0.0));
    let (far, size) = (10f64.powf(dice.next(0.35, 2.0)), 10f64.powf(dice.next(-1.0, 0.5)));
    let way = dice.next(0.0, PI);
    let way = v2(way.cos(), way.sin());
    let place = |p: V2| (way * p.x + way.left() * p.y + v2(far, 0.0)) * size;
    let n = dice.next(5.0, 9.0) as usize;
    let curves = match kind {
        0 | 1 => {
            let (start, sweep) = if kind == 0 { (0.0, TAU) } else { (dice.next(0.0, TAU), dice.next(0.5, 5.5)) };
            vec![oval(far * size, 0.0, way * size, size * thin, start, sweep)]
        }
        2 => {
            // Out along one side and back along the other, both bent the same way.
            let bow = dice.next(-0.5, 0.5);
            let mut leaf = |a: f64| v2(a.cos(), bow * a.sin().powi(2) + thin * a.sin() * dice.next(0.6, 1.0));
            let points = (0..n).map(|i| place(leaf(TAU * i as f64 / n as f64))).collect();
            vec![whole(Drawn::Spline(Fitted::new(points, true).curve().unwrap()))]
        }
        _ => {
            let points: Vec<V2> = (0..n).map(|i| v2(i as f64 / n as f64 - 0.5, dice.next(-0.2, 0.2))).collect();
            let side = |up: f64| {
                let points = points.iter().map(|p| place(*p + v2(0.0, up))).collect();
                whole(Drawn::Spline(Fitted::new(points, false).curve().unwrap()))
            };
            let (one, two) = (side(0.0), side(thin).reversed());
            let line = Curve::Line { a: one.end(), b: two.start() }.into();
            vec![one, line, two]
        }
    };
    let sweep = if n.is_multiple_of(2) { TAU } else { dice.next(0.1, 6.0) };
    (off_by_its_curves(&round(curves, &[]), size, sweep), 3e-8)
}

/// Splines that turn sharply, as long as their profile does not cross itself. Also how far the length of the edge is
/// off.
fn sharp(kind: u32, dice: &mut Dice) -> Option<([Option<f64>; 2], f64)> {
    let n = dice.next(4.0, 8.0) as usize;
    let mut points: Vec<V2> = (0..n).map(|_| v2(dice.next(5.0, 11.0), dice.next(-3.0, 3.0))).collect();
    if kind == 3 {
        points.push(points[0]);
    }
    let curve = match kind {
        0 | 1 => Drawn::Spline(Fitted::new(points, kind == 1).curve().unwrap()),
        _ => drawn_to(&points, if n > 5 { 5 } else { 3 }),
    };
    const FINE: usize = 240;
    let at: Vec<V2> = (0..=FINE).map(|i| curve.at(i as f64 / FINE as f64)).collect();
    // The line that closes it is the last side.
    let side = |i: usize| (at[i], at[(i + 1) % at.len()]);
    let crosses = |(a, b): (V2, V2), (c, d): (V2, V2)| {
        let apart = |p: V2, q: V2, r: V2, s: V2| (q - p).cross(r - p) * (q - p).cross(s - p) >= 0.0;
        !(a.x.max(b.x) < c.x.min(d.x) || c.x.max(d.x) < a.x.min(b.x)) && !apart(a, b, c, d) && !apart(c, d, a, b)
    };
    if (0..at.len()).any(|i| (i + 2..at.len()).any(|j| crosses(side(i), side(j)))) {
        return None;
    }
    let long = curve.len();
    let profile = round(vec![whole(curve)], &[]);
    let lengths = Brep::of(&up(&profile, 1.0)).edges.into_iter().filter(|e| e.curve == EdgeCurve::Free);
    let lengths: Vec<f64> = lengths.map(|e| (e.length / long - 1.0).abs()).collect();
    assert!(lengths.len() == 2 && lengths.iter().all(|off| *off < 1e-5), "{lengths:?}");
    Some((off_by_its_curves(&profile, 1.0, PI / 2.0), 1e-9))
}

/// Makes so many of each of four kinds, which are not refused and have the volume of the curves round them.
fn each_is_right(many: usize, make: impl Fn(u32, &mut Dice) -> Option<([Option<f64>; 2], f64)> + Sync) {
    let part = |kind: u32| {
        let made = (0..).filter_map(|turn| Some((turn, make(kind, &mut Dice::new(kind, turn))?)));
        let wrong = |(_, (off, room)): &(u64, ([Option<f64>; 2], f64))| {
            !off.iter().all(|off| off.is_some_and(|off| off.abs() < *room))
        };
        made.take(many).filter(wrong).map(|(turn, (off, _))| format!("{kind}, {turn}: {off:?}")).collect::<Vec<_>>()
    };
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = (0..4).map(|kind| scope.spawn(move || part(kind))).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn random_thin_ones_are_measured_right() {
    each_is_right(8, |kind, dice| Some(thin(kind, dice)));
}

#[test]
fn splines_that_bend_sharply_are_measured_right() {
    each_is_right(50, sharp);
}

/// The same with many more of them, for when something of this has changed.
#[test]
#[ignore = "takes 200 s of CPU time"]
fn very_many_random_ones_are_measured_right() {
    each_is_right(250, sharp);
    each_is_right(250, |kind, dice| Some(thin(kind, dice)));
}

/// Through its control points, as a sketch has it.
fn drawn_to(points: &[V2], degree: usize) -> Drawn {
    let inner = points.len() - degree;
    let knots = (0..points.len() + degree + 1).map(|i| i.saturating_sub(degree).min(inner) as f64 / inner as f64);
    let points: Vec<V3> = points.iter().map(|p| v3(p.x, p.y, 0.0)).collect();
    let weights = vec![1.0; points.len()];
    Drawn::Spline(NurbsCurve::new(degree, knots.collect(), points, weights).unwrap())
}
