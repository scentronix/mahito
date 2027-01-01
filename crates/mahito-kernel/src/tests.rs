use std::f64::consts::{PI, TAU};

use crate::*;

fn label(text: &str) -> Label {
    text.into()
}

fn ends() -> Ends {
    Ends { start: label("start"), end: label("end"), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Loop {
    let p = [v2(x0, y0), v2(x1, y0), v2(x1, y1), v2(x0, y1)];
    (0..4).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 4] }, label(&format!("l{i}")))).collect()
}

fn disc(x: f64, y: f64, r: f64) -> Loop {
    vec![(Curve::circle(v2(x, y), r), label("c"))]
}

fn cuboid(min: V3, max: V3) -> Solid {
    let profile = Profile::new(vec![rect(min.x, min.y, max.x, max.y)]);
    prism(&mut Registry::default(), &Frame::WORLD, &profile, min.z, max.z, 0.0, &ends()).unwrap()
}

fn rod(registry: &mut Registry, x: f64, y: f64, r: f64, from: f64, to: f64) -> Solid {
    prism(registry, &Frame::WORLD, &Profile::new(vec![disc(x, y, r)]), from, to, 0.0, &ends()).unwrap()
}

#[track_caller]
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

/// Faces, edges, vertices.
fn counts(b: &Brep) -> (usize, usize, usize) {
    (b.faces.len(), b.edges.len(), b.vertices.len())
}

#[test]
fn a_box_measures_exactly() {
    let b = Brep::of(&cuboid(v3(1.0, 2.0, 3.0), v3(4.0, 4.0, 4.0)));
    assert_eq!(counts(&b), (6, 12, 8));
    close(b.volume, 6.0);
    close(b.area, 22.0);
    assert!(b.centre.dist(v3(2.5, 3.0, 3.5)) < 1e-12);
}

#[test]
fn a_cylinder_measures_exactly() {
    let b = Brep::of(&rod(&mut Registry::default(), 1.0, 1.0, 1.0, 0.0, 1.0));
    assert_eq!(counts(&b), (3, 2, 2));
    close(b.volume, PI);
    close(b.area, 4.0 * PI);
    assert!(b.centre.dist(v3(1.0, 1.0, 0.5)) < 1e-10);
    assert_eq!(b.edges[0].kind(), "Circle3D");
    close(b.edges[0].length, TAU);
    assert!(b.bounds.min.dist(v3(0.0, 0.0, 0.0)) < 1e-12);
}

#[test]
fn revolutions_measure_exactly() {
    let mut registry = Registry::default();
    let ball = Profile::new(vec![vec![
        (Curve::Arc { c: v2(0.0, 0.0), r: 1.0, start: -PI / 2.0, sweep: PI }, label("arc")),
        (Curve::Line { a: v2(0.0, 1.0), b: v2(0.0, -1.0) }, label("axis")),
    ]]);
    let b = Brep::of(&revolve(&mut registry, &Frame::WORLD, &ball, 0.0, TAU, &ends()).unwrap());
    assert_eq!(counts(&b), (1, 0, 0));
    close(b.volume, 4.0 / 3.0 * PI);
    close(b.area, 4.0 * PI);

    let ring = Profile::new(vec![disc(3.0, 1.0, 0.5)]);
    let b = Brep::of(&revolve(&mut registry, &Frame::WORLD, &ring, 0.0, TAU, &ends()).unwrap());
    assert_eq!(counts(&b), (1, 0, 0));
    close(b.volume, 2.0 * PI * PI * 3.0 * 0.25);
    close(b.area, 4.0 * PI * PI * 3.0 * 0.5);

    let tri = Profile::new(vec![vec![
        (Curve::Line { a: v2(0.0, 0.0), b: v2(2.0, 0.0) }, label("base")),
        (Curve::Line { a: v2(2.0, 0.0), b: v2(0.0, 3.0) }, label("side")),
        (Curve::Line { a: v2(0.0, 3.0), b: v2(0.0, 0.0) }, label("axis")),
    ]]);
    let b = Brep::of(&revolve(&mut registry, &Frame::WORLD, &tri, 0.0, TAU, &ends()).unwrap());
    assert_eq!(counts(&b).0, 2);
    close(b.volume, 4.0 * PI);
    close(b.area, 4.0 * PI + PI * 2.0 * 13f64.sqrt());

    let quarter = Profile::new(vec![rect(1.0, 0.0, 2.0, 1.0)]);
    let b = Brep::of(&revolve(&mut registry, &Frame::WORLD, &quarter, 0.0, PI / 2.0, &ends()).unwrap());
    assert_eq!(counts(&b), (6, 12, 8));
    close(b.volume, 0.75 * PI);
}

/// The kinds of the edges between the slope of a cone and a plane that cuts it.
fn cone_cut_by(cut: &Solid) -> Vec<&'static str> {
    let slope = Profile::new(vec![vec![
        (Curve::Line { a: v2(0.0, 0.0), b: v2(1.5, 0.0) }, label("base")),
        (Curve::Line { a: v2(1.5, 0.0), b: v2(0.4, 2.0) }, label("slope")),
        (Curve::Line { a: v2(0.4, 2.0), b: v2(0.0, 2.0) }, label("top")),
        (Curve::Line { a: v2(0.0, 2.0), b: v2(0.0, 0.0) }, label("axis")),
    ]]);
    let cone = revolve(&mut Registry::default(), &Frame::WORLD, &slope, 0.0, TAU, &ends()).unwrap();
    let b = Brep::of(&combine(&cone, cut, Op::Difference).unwrap());
    let own = |f: &u32| ["slope", "base", "top"].contains(&&**b.label(*f as usize));
    let mut kinds: Vec<_> = b.edges.iter().filter(|e| e.faces.iter().filter(|f| own(f)).count() == 1).collect();
    kinds.retain(|e| e.faces.iter().any(|f| &**b.label(*f as usize) == "slope"));
    kinds.iter().map(|e| e.kind()).collect()
}

#[test]
fn a_curve_close_to_a_circle_is_none() {
    // Along its axis a plane cuts a cone in hyperbolas, however straight or short they are.
    for off in [0.003, 0.01, 0.06, 0.3, 0.7, 1.2, 1.45, 1.49] {
        let kinds = cone_cut_by(&cuboid(v3(-5.0, -5.0, -1.0), v3(off, 5.0, 5.0)));
        assert!(!kinds.is_empty() && kinds.iter().all(|kind| *kind == "NurbsCurve3D"), "{off}: {kinds:?}");
    }
    assert_eq!(cone_cut_by(&cuboid(v3(-5.0, -5.0, -1.0), v3(0.0, 5.0, 5.0))), ["Line3D"; 2]);
    assert_eq!(cone_cut_by(&cuboid(v3(-5.0, -5.0, 1.0), v3(5.0, 5.0, 5.0))), ["Circle3D"]);
    // What is left of a circle is an arc, also when that is very little.
    for off in [0.0, 0.5, 0.94, 0.9499] {
        let kinds = cone_cut_by(&cuboid(v3(off, -5.0, 1.0), v3(5.0, 5.0, 5.0)));
        assert_eq!(kinds.iter().filter(|kind| **kind == "Arc3D").count(), 1, "{off}: {kinds:?}");
    }
}

#[test]
fn an_arc_is_one_however_it_lies() {
    let arcs = |b: &Brep| b.edges.iter().filter(|e| e.kind() == "Arc3D").count();
    let mut r = Registry::default();
    let plate = blended(&mut r, &cuboid(V3::ZERO, v3(4.0, 3.0, 1.5)), Blend::Fillet(0.5), upright);
    // At the corners the tube of this fillet reaches over its own axis.
    let domed = blended(&mut r, &plate, Blend::Fillet(0.3), |e| e.points.iter().all(|p| p.z > 1.49));
    let b = Brep::of(&domed);
    assert_eq!((b.edges.len(), arcs(&b)), (40, 20));
    // Little is left of two corners, and the cut itself is no arc.
    for off in [0.1, 0.3, 0.49, 0.499] {
        let b = Brep::of(&combine(&domed, &cuboid(v3(off, -1.0, -1.0), v3(5.0, 4.0, 3.0)), Op::Intersection).unwrap());
        let odd = b.edges.iter().filter(|e| !["Arc3D", "Line3D"].contains(&e.kind()));
        let odd: Vec<_> = odd.map(|e| e.points[0].x).collect();
        assert_eq!(odd, [off; 2]);
    }
}

/// The circle of the only edge between two kinds of surfaces: its radius, centre and length.
fn circle_between(b: &Brep, kinds: [&str; 2], centre: V3) -> (f64, f64, f64) {
    let between = |e: &&Edge| {
        let has = e.faces.map(|f| b.surface(f as usize).kind());
        (has == kinds || has == [kinds[1], kinds[0]]) && e.points.iter().all(|p| p.dist(centre) < 1.1)
    };
    let found: Vec<_> = b.edges.iter().filter(between).collect();
    match found[..] {
        [Edge { curve: EdgeCurve::Circle { frame, r, .. }, length, .. }] => (*r, frame.o.dist(centre), *length),
        _ => panic!("{:?}", found.iter().map(|e| (e.kind(), e.length)).collect::<Vec<_>>()),
    }
}

/// Where faces only touch, points on both can be far off the line they touch along.
#[test]
fn an_arc_where_faces_touch_is_exact() {
    let mut r = Registry::default();
    let post = rod(&mut r, 0.0, 0.0, 3.0, 0.0, 6.0);
    let round = blended(&mut r, &post, Blend::Fillet(2.5), |e| e.points[0].z > 5.0);
    let half = |n: V3, at: V3| {
        let square = Profile::new(vec![rect(-20.0, -20.0, 20.0, 20.0)]);
        prism(&mut Registry::default(), &Frame::from_normal(at, n), &square, 0.0, 20.0, 0.0, &ends()).unwrap()
    };
    for (turn, off) in [(4.289f64, 0.475), (0.3, 0.0), (1.0, 0.35)] {
        let n = v3(turn.cos(), turn.sin(), 0.0);
        let b = Brep::of(&combine(&round, &half(n, n * off), Op::Intersection).unwrap());
        let (radius, away, length) = circle_between(&b, ["Plane", "Torus"], v3(0.0, 0.0, 6.0));
        assert!((radius - 0.5).abs() < 1e-12 && away < 1e-12, "{turn}: {radius} {away}");
        assert!((length - 2.0 * 0.5 * f64::acos(off / 0.5)).abs() < 1e-3, "{turn}: {length}");
    }

    // A straight pipe goes on into a bend, and the end of the joint is cut off aslant.
    let turn = Profile::new(vec![disc(3.0, 0.0, 1.0)]);
    let bend = revolve(&mut r, &Frame::WORLD, &turn, 0.0, PI / 2.0, &ends()).unwrap();
    let across = Frame::new(v3(3.0, 0.0, 0.0), -V3::Y, V3::X);
    let pipe = prism(&mut r, &across, &Profile::new(vec![disc(0.0, 0.0, 1.0)]), 0.0, 2.0, 0.0, &ends()).unwrap();
    let elbow = combine(&bend, &pipe, Op::Union).unwrap();
    for n in [v3(0.9530, 0.2873, 0.0956).unit(), v3(0.1, 0.3, 1.0).unit(), v3(-0.6, 0.2, 0.3).unit()] {
        let joint = v3(3.0, 0.0, 0.0);
        let b = Brep::of(&combine(&elbow, &half(n, joint), Op::Intersection).unwrap());
        let (radius, away, length) = circle_between(&b, ["Cylinder", "Torus"], joint);
        assert!((radius - 1.0).abs() < 1e-12 && away < 1e-12 && (length - PI).abs() < 1e-2, "{radius} {away} {length}");
    }
}

#[test]
fn booleans_of_boxes() {
    let a = cuboid(v3(0.0, 0.0, 0.0), v3(3.0, 2.0, 1.0));
    let b = cuboid(v3(2.0, 1.0, 0.0), v3(5.0, 4.0, 1.5));
    let u = Brep::of(&combine(&a, &b, Op::Union).unwrap());
    assert_eq!(counts(&u), (11, 27, 18));
    close(u.volume, 18.5);
    close(Brep::of(&combine(&a, &b, Op::Intersection).unwrap()).volume, 1.0);
    close(Brep::of(&combine(&a, &b, Op::Difference).unwrap()).volume, 5.0);
    // Side by side, they become one box.
    let c = cuboid(v3(3.0, 0.0, 0.0), v3(5.0, 2.0, 1.0));
    assert_eq!(counts(&Brep::of(&combine(&a, &c, Op::Union).unwrap())), (6, 12, 8));
    // A cut right through leaves two lumps.
    let d = cuboid(v3(1.0, -1.0, 0.0), v3(1.5, 3.0, 2.0));
    let lumps = combine(&a, &d, Op::Difference).unwrap().lumps();
    assert_eq!(lumps.len(), 2);
}

#[test]
fn a_cavity_stays_with_its_solid() {
    let a = cuboid(V3::ZERO, v3(3.0, 3.0, 3.0));
    let b = cuboid(v3(1.0, 1.0, 1.0), v3(2.0, 2.0, 2.0));
    let lumps = combine(&a, &b, Op::Difference).unwrap().lumps();
    assert_eq!(lumps.len(), 1);
    close(Brep::of(&lumps[0]).volume, 26.0);
}

/// 20 m from the origin, rounding in a product of two coordinates is as large as what is measured here.
#[test]
fn small_things_far_away_measure_the_same() {
    let corner = [v2(0.0, 0.0), v2(2e-6, 0.0), v2(0.0, 5e-5)];
    let area = |x: f64, y: f64| crate::arrange::signed_area(corner.iter().map(|&p| p + v2(x, y)));
    assert!((area(-1899.0, 899.0) / area(0.0, 0.0) - 1.0).abs() < 1e-6);
    let volume = |at: V3| cuboid(at, at + v3(0.001, 0.001, 0.001)).facet_volume();
    assert!((volume(v3(1400.0, -1900.0, 700.0)) / 1e-9 - 1.0).abs() < 1e-6);
}

/// The furthest point of an edge is hardly ever a point of its facets.
#[test]
fn a_box_holds_the_bulge_of_an_edge() {
    let registry = &mut Registry::default();
    let turn = |axis: V3, degrees: f64| Frame::rotation(V3::ZERO, axis, degrees.to_radians());
    // A rod cut off along a slope of 30 degrees that looks between two of its facets.
    let (sin, cos) = 2.5f64.to_radians().sin_cos();
    let slope = cuboid(v3(-5.0, -5.0, 0.0), v3(5.0, 5.0, 5.0)).moved(&turn(v3(cos, sin, 0.0), 30.0));
    let b = Brep::of(&combine(&rod(registry, 0.0, 0.0, 1.0, -2.0, 2.0), &slope, Op::Difference).unwrap());
    assert!(b.edges.iter().any(|e| e.kind() == "Ellipse3D"));
    assert!((b.bounds.max.z - 30f64.to_radians().tan()).abs() < 1e-12, "{}", b.bounds.max.z);
    // What is left of a thin rod that stands on a thick one: lowest where it is widest.
    let thin = rod(registry, 0.0, 0.0, 0.5, 0.0, 3.0).moved(&turn(V3::Z, 2.5));
    let thick = rod(registry, 0.0, 0.0, 1.0, -3.0, 3.0).moved(&turn(V3::Y, 90.0));
    let b = Brep::of(&combine(&thin, &thick, Op::Difference).unwrap());
    assert!(b.edges.iter().any(|e| e.kind() == "NurbsCurve3D"));
    assert!((b.bounds.min.z - 0.75f64.sqrt()).abs() < 1e-12, "{}", b.bounds.min.z);
}

/// The wall between a ball and the rod it is cut out of is thinner than the height of a facet, so that
/// facets cross where the surfaces do not. There is no curve to follow there.
/// Where an edge turns just before its end, there is no point of a facet past the turn.
#[test]
fn a_box_holds_an_edge_that_turns_near_its_end() {
    let registry = &mut Registry::default();
    let half = vec![
        (Curve::Arc { c: v2(0.0, 0.0), r: 8.2, start: -PI / 2.0, sweep: PI }, label("arc")),
        (Curve::Line { a: v2(0.0, 8.2), b: v2(0.0, -8.2) }, label("axis")),
    ];
    let ball = revolve(registry, &Frame::WORLD, &Profile::new(vec![half]), 0.0, TAU, &ends()).unwrap();
    let hollow = combine(&rod(registry, 2.5715, 1.5451, 5.0, -10.0, 0.0), &ball, Op::Difference).unwrap();
    // The end is a degree past the highest point of the edge.
    let frame = Frame::translation(v3(9.592650, -10.567020, 0.0)).then(&Frame::rotation(V3::ZERO, V3::Z, 0.525344));
    let slab = cuboid(v3(-14.0, -14.0, -20.0), v3(14.0, 14.0, 20.0)).moved(&frame);
    let b = Brep::of(&combine(&hollow, &slab, Op::Difference).unwrap());
    close(b.bounds.max.z, -(8.2f64.powi(2) - (2.5715f64.hypot(1.5451) + 5.0).powi(2)).sqrt());
}

/// Across its hole a ring faces the way that its far side does, and an edge there turns more than once.
#[test]
fn the_box_of_half_a_ring_ends_at_the_cut() {
    let registry = &mut Registry::default();
    let ring = Profile::new(vec![disc(1.5, 0.0, 0.9)]);
    let ring = revolve(registry, &Frame::WORLD, &ring, 0.0, TAU, &ends()).unwrap();
    for turns in [[(V3::X, 0.15), (V3::Z, 0.04)], [(V3::Y, 0.2), (V3::X, 0.7)]] {
        let [first, second] = turns.map(|(axis, by)| Frame::rotation(V3::ZERO, axis, by));
        let slab = cuboid(v3(-5.0, -5.0, -5.0), v3(5.0, 0.0, 5.0));
        let half = combine(&ring.moved(&first.then(&second)), &slab, Op::Difference).unwrap();
        assert!(Brep::of(&half).bounds.min.y.abs() < 1e-9, "{turns:?}");
    }
}

#[test]
fn a_box_ends_where_surfaces_nearly_touch() {
    let registry = &mut Registry::default();
    let half = Profile::new(vec![vec![
        (Curve::Arc { c: v2(0.0, 0.0), r: 2.0, start: -PI / 2.0, sweep: PI }, label("arc")),
        (Curve::Line { a: v2(0.0, 2.0), b: v2(0.0, -2.0) }, label("axis")),
    ]]);
    let rod = rod(registry, 0.0, 0.0, 2.0005, -3.0, 3.0);
    for i in 0..12 {
        let (y, x) = (0.1 * f64::from(i)).sin_cos();
        let across = Frame { o: V3::ZERO, x: v3(-y, x, 0.0), y: V3::Z, z: v3(x, y, 0.0) };
        let ball = revolve(registry, &across, &half, 0.0, TAU, &ends()).unwrap();
        let Ok(left) = combine(&rod, &ball, Op::Difference) else { continue };
        let b = Brep::of(&left).bounds;
        assert!(b.min.z == -3.0 && b.max.z == 3.0, "turned {i} tenths: {b:?}");
    }
}

/// What two rods of the same size leave of one another, down to where their surfaces are one.
#[test]
fn a_crescent_is_right_or_refused() {
    let registry = &mut Registry::default();
    for (r, by) in [(1.0, 1.2e-5), (1.0, 1.5e-5), (5.0, 1.2e-5), (5.0, 1.5e-5), (5.0, 2e-5), (5.0, 3e-5), (5.0, 1e-4)] {
        let (rod, tool) = (rod(registry, 0.0, 0.0, r, 0.0, 1.0), rod(registry, by, 0.0, r, 0.0, 1.0));
        match combine(&rod, &tool, Op::Difference) {
            Ok(left) => {
                let volume = Brep::of(&left).volume;
                assert!((volume / (2.0 * r * by) - 1.0).abs() < 1e-3, "{volume} is left of {r} cm, {by} cm beside it");
            }
            Err(e) => assert!(by < 2.5e-5, "{e}: {r} cm, {by} cm beside it"),
        }
    }
}

/// The lowest point of a tilted ball or ring can be where one facet ends and the next begins.
#[test]
fn a_ball_and_a_ring_have_their_box_however_they_lie() {
    for (major, minor, tilts) in [(0.0, 2.0, 60), (1.5, 0.4, 12), (15.0, 0.1, 12), (60.0, 0.1, 12)] {
        let solid = match major {
            0.0 => crate::clearance::tests::ball(minor),
            _ => crate::clearance::tests::ring(&mut Registry::default(), major, minor),
        };
        for (axis, tilt) in [V3::Y, v3(1.0, 2.0, 3.0).unit()].into_iter().flat_map(|a| (0..tilts).map(move |i| (a, i)))
        {
            let turned = Frame::rotation(V3::ZERO, axis, f64::from(tilt) * 0.05);
            let b = Brep::of(&solid.moved(&turned)).bounds;
            let up = turned.dir(V3::Z).array();
            let far = up.map(|x| major * (1.0 - x * x).max(0.0).sqrt() + minor);
            let ends = b.min.array().map(|x| -x).into_iter().chain(b.max.array());
            let off = ends.zip(far.into_iter().chain(far)).fold(0.0, |most: f64, (x, far)| most.max((x - far).abs()));
            assert!(off < 1e-9, "{major} {minor} about {axis:?} by {tilt}: {off:e}, {b:?}");
        }
    }
}

/// The ball in a sharp corner has long facets, that lean over more than those round a circle.
#[test]
fn a_rounded_wedge_has_its_box() {
    let r = &mut Registry::default();
    for size in [1.0, 20.0 / 3.0] {
        let p = [v2(0.0, 0.0), v2(4.0, 0.0), v2(2.0, 1.0)].map(|p| p * size);
        let sides = (0..3).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 3] }, format!("l{i}").as_str().into()));
        let outline = Profile::new(vec![sides.collect()]);
        let wedge = prism(r, &Frame::WORLD, &outline, 0.0, 2.0 * size, 0.0, &ends());
        let wedge = blended(r, &wedge.unwrap(), Blend::Fillet(0.15 * size), |_| true);
        for turn in 0..24 {
            let turned = Frame::rotation(V3::ZERO, v3(1.0, 2.0, 3.0), f64::from(turn) * PI / 12.0);
            let b = Brep::of(&wedge.moved(&turned));
            let balls = b.solid.faces.iter().filter_map(|f| match f.surface {
                Surface::Sphere { o, .. } => Some(o),
                _ => None,
            });
            let balls = Bounds::of(balls);
            let round = v3(1.0, 1.0, 1.0) * (0.15 * size);
            let off = b.bounds.min.dist(balls.min - round).max(b.bounds.max.dist(balls.max + round));
            assert!(off < 1e-9, "{size}, turned by {turn}: {off:e}");
        }
    }
}

/// Where two faces are nearer to one another than facets are to either, the facets of one go through the
/// other or stay short of it.
#[test]
fn what_is_thinner_than_a_facet_is_there() {
    let registry = &mut Registry::default();
    let half = |r: f64| {
        let arc = Curve::Arc { c: v2(0.0, 0.0), r, start: -PI / 2.0, sweep: PI };
        Profile::new(vec![vec![(arc, label("arc")), (Curve::Line { a: v2(0.0, r), b: v2(0.0, -r) }, label("axis"))]])
    };
    let (r, long) = (2.0, 3.0);
    for (gap, tilt) in [(1e-3, 0.0), (5e-4, 0.3), (2e-4, 0.8), (1e-4, 1.2)] {
        let lying = Frame::rotation(V3::ZERO, V3::Y, PI / 2.0 - tilt).then(&Frame::rotation(V3::ZERO, V3::Z, 0.3));
        let ball = revolve(registry, &Frame::WORLD, &half(r), 0.0, TAU, &ends()).unwrap().moved(&lying);
        let check = |what: &str, a: &Solid, b: &Solid, op, bodies: usize, wanted: f64| {
            let s = combine(a, b, op).unwrap_or_else(|e| panic!("{what}, {gap} cm: {e}"));
            let volume = Brep::of(&s).volume;
            assert!((volume - wanted).abs() < 2e-5, "{what}, {gap} cm: {volume} is not {wanted}");
            assert_eq!(s.lumps().len(), bodies, "{what}, {gap} cm");
        };
        let rods = [r + gap, r - gap].map(|r| rod(registry, 0.0, 0.0, r, -long, long));
        let globe = 4.0 / 3.0 * PI * r.powi(3);
        check("a ball in a rod", &rods[0], &ball, Op::Difference, 1, PI * (r + gap).powi(2) * 2.0 * long - globe);
        let belt = 4.0 / 3.0 * PI * (r * r - (r - gap).powi(2)).powf(1.5);
        let rod_and_belt = PI * (r - gap).powi(2) * 2.0 * long + belt;
        check("a ball round a rod", &rods[1], &ball, Op::Union, 1, rod_and_belt);
        check("a rod with a ball cut out", &rods[1], &ball, Op::Difference, 2, rod_and_belt - globe);

        // A hole that opens at two sides, by so little that its facets do not reach them.
        let hole = rod(registry, 0.0, 0.0, r, 0.0, 1.0).moved(&Frame::rotation(V3::ZERO, V3::Z, 0.02));
        let block = cuboid(v3(gap - r, -3.0, 0.0), v3(r - gap, 3.0, 1.0));
        let out = r * r * ((r - gap) / r).acos() - (r - gap) * (r * r - (r - gap).powi(2)).sqrt();
        let left = 12.0 * (r - gap) - PI * r * r + 2.0 * out;
        check("a hole that breaks out", &block, &hole, Op::Difference, 2, left);
    }
}

/// The common part of a ball and the space outside of a rod that is a little larger, and both of them askew.
#[test]
fn a_ball_beside_the_axis_comes_out_where_it_should() {
    let registry = &mut Registry::default();
    let (r, long) = (1.0f64, 2.5);
    let globe = 4.0 / 3.0 * PI * r.powi(3);
    // How much larger the rod is, how far the ball is from its axis, and what of it is outside then.
    for (gap, off, out, openings) in [(0.01, 0.012, 1.160580669e-4, 1), (1e-3, 4e-4, 0.0, 0), (5e-4, 2e-4, 0.0, 0)] {
        let rod = rod(registry, 0.0, 0.0, r + gap, -long, long);
        let ball = crate::clearance::tests::ball(r).moved(&Frame::rotation(V3::ZERO, V3::X, 1.1));
        let left = combine(&rod, &ball.moved(&Frame::translation(V3::X * off)), Op::Difference).unwrap();
        let (bodies, left) = (left.lumps().len(), Brep::of(&left));
        let wanted = PI * (r + gap).powi(2) * 2.0 * long - globe + out;
        assert!((left.volume - wanted).abs() < 1e-7, "{gap} cm: {} is not {wanted}", left.volume);
        // The rod, its ends and the hollow. An opening has one edge.
        assert_eq!((bodies, left.faces.len(), left.edges.len()), (1, 4, 2 + openings), "{gap} cm");
    }
}

/// What a boolean gives is right or refused, whatever the facets are: each of these gave something else. What is right
/// is from integrals over the faces.
#[test]
fn faces_that_nearly_touch_are_right_or_refused() {
    let check = |what: &str, s: Result<Solid>, bodies: usize, volume: f64, off: f64| match s {
        Ok(s) => {
            let made = Brep::of(&s).volume;
            assert!((made - volume).abs() < off, "{what}: {made} is not {volume}");
            assert_eq!(s.lumps().len(), bodies, "{what}");
        }
        Err(e) => assert!(matches!(e, KernelError::Broken(_)), "{what}: {e}"),
    };
    let turned = |registry: &mut Registry, points: &[(f64, f64)]| {
        let p: Vec<V2> = points.iter().map(|&(x, y)| v2(x, y)).collect();
        let lines = (0..p.len()).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % p.len()] }, label(&format!("l{i}"))));
        let profile = Profile::new(vec![lines.collect()]);
        revolve(registry, &Frame::WORLD, &profile, 0.0, TAU, &ends()).unwrap()
    };
    for turn in [36, 72, 100, 180] {
        let registry = &mut Registry::dividing(turn);
        let named = |what: &str| format!("{what}, {turn} facets a turn");

        // Two rods that lean against each other by 42 degrees, one 5 µm larger.
        let lean = Frame::rotation(V3::ZERO, v3(1.0, 0.2, 0.0), 42f64.to_radians());
        let larger = rod(registry, 0.0, 0.0, 1.0005, -7.0, 7.0).moved(&lean).moved(&Frame::translation(V3::Y * 2e-4));
        let slim = rod(registry, 0.0, 0.0, 1.0, -3.0, 3.0);
        let both = combine(&slim, &larger, Op::Intersection).map(|s| Brep::of(&s).volume);
        if let Ok(both) = both {
            let left = 6.0 * PI - both;
            check(&named("a rod through a larger one"), combine(&slim, &larger, Op::Difference), 2, left, 1e-6);
        }

        // A ring that dips 0 to 1.5 µm into a plate which is a little askew. What they have in common is a crescent.
        let ring = crate::clearance::tests::ring(registry, 2.7196581930, 0.38432895210);
        let plate = cuboid(v3(-6.0, -6.0, 0.38432895210 - 6.8e-5), v3(6.0, 6.0, 2.0));
        let plate = plate.moved(&Frame::rotation(v3(0.0, 0.0, 0.38432895210), V3::Y, 3.02e-5));
        check(&named("a crescent"), combine(&ring, &plate, Op::Intersection), 1, 1.4645e-5, 1e-7);

        // Cones that are almost one.
        let cone = turned(registry, &[(0.0, 0.0), (0.65589, 0.0), (0.34071, 0.46027), (0.0, 0.46027)]);
        let like = turned(registry, &[(0.0, -0.04603), (0.68665, -0.04555), (0.30833, 0.50651), (0.0, 0.5063)]);
        let like = like.moved(&Frame::translation(v3(0.0, 0.0, 9e-4)));
        if let (Ok(both), Ok(left)) = (combine(&cone, &like, Op::Intersection), combine(&cone, &like, Op::Difference)) {
            let volume = |s: &Solid| Brep::of(s).volume;
            assert!(left.lumps().iter().all(|lump| volume(lump) > 1e-10), "{}", named("cones"));
            assert!((volume(&both) + volume(&left) - volume(&cone)).abs() < 1e-8, "{}", named("cones"));
        }
    }
}

/// Each of these cones has its tip or a crossing at the rim of a rod, and the facets had it on the one side or the other.
#[test]
fn a_leaning_cone_leaves_the_same_whatever_the_facets() {
    for [r, height, x, y, z, lean, base, long, turn] in [
        [
            2.110351277515292,
            1.2328962618485093,
            0.006171492859721184,
            0.2904766360297799,
            0.4000520466826857,
            47.99206437310204,
            2.0589480344206095,
            4.434198620729148,
            2.6964372522197664,
        ],
        [2.0, 0.7, 0.01, 0.12, 0.77, 50.0, 2.4, 4.2, 0.0],
        [2.1, 0.6, 0.06, 0.15, 0.43, 42.0, 2.2, 4.2, 0.0],
        [2.1, 0.8, 0.07, 0.02, 0.79, 45.0, 2.6, 3.2, 0.0],
        [2.3, 0.8, 0.14, 0.07, 0.29, 43.0, 2.9, 3.2, 0.0],
        [2.4, 1.1, 0.11, 0.22, 0.72, 46.0, 2.9, 3.4, 0.0],
        [2.4, 0.9, 0.01, 0.13, 0.64, 43.0, 2.9, 3.9, 0.0],
        [2.2, 1.2, 0.0, 0.03, 0.76, 36.0, 2.4, 4.5, 0.0],
        [2.2, 0.7, 0.11, 0.24, 0.78, 50.0, 2.2, 4.2, 0.0],
    ] {
        let (sin, cos) = f64::sin_cos(f64::to_radians(lean));
        let place = Frame { o: v3(x, y, z), x: v3(cos, 0.0, -sin), y: V3::Y, z: v3(sin, 0.0, cos) };
        let pieces = [72, 100, 180].map(|facets| {
            let registry = &mut Registry::dividing(facets);
            let rod = rod(registry, 0.0, 0.0, r, 0.0, height).moved(&Frame::rotation(V3::ZERO, V3::Z, turn));
            let cone = crate::clearance::tests::cone(registry, base, long).moved(&place);
            let left = combine(&rod, &cone, Op::Difference).ok()?;
            let mut pieces: Vec<Brep> = left.lumps().iter().map(Brep::of).collect();
            pieces.sort_by(|a, b| b.volume.total_cmp(&a.volume));
            Some(pieces)
        });
        let made: Vec<&Vec<Brep>> = pieces.iter().flatten().collect();
        assert!(!made.is_empty(), "{r} {lean}");
        for two in made.windows(2) {
            assert_eq!(two[0].len(), two[1].len(), "{r} {lean}");
            for (a, b) in two[0].iter().zip(two[1]) {
                assert!((a.volume - b.volume).abs() < 1e-7, "{r} {lean}: {} and {}", a.volume, b.volume);
                assert_eq!(a.faces.len(), b.faces.len(), "{r} {lean}");
                let off = a.bounds.min.dist(b.bounds.min).max(a.bounds.max.dist(b.bounds.max));
                assert!(off < 1e-6, "{r} {lean}: the boxes are {off} apart");
            }
        }
    }
}

/// A rod and a cone that go into each other are one body, whose boundary is cut by the rim of the rod for a few
/// hundredths of a millimetre only. Where the corners of three facets were made one there, the splinter came loose as a body of its own.
#[test]
fn a_rim_that_just_comes_out_of_a_cone_is_in_the_one_body() {
    for ([r, height, x, y, z, lean, base, long, turn], faces, volume) in [
        (
            [1.78250218, 0.82410501, 0.06677493, 0.04633878, 0.68301741, 45.1483431, 2.19633881, 3.2388715, 0.40332653],
            7,
            21.4477628767,
        ),
        (
            [1.66674019, 1.09260727, 0.10832122, 0.32483594, 0.69811895, 48.1030273, 2.12324146, 3.9302817, 1.11277453],
            9,
            24.2075292660,
        ),
    ] {
        let (sin, cos) = f64::sin_cos(f64::to_radians(lean));
        let place = Frame { o: v3(x, y, z), x: v3(cos, 0.0, -sin), y: V3::Y, z: v3(sin, 0.0, cos) };
        for facets in [36, 72, 100, 180] {
            let registry = &mut Registry::dividing(facets);
            let rod = rod(registry, 0.0, 0.0, r, 0.0, height).moved(&Frame::rotation(V3::ZERO, V3::Z, turn));
            let cone = crate::clearance::tests::cone(registry, base, long).moved(&place);
            let all = combine(&rod, &cone, Op::Union).unwrap();
            let brep = Brep::of(&all);
            assert_eq!((all.lumps().len(), brep.faces.len()), (1, faces), "{facets}");
            assert!((brep.volume - volume).abs() < 1e-7, "{facets}: {}", brep.volume);
        }
    }
}

/// Edges that turn are closed up one by one, or in a large solid in halves. Both give the same, bit for bit.
#[test]
fn edges_that_turn_close_up_the_same_in_halves() {
    let mut several = 0;
    for case in [0, 3, 30, 33, 40, 43] {
        let [small, lean, turn, at] = [0.7, 2.9, 0.37, 0.53].map(|by| (by * case as f64).fract());
        let deep = [1e-3, 1e-4, 3e-5][case % 3];
        let registry = &mut Registry::default();
        let (r, tube) = (0.2 + small, 0.4);
        let ring = crate::clearance::tests::ring(registry, 2.0, tube).moved(&Frame::rotation(V3::ZERO, V3::Z, turn));
        let out = v3(at.cos(), 0.0, at.sin());
        let ball = crate::clearance::tests::ball(r).moved(&Frame::rotation(V3::ZERO, v3(1.0, turn, 0.0), lean));
        let ball = ball.moved(&Frame::translation(v3(2.0, 0.0, 0.0) + out * (tube + r - deep)));
        let mut now = [ring, ball];
        for _ in 0..4 {
            let s = crate::boolean::combine_facets(&now[0], &now[1], Op::Union).unwrap();
            let [one_by_one, in_halves] = [usize::MAX, 0].map(|large| crate::brep::settled_by(&s, large));
            assert!(one_by_one.is_exactly(&in_halves), "{case}");
            several += usize::from(s.facets.len() > one_by_one.facets.len() + 2);
            let Some(next) = crate::overlap::closer(&now) else { break };
            now = next;
        }
    }
    assert!(several > 10, "{several}");
}

/// The corner of a block is within some µm of the rim of a hole, so three faces nearly meet in a point there. Whatever
/// the facets are, what comes of them has the same volume, faces and edges.
#[test]
fn a_corner_at_the_rim_of_a_hole() {
    let mut made = 0;
    for k in 2..14 {
        let [at, lean, spin, off] = [0.7, 1.3, 2.9, 0.37].map(|step| step * f64::from(k));
        let near = 1e-5 * f64::powf(40.0, off.fract());
        let corner = v3(at.cos(), at.sin(), 1.0) + v3(lean.sin(), spin.cos(), lean.cos()).unit() * near;
        let place = Frame::rotation(V3::ZERO, v3(spin.cos(), spin.sin(), 0.4), lean);
        for op in [Op::Union, Op::Difference, Op::Intersection] {
            let results = [72, 100, 180].map(|turn| {
                let registry = &mut Registry::dividing(turn);
                let hole = rod(registry, 0.0, 0.0, 1.0, -2.0, 2.0);
                let plate = combine(&cuboid(v3(-3.0, -3.0, -1.0), v3(3.0, 3.0, 1.0)), &hole, Op::Difference).unwrap();
                let block = cuboid(V3::ZERO, v3(0.7, 0.7, 0.7)).moved(&place).moved(&Frame::translation(corner));
                let s = combine(&plate, &block, op).ok().filter(|s| !s.is_empty())?;
                let brep = Brep::of(&s);
                Some((brep.volume, brep.faces.len(), brep.edges.len()))
            });
            let results: Vec<_> = results.into_iter().flatten().collect();
            made += results.len();
            for two in results.windows(2) {
                assert!((two[0].0 - two[1].0).abs() < 1e-7, "{k} {op:?}: {two:?}");
                assert_eq!((two[0].1, two[0].2), (two[1].1, two[1].2), "{k} {op:?}: {two:?}");
            }
        }
    }
    assert!(made > 80, "{made}");
}

/// Two rods that touch along a line from within have facets in one plane beside that. What they have in common is all of
/// the inner one, without a sliver of the other.
#[test]
fn a_rod_that_touches_a_larger_one_from_within() {
    let registry = &mut Registry::default();
    for degrees in [0.0, 45.0, 90.0, 220.0] {
        let (sin, cos) = f64::sin_cos(f64::to_radians(degrees));
        let larger = rod(registry, 0.0, 0.0, 1.0, 0.0, 3.0);
        let inner = rod(registry, 0.5 * cos, 0.5 * sin, 0.5, 0.0, 2.0);
        for (a, b) in [(&larger, &inner), (&inner, &larger)] {
            let both = Brep::of(&combine(a, b, Op::Intersection).unwrap());
            close(both.volume, 0.5 * PI);
            assert_eq!((both.faces.len(), both.edges.len()), (3, 2), "{degrees} degrees");
            let all = Brep::of(&combine(a, b, Op::Union).unwrap());
            close(all.volume, 3.0 * PI);
            assert_eq!((all.faces.len(), all.edges.len()), (3, 2), "{degrees} degrees");
        }
    }
}

#[test]
fn rods_side_by_side_overlap_in_every_direction() {
    let registry = &mut Registry::default();
    for (degrees, deep) in [0.0, 7.5, 22.5, 45.0, 71.3].into_iter().flat_map(|a| [1e-3, 5e-4, 2e-4].map(|d| (a, d))) {
        for (long, shift) in [(1.0, 0.0), (6.0, 0.0), (1.0, 0.3)] {
            let (r, apart) = (2.0, 4.0 - deep);
            let (sin, cos) = f64::sin_cos(f64::to_radians(degrees));
            let one = rod(registry, 0.0, 0.0, r, 0.0, long);
            let two = rod(registry, apart * cos, apart * sin, r, shift, long);
            let wanted = 2.0 * r * r * (apart / 2.0 / r).acos() - apart / 2.0 * (4.0 * r * r - apart * apart).sqrt();
            let what = format!("{degrees} degrees, {deep} cm deep, {long} cm long from {shift}");
            let both = Brep::of(&combine(&one, &two, Op::Intersection).unwrap()).volume;
            assert!((both - wanted * (long - shift)).abs() < 1e-3 * wanted, "{what}: {both}");
            let all = combine(&one, &two, Op::Union).unwrap();
            assert_eq!(all.lumps().len(), 1, "{what}");
            close(Brep::of(&all).volume, 2.0 * PI * r * r * long - PI * r * r * shift - both);
        }
    }
}

/// The flat goes in half way between two corners of the facets, or almost, or at one.
#[test]
fn a_rod_goes_into_a_flat_however_it_is_turned() {
    let registry = &mut Registry::default();
    let r = 2.0;
    for (degrees, deep) in [2.4, 2.5, 22.5, 45.0, 67.5].into_iter().flat_map(|a| [2e-3, 1e-3, 5e-4].map(|d| (a, d))) {
        let turned = Frame::rotation(V3::ZERO, V3::Z, f64::to_radians(degrees));
        let block = cuboid(v3(-4.0, r - deep, 0.0), v3(4.0, 4.0, 1.0)).moved(&turned);
        let rod = rod(registry, 0.0, 0.0, r, 0.0, 1.0);
        let both = r * r * ((r - deep) / r).acos() - (r - deep) * (r * r - (r - deep).powi(2)).sqrt();
        let (rest, round) = (8.0 * (2.0 + deep) - both, PI * r * r);
        for (op, wanted) in [(Op::Union, rest + round), (Op::Difference, rest), (Op::Intersection, both)] {
            let s = combine(&block, &rod, op).unwrap();
            let volume = Brep::of(&s).volume;
            assert!((volume - wanted).abs() < 0.01 * both, "{op:?} at {degrees} degrees, {deep} cm deep: {volume}");
            assert_eq!(s.lumps().len(), 1, "{op:?} at {degrees} degrees, {deep} cm deep");
        }
    }
}

#[test]
fn a_shallow_cap_has_its_volume_and_box() {
    let (r, plate) = (2.0, cuboid(v3(-4.0, -4.0, -1.0), v3(4.0, 4.0, 0.0)));
    for (deep, tilt) in [(2e-3, 0.3), (1e-3, 0.3), (2e-4, 1.1)] {
        let ball = crate::clearance::tests::ball(r).moved(&Frame::rotation(V3::ZERO, V3::Y, tilt));
        let ball = ball.moved(&Frame::translation(V3::Z * (r - deep)));
        let cap = Brep::of(&combine(&plate, &ball, Op::Intersection).unwrap());
        let wanted = PI * deep * deep * (r - deep / 3.0);
        assert!((cap.volume - wanted).abs() < 1e-4 * wanted, "{deep} cm deep: {} is not {wanted}", cap.volume);
        assert!((cap.bounds.min.z + deep).abs() < 1e-9, "{deep} cm deep: {:?}", cap.bounds);
    }
}

/// A sheet keeps the faces of its pieces apart. One that goes on level in another is on the surface of that all
/// along, which is not a face that has no width. A hole goes by 3 µm from where the pieces meet and from the side
/// that they have in one plane, where its facets come out.
#[test]
fn level_faces_that_stay_apart_have_a_thin_wall_beside_them() {
    let registry = &mut Registry::default();
    let (r, gap) = (1.0, 3e-4);
    let hole = PI * r * r;
    let check = |what: &str, s: Result<Solid>, faces: usize, volume: f64| {
        let made = Brep::of(&s.unwrap_or_else(|e| panic!("{what}: {e}")));
        assert_eq!(made.faces.len(), faces, "{what}");
        assert!((made.volume - volume).abs() < 1e-9, "{what}: {} is not {volume}", made.volume);
    };
    let left = cuboid(v3(-4.0, -2.0, 0.0), v3(0.0, 2.0, 1.0));
    let right = cuboid(v3(0.0, -2.0, 0.0), v3(4.0, 2.0, 1.0));
    let turned = Frame::rotation(V3::ZERO, V3::Z, 0.04);
    let bar = |registry: &mut Registry, x, y| {
        rod(registry, 0.0, 0.0, r, -1.0, 2.0).moved(&Frame::translation(v3(x, y, 0.0)).then(&turned))
    };
    let beside = bar(registry, r + gap, 0.0);
    let bored = combine(&right, &beside, Op::Difference).unwrap();
    check("a bored piece goes on", combine(&left, &bored, Op::Attach), 11, 32.0 - hole);
    let sheet = combine(&left, &right, Op::Attach).unwrap();
    let below = bar(registry, 0.0, r + gap - 2.0);
    check("a hole in both", combine(&sheet, &below, Op::Difference), 11, 32.0 - hole);
}

/// A cone cuts through an end of a rod and leaves a splinter beside it. Whatever the facets are, there are seven
/// faces and the box is as large as they are.
#[test]
fn a_splinter_has_no_loose_faces() {
    let axes = |o, x: V3, z: V3| Frame { o, x: x.unit(), y: z.cross(x).unit(), z: z.unit() };
    let of_rod = axes(
        v3(2.61730830, 0.23059446, 0.0),
        v3(-0.27137546, 0.45090902, -0.85031548),
        v3(-0.60052780, -0.76973085, -0.21651972),
    );
    let of_cone = axes(
        v3(2.52720665, 0.33442234, 0.07065233),
        v3(0.46288948, 0.31403248, 0.82892517),
        v3(-0.59069793, -0.58796571, 0.55260499),
    );
    for turn in [36, 72, 100, 144, 180] {
        let registry = &mut Registry::dividing(turn);
        let rod = rod(registry, 0.0, 0.0, 1.80618426, -0.50494827, 0.50494827).moved(&of_rod);
        let cone = crate::clearance::tests::cone(registry, 2.28071228, 3.82638616).moved(&of_cone);
        let left = Brep::of(&combine(&rod, &cone, Op::Difference).unwrap());
        assert_eq!(left.faces.len(), 7, "{turn}");
        assert!((left.bounds.max.z - 0.902922598).abs() < 1e-6, "{turn}: {}", left.bounds.max.z);
        assert!((left.volume - 5.330120591).abs() < 1e-6, "{turn}: {}", left.volume);
    }
}

/// Where the sides of a sliver cannot be made one, taking away those that lie back to back does not mend it: that left
/// a body with nothing in it, above the rod.
#[test]
fn a_splinter_at_a_rim_is_the_last_piece() {
    let lean = 39f64.to_radians();
    let along = v3(lean.sin(), 0.0, lean.cos());
    let of_cone = Frame { o: v3(0.1, 0.06, 0.51), x: v3(lean.cos(), 0.0, -lean.sin()), y: V3::Y, z: along };
    for turn in [36, 72, 100, 144, 180] {
        let registry = &mut Registry::dividing(turn);
        let rod = rod(registry, 0.0, 0.0, 1.9, 0.0, 0.7);
        let cone = crate::clearance::tests::cone(registry, 2.2, 3.1).moved(&of_cone);
        let lumps = combine(&rod, &cone, Op::Difference).unwrap().lumps();
        let mut volumes: Vec<f64> = lumps.iter().map(|lump| Brep::of(lump).volume).collect();
        volumes.sort_by(f64::total_cmp);
        assert_eq!(volumes.len(), 3, "{turn}: {volumes:?}");
        assert!((volumes[0] / 3.6123e-8 - 1.0).abs() < 1e-3, "{turn}: {volumes:?}");
        assert!(lumps.iter().all(|lump| Brep::of(lump).bounds.max.z < 0.7 + 1e-9), "{turn}");
    }
}

/// The tip comes out again on the other side of the rim, so both curves go round it and neither ends anywhere.
#[test]
fn a_tip_goes_through_a_rim() {
    let registry = &mut Registry::default();
    let sharp = crate::clearance::tests::cone(registry, 0.1 * f64::tan(0.439007963), 0.1);
    let wide = crate::clearance::tests::cone(registry, 3.757684582379, 5.000000000000);
    let base = v3(-1.932224233456, 2.943972452152, -1.211297360996);
    let wide = wide.moved(&Frame::new(base, v3(-0.464646695131, 0.087490723439, 0.881163334471), V3::X));
    assert_eq!(combine(&sharp, &wide, Op::Union).unwrap().lumps().len(), 1);
}

/// Two bodies with round faces, at random. They nearly touch, or go a few µm into one another: with their
/// faces, with an edge, or with a tip.
#[test]
fn what_nearly_touches_is_apart_and_what_overlaps_is_one() {
    use crate::clearance::tests::{ball, cone, cuboid, far, ring, rod};
    let registry = &mut Registry::default();
    for case in 0..150u64 {
        let mut state = (case + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut random = |low: f64, high: f64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            low + (state >> 33) as f64 / (1u64 << 31) as f64 * (high - low)
        };
        let mut body = |kinds: f64, random: &mut dyn FnMut(f64, f64) -> f64| {
            let (r, long) = (random(0.3, 2.5), [0.3, 1.0, 6.0][random(0.0, 3.0) as usize]);
            let (name, solid) = match random(0.0, kinds) as usize {
                0 => ("rod", rod(r, -0.5 * long, 0.5 * long)),
                1 => ("ball", ball(r)),
                2 => ("cone", cone(registry, r, long)),
                3 => ("ring", ring(registry, r + 0.3, 0.3 * r.min(1.0))),
                _ => ("block", cuboid(v3(-r, -r, -0.5 * long), v3(r, r, 0.5 * long))),
            };
            let axis = v3(random(-1.0, 1.0), random(-1.0, 1.0), random(-1.0, 1.0)).unit();
            (name, solid.moved(&Frame::rotation(V3::ZERO, axis, random(0.0, TAU))))
        };
        let ((one, a), (two, b)) = (body(4.0, &mut random), body(5.0, &mut random));
        let away = v3(random(-1.0, 1.0), random(-1.0, 1.0), random(-1.0, 1.0)).unit() * 12.0;
        let b = b.moved(&Frame::translation(away));
        let near = far(&a, &b);
        let deep = [2e-3, 1e-3, 5e-4, 2e-4, -2e-4, -1e-3][random(0.0, 6.0) as usize];
        let towards = (near.points[0] - near.points[1]).unit();
        let b = b.moved(&Frame::translation(towards * (near.distance + deep)));
        let bodies = combine(&a, &b, Op::Union).map(|s| s.lumps().len());
        assert_eq!(bodies, Ok(if deep > 0.0 { 1 } else { 2 }), "case {case}: a {one} {deep} cm deep in a {two}");
    }
}

#[test]
fn a_hole_and_crossing_cylinders() {
    let mut registry = Registry::default();
    let plate = cuboid(V3::ZERO, v3(4.0, 2.5, 0.6));
    let holed = combine(&plate, &rod(&mut registry, 1.0, 1.25, 0.25, 0.0, 0.6), Op::Difference).unwrap();
    let b = Brep::of(&holed);
    assert_eq!(counts(&b), (7, 14, 10));
    close(b.volume, 6.0 - PI * 0.0625 * 0.6);

    let post = rod(&mut registry, 0.0, 0.0, 1.0, 0.0, 4.0);
    let across = Frame::new(v3(0.0, 0.0, 2.0), V3::X, V3::Y);
    let bar = prism(&mut registry, &across, &Profile::new(vec![disc(0.0, 0.0, 0.4)]), -2.0, 2.0, 0.0, &ends()).unwrap();
    let b = Brep::of(&combine(&post, &bar, Op::Difference).unwrap());
    assert_eq!(counts(&b), (4, 4, 4));
    assert_eq!(b.edges.iter().filter(|e| e.kind() == "NurbsCurve3D").count(), 2);
    // 4π less the integral of 2√(1-y²) over the disc. (Fusion reports 11.58297: its own figures
    // are approximate where an edge is free-form.)
    assert!((b.volume - 11.581_590_9).abs() < 1e-6, "{}", b.volume);
}

#[test]
fn coincident_cylinders_with_different_breaks_agree_once_learned() {
    let build = |registry: &mut Registry| {
        let whole = rod(registry, 0.0, 0.0, 1.0, 0.0, 1.0);
        // A 100° wedge starting at 13°, of the same radius, on top.
        let (a, s) = (13f64.to_radians(), 100f64.to_radians());
        let arc = Curve::Arc { c: v2(0.0, 0.0), r: 1.0, start: a, sweep: s };
        let wedge = Profile::new(vec![vec![
            (Curve::Line { a: v2(0.0, 0.0), b: arc.at(0.0) }, label("p")),
            (arc, label("q")),
            (Curve::Line { a: arc.at(1.0), b: v2(0.0, 0.0) }, label("r")),
        ]]);
        let wedge = prism(registry, &Frame::WORLD, &wedge, 0.5, 2.0, 0.0, &ends()).unwrap();
        combine(&whole, &wedge, Op::Union)
    };
    let mut registry = Registry::default();
    let _ = build(&mut registry);
    assert!(registry.stale);
    registry.stale = false;
    let b = Brep::of(&build(&mut registry).unwrap());
    assert!(!registry.stale);
    close(b.volume, PI + 0.5 * 100f64.to_radians());
    // The side is one cylinder face, not a cylinder and a sliver.
    assert_eq!(b.faces.iter().filter(|f| b.solid.faces[f.source as usize].surface.kind() == "Cylinder").count(), 1);
}

#[test]
fn what_is_drawn_to_a_cut_round_edge_leaves_no_sliver() {
    // A ring is cut flat, and a lug is put on one of the two walls: exactly as wide as that is,
    // which is not where the facets of the round faces end. It covers one face and adds three.
    let mut r = Registry::default();
    let ring = combine(&rod(&mut r, 0.0, 0.0, 2.0, 0.0, 1.0), &rod(&mut r, 0.0, 0.0, 1.0, 0.0, 1.0), Op::Difference);
    let half = combine(&ring.unwrap(), &cuboid(v3(0.2, -3.0, 0.0), v3(3.0, 3.0, 1.0)), Op::Difference).unwrap();
    let (near, far) = (0.96f64.sqrt(), 3.96f64.sqrt());
    let lug = cuboid(v3(0.2, near, 0.0), v3(0.7, far, 1.0));
    let one = combine(&half, &lug, Op::Union).unwrap();
    let (before, b) = (Brep::of(&half), Brep::of(&one));
    assert_eq!(counts(&before), (6, 12, 8));
    assert_eq!(counts(&b), (8, 18, 12));
    close(b.volume, before.volume + 0.5 * (far - near));

    // It can be worked on right there.
    let pin = rod(&mut r, 0.2, 0.5 * (near + far), 0.6, 0.0, 1.0);
    let cut = Brep::of(&combine(&one, &pin, Op::Difference).unwrap());
    let common = Brep::of(&combine(&one, &pin, Op::Intersection).unwrap());
    close(cut.volume + common.volume, b.volume);
}

#[test]
fn a_taper_shrinks_the_far_end() {
    let profile = Profile::new(vec![rect(0.0, 0.0, 3.0, 2.0)]);
    let s = prism(&mut Registry::default(), &Frame::WORLD, &profile, 0.0, 1.0, (-10f64).to_radians(), &ends()).unwrap();
    assert!((Brep::of(&s).volume - 5.159_82).abs() < 1e-5);
}

fn edges_where(b: &Brep, pick: impl Fn(&Edge) -> bool) -> Vec<u32> {
    (0..b.edges.len() as u32).filter(|&e| pick(&b.edges[e as usize])).collect()
}

fn blended(registry: &mut Registry, s: &Solid, how: Blend, pick: impl Fn(&Edge) -> bool) -> Solid {
    let b = Brep::of(s);
    let picks: Vec<_> = tangent_chain(&b, &edges_where(&b, pick))
        .into_iter()
        .enumerate()
        .map(|(i, e)| (e, how, label(&format!("blend{i}"))))
        .collect();
    assert!(!picks.is_empty());
    blend(registry, &b, &picks).unwrap()
}

fn upright(e: &Edge) -> bool {
    let d = e.points[e.points.len() - 1] - e.points[0];
    e.kind() == "Line3D" && d.x.hypot(d.y) < 1e-9
}

#[test]
fn fillets_match_fusion() {
    let mut r = Registry::default();
    let plate = cuboid(V3::ZERO, v3(4.0, 2.5, 0.6));
    let b = Brep::of(&blended(&mut r, &plate, Blend::Fillet(0.3), upright));
    assert_eq!(counts(&b), (10, 24, 16));
    close(b.volume, 6.0 - 0.6 * 0.09 * (4.0 - PI));

    let rounded = blended(&mut r, &plate, Blend::Fillet(0.5), upright);
    let b = Brep::of(&blended(&mut r, &rounded, Blend::Fillet(0.1), |e| {
        e.kind() == "Line3D" && e.points.iter().all(|p| p.z > 0.59 && p.y < 0.01)
    }));
    assert_eq!(counts(&b), (18, 40, 24));
    assert!((b.volume - 5.845_484).abs() < 1e-5, "{}", b.volume);

    let brick = cuboid(V3::ZERO, v3(3.0, 2.0, 1.0));
    let b = Brep::of(&blended(&mut r, &brick, Blend::Fillet(0.2), |_| true));
    assert_eq!(counts(&b), (26, 48, 24));
    // The box shrunk by the radius, plus slabs, quarter rods and a ball.
    let (x, y, z, q) = (2.6, 1.6, 0.6, 0.2);
    close(
        b.volume,
        x * y * z + 2.0 * q * (x * y + y * z + z * x) + PI * q * q * (x + y + z) + 4.0 / 3.0 * PI * q * q * q,
    );

    let b = Brep::of(&blended(&mut r, &brick, Blend::Fillet(0.2), |e| {
        e.points.iter().all(|p| p.z > 0.99)
            && (e.points.iter().all(|p| p.y < 0.01) || e.points.iter().all(|p| p.x < 0.01))
    }));
    assert_eq!(counts(&b), (8, 17, 11));
    assert_eq!(b.edges.iter().filter(|e| e.kind() == "EllipticalArc3D").count(), 1);
}

#[test]
fn chamfers_match_fusion() {
    let mut r = Registry::default();
    let brick = cuboid(V3::ZERO, v3(3.0, 2.0, 1.0));
    let b = Brep::of(&blended(&mut r, &brick, Blend::Chamfer(0.2), |_| true));
    assert_eq!(counts(&b), (26, 48, 24));
    assert!((b.volume - 5.562_667).abs() < 1e-6, "{}", b.volume);
    let post = rod(&mut r, 0.0, 0.0, 1.0, 0.0, 1.0);
    let b = Brep::of(&blended(&mut r, &post, Blend::Chamfer(0.2), |e| e.points[0].z > 0.9));
    assert_eq!(counts(&b), (4, 3, 3));
    close(b.volume, PI * (0.8 + 0.2 / 3.0 * (1.0 + 0.8 + 0.64)));
}

/// Its ends lie on the round face, whose facets were cut where that edge is and then moved to it.
#[test]
fn the_edge_of_a_flat_on_a_bar_is_filleted_and_chamfered() {
    let mut r = Registry::default();
    for i in 1..19 {
        let (flat, size) = (f64::from(i) * 0.1, 0.1);
        let bar = rod(&mut r, 0.0, 0.0, 2.0, 0.0, 1.0);
        let bar = combine(&bar, &cuboid(v3(flat, -3.0, 0.0), v3(5.0, 3.0, 1.0)), Op::Difference).unwrap();
        let b = Brep::of(&blended(&mut r, &bar, Blend::Fillet(size), |e| {
            e.kind() == "Line3D" && e.points.iter().all(|p| p.z > 0.99)
        }));
        assert_eq!(b.faces.len(), 5, "{flat}");
        // The bar, less a slice of what the fillet takes at every place across it.
        let wide = |x: f64| 2.0 * (4.0 - x * x).sqrt();
        let whole = PI * 2.0 + flat * wide(flat) / 2.0 + 4.0 * (flat / 2.0).asin();
        let n = 2000;
        let taken: f64 = (0..n)
            .map(|k| {
                let t = (f64::from(k) + 0.5) / f64::from(n) * PI / 2.0;
                wide(flat - size + size * t.sin()) * size * (1.0 - t.cos()) * size * t.cos() * PI / 2.0 / f64::from(n)
            })
            .sum();
        assert!((b.volume - whole + taken).abs() < 1e-6, "{flat}: {} is not {}", b.volume, whole - taken);

        let b = Brep::of(&blended(&mut r, &bar, Blend::Chamfer(size), |e| {
            e.kind() == "Line3D" && e.points.iter().all(|p| p.z > 0.99)
        }));
        let step = size / f64::from(n);
        let taken: f64 =
            (0..n).map(|k| (f64::from(k) + 0.5) * step).map(|deep| wide(flat - deep) * (size - deep) * step).sum();
        assert_eq!(b.faces.len(), 5, "{flat}");
        assert!((b.volume - whole + taken).abs() < 1e-6, "{flat}: {} is not {}", b.volume, whole - taken);
    }
}

#[test]
fn an_inside_corner_is_filled() {
    let mut r = Registry::default();
    let l = combine(&cuboid(V3::ZERO, v3(4.0, 2.0, 0.5)), &cuboid(V3::ZERO, v3(0.5, 2.0, 3.0)), Op::Union).unwrap();
    let b = Brep::of(&blended(&mut r, &l, Blend::Fillet(0.4), |e| {
        e.points.iter().all(|p| (p.x - 0.5).abs() < 1e-9 && (p.z - 0.5).abs() < 1e-9)
    }));
    assert_eq!(counts(&b), (9, 21, 14));
    close(b.volume, 6.5 + 2.0 * 0.16 * (1.0 - PI / 4.0));

    // Round the foot of a boss.
    let boss = combine(&cuboid(V3::ZERO, v3(4.0, 4.0, 0.5)), &rod(&mut r, 2.0, 2.0, 0.8, 0.5, 1.5), Op::Union).unwrap();
    let b = Brep::of(&blended(&mut r, &boss, Blend::Fillet(0.2), |e| e.kind() == "Circle3D" && e.points[0].z < 0.6));
    assert_eq!(counts(&b), (9, 15, 11));
    assert!((b.volume - 10.056_177).abs() < 1e-5, "{}", b.volume);
}

#[test]
fn a_blend_too_large_is_refused() {
    let b = Brep::of(&cuboid(V3::ZERO, v3(3.0, 2.0, 1.0)));
    let e = edges_where(&b, upright)[0];
    let got = blend(&mut Registry::default(), &b, &[(e, Blend::Fillet(2.5), label("f"))]);
    assert!(matches!(got, Err(KernelError::Impossible(_))), "{got:?}");
}

#[test]
fn a_shell_matches_fusion() {
    let mut r = Registry::default();
    let block = blended(&mut r, &cuboid(V3::ZERO, v3(4.0, 3.0, 2.0)), Blend::Fillet(0.5), upright);
    let b = Brep::of(&block);
    let top = b.face_at(v3(2.0, 1.5, 2.0), 1e-6).unwrap();
    let b = Brep::of(&shell(&b, &[top], 0.2).unwrap());
    assert_eq!(counts(&b), (19, 48, 32));
    assert!((b.volume - 6.861_858).abs() < 1e-5, "{}", b.volume);
}

#[test]
fn a_plate_with_a_hundred_holes_is_hollowed_out() {
    let mut loops = vec![rect(0.0, 0.0, 20.0, 20.0)];
    loops.extend((0..100).map(|i| disc(1.0 + 2.0 * f64::from(i / 10), 1.0 + 2.0 * f64::from(i % 10), 0.5)));
    let plate = prism(&mut Registry::default(), &Frame::WORLD, &Profile::new(loops), 0.0, 1.0, 0.0, &ends()).unwrap();
    let b = Brep::of(&plate);
    let top = b.face_at(v3(0.1, 0.1, 1.0), 1e-6).unwrap();
    let b = Brep::of(&shell(&b, &[top], 0.1).unwrap());
    // Outside, the sides, the bottom and the holes; the same inside; and the rims round them all.
    assert_eq!(b.faces.len(), 105 + 105 + 101);
    close(b.volume, 400.0 - 25.0 * PI - 0.9 * (19.8 * 19.8 - 36.0 * PI));
}

fn line(a: V3, b: V3) -> Leg {
    Leg::Line { a, b }
}

fn path(pieces: &[Leg]) -> Result<Path> {
    Path::new(pieces.iter().enumerate().map(|(i, p)| (*p, label(&format!("p{i}")))).collect())
}

/// A profile in the plane at `o` that looks along `z`, swept along a path.
fn along(registry: &mut Registry, o: V3, z: V3, loops: Vec<Loop>, pieces: &[Leg]) -> Result<Brep> {
    let plane = Frame::new(o, z, z.any_perpendicular());
    let (path, at) = path(pieces)?.from_profile(&plane, o)?;
    sweep(registry, &plane, &Profile::new(loops), &path, at, &ends()).map(|s| Brep::of(&s))
}

/// How many edges there are of a kind.
fn of_kind(b: &Brep, kind: &str) -> usize {
    b.edges.iter().filter(|e| e.kind() == kind).count()
}

/// 3 cm along x, a quarter turn of radius 2 and 1 cm along y.
fn bend() -> [Leg; 3] {
    let turn = Leg::Arc { c: v3(3.0, 2.0, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep: PI / 2.0 };
    [line(V3::ZERO, v3(3.0, 0.0, 0.0)), line(v3(5.0, 3.0, 0.0), v3(5.0, 2.0, 0.0)), turn]
}

#[test]
fn a_bent_pipe_measures_exactly() {
    let long = 4.0 + PI;
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &bend()).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "Circle3D")), ((5, 4, 4), 4));
    close(b.volume, PI * 0.25 * long);
    close(b.area, PI * long + PI * 0.5);
    let joint = v3(3.0, 0.0, 0.0);
    let at_joint = |e: &&Edge| matches!(e.curve, EdgeCurve::Circle { frame, .. } if frame.o.dist(joint) < 1e-12);
    assert_eq!(b.edges.iter().filter(at_joint).count(), 1);

    let pipe = vec![disc(0.0, 0.0, 0.5), disc(0.0, 0.0, 0.4)];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, pipe, &bend()).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "Circle3D")), ((8, 8, 8), 8));
    close(b.volume, PI * 0.09 * long);

    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![rect(-0.5, -0.5, 0.5, 0.5)], &bend()).unwrap();
    // The flat sides at the top and the bottom are one each.
    assert_eq!(counts(&b), (10, 24, 16));
    close(b.volume, long);
}

#[test]
fn a_profile_beside_a_path_keeps_its_place() {
    // Pappus: what counts is how far the middle of the profile goes.
    let turn = [Leg::Arc { c: v3(0.0, 4.0, 0.0), z: V3::Z, a: V3::ZERO, sweep: 1.0 }];
    for (o, r) in [(v3(0.0, 1.0, 0.7), 3.0), (v3(0.0, -1.0, 0.0), 5.0)] {
        let b = along(&mut Registry::default(), o, V3::X, vec![disc(0.0, 0.0, 0.5)], &turn).unwrap();
        close(b.volume, PI * 0.25 * r);
    }
}

#[test]
fn a_corner_is_mitred() {
    let (far, up) = (v3(3.0, 0.0, 0.0), v3(3.0, 2.0, 0.0));
    let corner = [line(V3::ZERO, far), line(far, up)];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &corner).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "EllipticalArc3D"), of_kind(&b, "Circle3D")), ((4, 4, 4), 2, 2));
    close(b.volume, PI * 0.25 * 5.0);
    // Off the path the outside of the corner is longer than the path is.
    let b = along(&mut Registry::default(), v3(0.0, -1.0, 0.0), V3::X, vec![disc(0.0, 0.0, 0.5)], &corner).unwrap();
    close(b.volume, PI * 0.25 * 7.0);
    // Hardly a corner, but one.
    let slight = [line(V3::ZERO, far), line(far, far + v3(0.01f64.cos(), 0.01f64.sin(), 0.0) * 3.0)];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &slight).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "EllipticalArc3D")), ((4, 4, 4), 2));
    close(b.volume, PI * 0.25 * 6.0);
    // Out of one plane, and with a corner in every direction.
    let p = [V3::ZERO, v3(3.0, 0.0, 0.0), v3(4.0, 3.0, 1.0), v3(4.0, 3.0, 5.0), v3(0.0, 5.0, 6.0)];
    let zigzag: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &zigzag).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "EllipticalArc3D")), ((6, 8, 8), 6));
    close(b.volume, PI * 0.25 * p.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>());
}

#[test]
fn a_closed_path_has_no_ends() {
    let p = [v3(0.0, 0.0, 0.0), v3(4.0, 0.0, 0.0), v3(4.0, 2.0, 0.0), v3(0.0, 2.0, 0.0)];
    let half = |c: V3, a: V3| Leg::Arc { c, z: V3::Z, a, sweep: PI };
    let track = [line(p[0], p[1]), half(v3(4.0, 1.0, 0.0), p[1]), line(p[2], p[3]), half(v3(0.0, 1.0, 0.0), p[3])];
    let start = v3(2.0, 0.0, 0.0);
    let b = along(&mut Registry::default(), start, V3::X, vec![disc(0.0, 0.0, 0.3)], &track).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "Circle3D")), ((4, 4, 4), 4));
    close(b.volume, PI * 0.09 * (8.0 + TAU));

    let square: Vec<Leg> = (0..4).map(|i| line(p[i], p[(i + 1) % 4])).collect();
    let b = along(&mut Registry::default(), start, V3::X, vec![disc(0.0, 0.0, 0.3)], &square).unwrap();
    assert_eq!((counts(&b), of_kind(&b, "EllipticalArc3D")), ((4, 8, 8), 8));
    close(b.volume, PI * 0.09 * 12.0);
    // The two halves of each corner stay where they are when the solid is moved.
    let moved = Brep::of(&b.solid.moved(&Frame::rotation(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.5), 0.7)));
    assert_eq!(of_kind(&moved, "EllipticalArc3D"), 8);

    let ring = [Leg::Arc { c: v3(0.0, 2.0, 0.0), z: V3::Z, a: V3::ZERO, sweep: TAU }];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &ring).unwrap();
    assert_eq!(counts(&b), (1, 0, 0));
    close(b.volume, 2.0 * PI * PI * 2.0 * 0.25);
}

#[test]
fn a_sweep_starts_at_its_profile() {
    let up = [line(V3::ZERO, v3(0.0, 0.0, 3.0))];
    for (z, from) in [(0.0, 0.0), (1.0, 0.0), (3.0, 0.0), (4.0, 1.0), (-1.0, -1.0)] {
        for way in [V3::Z, -V3::Z] {
            let o = v3(0.0, 0.0, z);
            let b = along(&mut Registry::default(), o, way, vec![disc(0.0, 0.0, 0.5)], &up).unwrap();
            assert!((b.bounds.min.z - from).abs() < 1e-9 && (b.bounds.max.z - from - 3.0).abs() < 1e-9, "{z}");
        }
    }
}

#[test]
fn what_cannot_be_swept_is_refused() {
    let mut r = Registry::default();
    let mut refused = |radius: f64, pieces: &[Leg]| {
        along(&mut r, V3::ZERO, V3::X, vec![disc(0.0, 0.0, radius)], pieces).map(|b| b.volume).unwrap_err()
    };
    let turn = |r: f64, sweep: f64| Leg::Arc { c: v3(3.0, r, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep };
    let far = v3(3.0, 0.0, 0.0);
    let first = line(V3::ZERO, far);
    let impossible = |e: KernelError| matches!(e, KernelError::Impossible(_));
    assert!(impossible(refused(0.6, &[first, turn(0.5, 1.0)])));
    assert!(impossible(refused(0.5, &[first, line(far, v3(1.0, 0.0, 0.0))])));
    assert!(impossible(refused(0.5, &[first, line(far, v3(4.0, 0.0, 0.0)), line(far, v3(3.0, 1.0, 0.0))])));
    assert!(impossible(refused(0.5, &[first, line(v3(4.0, 0.0, 0.0), v3(5.0, 0.0, 0.0))])));
    assert!(impossible(refused(
        1.0,
        &[first, line(far, v3(3.0, 0.5, 0.0)), line(v3(3.0, 0.5, 0.0), v3(0.0, 0.5, 0.0))]
    )));
    // A corner between a line and an arc, and a slanting path.
    let unsupported = |e: KernelError| matches!(e, KernelError::Unsupported(_));
    let aside = Leg::Arc { c: v3(3.5, 2.0, 0.0), z: V3::Z, a: far, sweep: 1.0 };
    assert!(unsupported(refused(0.5, &[first, aside])));
    assert!(unsupported(refused(0.5, &[line(V3::ZERO, v3(3.0, 1.0, 0.0))])));
    // A round profile that the path does not reach, before an arc and before a line with a bend after it.
    let past = |piece: &Leg| piece.moved(&Frame::translation(V3::X));
    assert!(unsupported(refused(0.2, &[turn(2.0, 1.0).moved(&Frame::translation(v3(-2.0, 0.0, 0.0)))])));
    assert!(unsupported(refused(0.2, &[past(&first), past(&turn(2.0, 1.0))])));
}

#[test]
fn a_part_of_a_closed_path_starts_at_the_profile() {
    let p = [v3(0.0, 0.0, 0.0), v3(4.0, 0.0, 0.0), v3(4.0, 4.0, 0.0), v3(0.0, 4.0, 0.0)];
    let square: Vec<Leg> = (0..4).map(|i| line(p[i], p[(i + 1) % 4])).collect();
    let ring = [Leg::Arc { c: v3(2.0, 2.0, 0.0), z: V3::Z, a: v3(4.0, 2.0, 0.0), sweep: TAU }];
    let start = v3(2.0, 0.0, 0.0);
    let part = |pieces: &[Leg], way: V3, from: f64, to: f64| {
        let plane = Frame::new(start, way, V3::Z);
        let (path, at) = path(pieces)?.from_profile(&plane, start)?;
        let (part, profile) = (path.part(at - from, at + to), Profile::new(vec![disc(0.0, 0.0, 0.3)]));
        sweep(&mut Registry::default(), &plane, &profile, &part, from, &ends()).map(|s| Brep::of(&s))
    };
    for (way, side) in [(V3::X, 1.0), (-V3::X, -1.0)] {
        let b = part(&square, way, 0.0, 8.0).unwrap();
        assert_eq!((counts(&b), of_kind(&b, "EllipticalArc3D")), ((5, 6, 6), 4));
        close(b.volume, PI * 0.09 * 8.0);
        assert!((b.centre.x - 2.0) * side > 1.0);
        // Over the point where the path begins.
        let b = part(&square, way, 3.0, 3.0).unwrap();
        assert_eq!(counts(&b).0, 5);
        close(b.volume, PI * 0.09 * 6.0);
        close(b.centre.x, 2.0);
        for (from, to) in [(0.0, PI), (1.0, 2.0)] {
            let b = part(&ring, way, from, to).unwrap();
            assert_eq!(counts(&b), (3, 2, 2));
            close(b.volume, PI * 0.09 * (from + to));
        }
    }
}

/// A profile in the plane x = 0 and a path that begins at x = 1, as Fusion has it: the profile goes
/// from where it is by as much as the path does, and turns about the centre of the arc.
#[test]
fn a_path_that_begins_past_the_profile_moves_it_from_where_it_is() {
    let turn = Leg::Arc { c: v3(1.0, 5.0, 0.0), z: V3::Z, a: v3(1.0, 0.0, 0.0), sweep: PI / 2.0 };
    let on = line(v3(6.0, 5.0, 0.0), v3(6.0, 9.0, 0.0));
    let bar = || vec![rect(-0.2, -0.2, 0.2, 0.2)];
    for (pieces, top) in [(&[turn][..], 4.0), (&[turn, on], 8.0)] {
        let b = along(&mut Registry::default(), V3::ZERO, V3::X, bar(), pieces).unwrap();
        close(b.volume, 0.16 * (2.5 * PI + top - 4.0));
        close(b.bounds.max.y, top);
        close(b.bounds.max.x, 6.2);
        close(b.bounds.min.y, 5.0 - 1.0f64.hypot(5.2));
    }
    let before = [line(v3(1.0, 0.0, 0.0), v3(3.0, 0.0, 0.0)), turn.moved(&Frame::translation(v3(2.0, 0.0, 0.0)))];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, bar(), &before).unwrap();
    close(b.volume, 0.16 * (2.5 * PI + 2.0));
    close(b.bounds.min.x, 0.0);
    close(b.bounds.max.y, 4.0);
    // With a corner behind the first line that line begins at the profile, and the end stays.
    for up in [3.0, 0.5] {
        let corner = [line(v3(1.0, 0.0, 0.0), v3(4.0, 0.0, 0.0)), line(v3(4.0, 0.0, 0.0), v3(4.0, up, 0.0))];
        let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.2)], &corner).unwrap();
        close(b.volume, PI * 0.04 * (4.0 + up));
        close(b.bounds.min.x, 0.0);
        close(b.bounds.max.y, up);
    }
    // A part of such a path is taken first, and then is a path like any other.
    let corner = [line(v3(1.0, 0.0, 0.0), v3(4.0, 0.0, 0.0)), line(v3(4.0, 0.0, 0.0), v3(4.0, 3.0, 0.0))];
    let plane = Frame::new(V3::ZERO, V3::X, V3::Y);
    let (whole, at) = path(&corner).unwrap().from_profile(&plane, V3::ZERO).unwrap();
    for (one, long) in [(0.8, 5.8), (0.5, 3.0), (0.2, 1.2)] {
        let (part, profile) = (whole.part(at, at + whole.len() * one), Profile::new(vec![disc(0.0, 0.0, 0.2)]));
        let b = Brep::of(&sweep(&mut Registry::default(), &plane, &profile, &part, at, &ends()).unwrap());
        close(b.volume, PI * 0.04 * long);
        close(b.bounds.min.x, 0.0);
    }
}

#[test]
fn a_path_that_crosses_itself_is_one_solid() {
    let p = [V3::ZERO, v3(10.0, 0.0, 0.0), v3(10.0, 5.0, 0.0), v3(5.0, 5.0, 0.0), v3(5.0, -5.0, 0.0)];
    let pieces: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.2)], &pieces).unwrap();
    // What Fusion says it is.
    assert!((b.volume - 3.727245).abs() < 1e-6, "{}", b.volume);
    assert_eq!(b.solid.lumps().len(), 1);
    assert_eq!((0..b.faces.len()).filter(|&i| matches!(b.surface(i), Surface::Plane { .. })).count(), 2);
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![rect(-0.2, -0.2, 0.2, 0.2)], &pieces).unwrap();
    close(b.volume, 0.16 * 30.0 - 0.064);
    // An eight has no ends either.
    let p = [V3::ZERO, v3(6.0, 0.0, 0.0), v3(6.0, 6.0, 0.0), v3(3.0, 6.0, 0.0), v3(3.0, -3.0, 0.0), v3(0.0, -3.0, 0.0)];
    let eight: Vec<Leg> = (0..6).map(|i| line(p[i], p[(i + 1) % 6])).collect();
    let b =
        along(&mut Registry::default(), v3(1.0, 0.0, 0.0), V3::X, vec![rect(-0.2, -0.2, 0.2, 0.2)], &eight).unwrap();
    close(b.volume, 0.16 * 30.0 - 0.064);
    assert_eq!(b.solid.lumps().len(), 1);
    // An arc that comes back through the line it follows on.
    let turn = Leg::Arc { c: v3(3.0, 2.0, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep: 1.95 * PI };
    let loops = vec![disc(0.0, 0.0, 0.2)];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, loops, &[line(V3::ZERO, v3(3.0, 0.0, 0.0)), turn]);
    assert!(b.is_ok_and(|b| b.solid.lumps().len() == 1));
}

/// How many faces there are on a surface of a kind.
fn on_kind(b: &Brep, kind: &str) -> usize {
    (0..b.faces.len()).filter(|&i| b.surface(i).kind() == kind).count()
}

/// Volumes, areas and faces as Fusion has them.
#[test]
fn walls_that_lie_against_each_other_are_gone() {
    let p = [(0.0, 0.0), (5.0, 0.0), (5.0, 3.0), (2.0, 3.0), (2.0, 1.0), (4.0, 1.0)].map(|(x, y)| v3(x, y, 0.0));
    let coil: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let bar = || vec![rect(-0.5, -0.5, 0.5, 0.5)];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, bar(), &coil).unwrap();
    assert_eq!(on_kind(&b, "Plane"), 14);
    close(b.volume, 15.0);
    close(b.area, 57.0);
    // A cut through where the walls were.
    let cut = combine(&b.solid, &cuboid(v3(2.8, 0.3, -1.0), v3(3.2, 0.7, 1.0)), Op::Difference).unwrap();
    close(Brep::of(&cut).volume, 15.0 - 0.16);

    // The end of a bar on its own side: neither is on the outside any more.
    let p = [(0.0, 0.0), (3.0, 0.0), (3.0, 3.0), (1.0, 3.0), (1.0, 0.5)].map(|(x, y)| v3(x, y, 0.0));
    let loop_back: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, bar(), &loop_back).unwrap();
    close(b.volume, 10.5);
    close(b.area, 42.0);

    let turn = Leg::Arc { c: v3(3.0, 0.5, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep: PI };
    let back = [line(V3::ZERO, v3(3.0, 0.0, 0.0)), turn, line(v3(3.0, 1.0, 0.0), v3(0.0, 1.0, 0.0))];
    let b = along(&mut Registry::default(), V3::ZERO, V3::X, bar(), &back).unwrap();
    assert_eq!((on_kind(&b, "Plane"), on_kind(&b, "Cylinder")), (5, 1));
    close(b.volume, 6.0 + PI / 2.0);
    close(b.area, 26.283185307);
}

#[test]
fn a_joint_on_a_line_or_a_circle_is_none() {
    let arc = |from: f64, sweep: f64| {
        let a = v3(2.0 * f64::sin(from), 2.0 - 2.0 * f64::cos(from), 0.0);
        Leg::Arc { c: v3(0.0, 2.0, 0.0), z: V3::Z, a, sweep }
    };
    let lines = [line(V3::ZERO, v3(2.0, 0.0, 0.0)), line(v3(5.0, 0.0, 0.0), v3(2.0, 0.0, 0.0))];
    let arcs = [arc(0.0, 0.7), arc(0.7, 1.1)];
    let round = |pieces: &[Leg]| along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.3)], pieces);
    let square =
        |pieces: &[Leg]| along(&mut Registry::default(), V3::ZERO, V3::X, vec![rect(-0.3, -0.3, 0.3, 0.3)], pieces);
    for (pieces, long) in [(lines, 5.0), (arcs, 3.6)] {
        let (b, bar) = (round(&pieces).unwrap(), square(&pieces).unwrap());
        assert_eq!((b.faces.len(), bar.faces.len()), (3, 6));
        close(b.volume, PI * 0.09 * long);
        close(bar.volume, 0.36 * long);
    }
    assert_eq!(on_kind(&square(&arcs).unwrap(), "Cylinder"), 2);
    // Two halves make a whole ring, and a side that a closed path begins in the middle of is one.
    assert_eq!(counts(&round(&[arc(0.0, PI), arc(PI, PI)]).unwrap()), (1, 0, 0));
    let p = [v3(1.0, 0.0, 0.0), v3(4.0, 0.0, 0.0), v3(4.0, 3.0, 0.0), v3(-1.0, 3.0, 0.0), v3(-1.0, 0.0, 0.0)];
    let started: Vec<Leg> = (0..5).map(|i| line(p[i], p[(i + 1) % 5])).collect();
    assert_eq!(counts(&round(&started).unwrap()), (4, 8, 8));
    // A part of it that ends past where the joint was.
    let plane = Frame::new(V3::ZERO, V3::X, V3::Y);
    let (whole, at) = path(&arcs).unwrap().from_profile(&plane, V3::ZERO).unwrap();
    let (part, profile) = (whole.part(at, at + 0.5 * whole.len()), Profile::new(vec![disc(0.0, 0.0, 0.3)]));
    let b = Brep::of(&sweep(&mut Registry::default(), &plane, &profile, &part, at, &ends()).unwrap());
    assert_eq!(b.faces.len(), 3);
    close(b.volume, PI * 0.09 * 1.8);
}

#[test]
fn a_profile_at_a_slanting_end_is_refused() {
    let p = [(0.0, 0.0), (10.0, 10.0), (20.0, 1.0), (-3.0, 1.0)].map(|(x, y)| v3(x, y, 0.0));
    let pieces: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let at = |y: f64| along(&mut Registry::default(), v3(0.0, y, 0.0), V3::X, vec![disc(0.0, 0.0, 0.2)], &pieces);
    assert!(matches!(at(0.0), Err(KernelError::Unsupported(_))));
    assert!(at(1.0).is_ok());
    // The same with an arc that the plane cuts at a slant, 1 cm from the line it cuts at a right angle.
    let turn = Leg::Arc { c: v3(-1.0, 2.0, 0.0), z: V3::Z, a: v3(-1.0, 0.0, 0.0), sweep: PI };
    let pieces = [turn, line(v3(-1.0, 4.0, 0.0), v3(-5.0, 4.0, 0.0)), line(v3(-5.0, 4.0, 0.0), v3(-5.0, 6.0, 0.0))];
    let pieces = [&pieces[..], &[line(v3(-5.0, 6.0, 0.0), v3(3.0, 6.0, 0.0))]].concat();
    let at = |y: f64| along(&mut Registry::default(), v3(0.0, y, 0.0), V3::X, vec![disc(0.0, 0.0, 0.2)], &pieces);
    assert!(matches!(at(3.7), Err(KernelError::Unsupported(_))));
    assert!(at(6.0).is_ok());
}

/// Volumes as Fusion has them.
#[test]
fn a_leg_in_the_plane_of_the_profile() {
    let p = |points: &[(f64, f64)]| points.iter().map(|&(x, y)| v3(x, y, 0.0)).collect::<Vec<V3>>();
    let sides = |p: &[V3]| p.windows(2).map(|w| line(w[0], w[1])).collect::<Vec<Leg>>();
    let round = |pieces: &[Leg], y: f64| {
        along(&mut Registry::default(), v3(0.0, y, 0.0), V3::X, vec![disc(0.0, 0.0, 0.2)], pieces).map(|b| b.volume)
    };
    // Round a closed path it is never minded, whichever side the path begins with.
    for first in 0..4 {
        let mut ring = sides(&p(&[(0.0, 0.0), (5.0, 0.0), (5.0, 3.0), (0.0, 3.0), (0.0, 0.0)]));
        ring.rotate_left(first);
        for (y, volume) in [
            (-2.0, 4.021239),
            (-0.3, 2.312212),
            (0.0, 2.010619),
            (0.3, 1.709026),
            (1.0, 1.005310),
            (2.8, 1.809557),
            (3.0, 2.010619),
            (3.3, 2.312212),
        ] {
            assert!((round(&ring, y).unwrap() - volume).abs() < 1e-6, "{first} {y}");
        }
        // The inner side would turn round.
        for y in [1.4, 1.6] {
            assert!(round(&ring, y).is_err(), "{first} {y}");
        }
    }
    // An open one goes wrong when it is as near as where the profile could begin.
    let last = sides(&p(&[(0.0, 0.0), (5.0, 0.0), (5.0, 3.0), (0.0, 3.0), (0.0, 1.0)]));
    for (y, volume) in [(-0.3, 2.111150), (0.0, 1.884956), (0.4, 1.583363), (0.49, 1.515504)] {
        assert!((round(&last, y).unwrap() - volume).abs() < 1e-6, "{y}");
    }
    for y in [0.5, 0.51, 0.6, 1.0, 3.0, 3.3] {
        assert!(matches!(round(&last, y), Err(KernelError::Unsupported(_))), "{y}");
    }
    let middle = sides(&p(&[(-3.0, 0.0), (0.0, 0.0), (0.0, 3.0), (5.0, 3.0)]));
    let first = sides(&p(&[(0.0, 0.0), (0.0, 3.0), (5.0, 3.0)]));
    for y in [-0.3, 0.0, 0.3, 1.4, 1.6, 2.8, 3.0, 3.3] {
        for path in [&middle, &first] {
            assert!(matches!(round(path, y), Err(KernelError::Unsupported(_))), "{y}");
        }
    }
}

/// Round walls against each other, with the volume and the area Fusion has.
#[test]
fn a_spiral_of_half_turns() {
    let half = |y: f64, from: f64| Leg::Arc { c: v3(0.0, y, 0.0), z: V3::Z, a: v3(0.0, from, 0.0), sweep: PI };
    let turns = [half(2.0, 0.0), half(1.5, 4.0), half(2.0, -1.0)];
    let swept =
        |n: usize| along(&mut Registry::default(), V3::ZERO, V3::X, vec![rect(-0.5, -0.5, 0.5, 0.5)], &turns[..n]);
    let b = swept(3).unwrap();
    close(b.volume, 7.5 * PI);
    close(b.area, 25.0 * PI + 2.0);
    // Two of them touch in one edge only, which Fusion can make.
    assert!(matches!(swept(2), Err(KernelError::Unsupported(_))));
}

/// Smoothing it would move the joint by 2 micrometres.
#[test]
fn a_slight_corner_at_an_arc_is_a_corner() {
    let slight = |angle: f64| {
        let turn = Leg::Arc { c: v3(3.0, 2.0, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep: 1.0 };
        let turned = turn.moved(&Frame::rotation(v3(3.0, 0.0, 0.0), V3::Z, angle));
        let pieces = [line(V3::ZERO, v3(3.0, 0.0, 0.0)), turned];
        along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.2)], &pieces)
    };
    assert!(slight(1e-8).is_ok());
    for angle in [1e-4, 1e-5, 2e-6] {
        assert!(matches!(slight(angle), Err(KernelError::Unsupported(_))), "{angle}");
    }
}

#[test]
fn a_bend_as_tight_as_the_profile_is_wide_works() {
    let turn = Leg::Arc { c: v3(3.0, 0.5, 0.0), z: V3::Z, a: v3(3.0, 0.0, 0.0), sweep: PI / 2.0 };
    let both = [line(V3::ZERO, v3(3.0, 0.0, 0.0)), turn, line(v3(3.5, 0.5, 0.0), v3(3.5, 3.0, 0.0))];
    for profile in [disc(0.0, 0.0, 0.5), rect(-0.5, -0.5, 0.5, 0.5)] {
        let area = Profile::new(vec![profile.clone()]).area();
        let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![profile], &both).unwrap();
        close(b.volume, area * (5.5 + PI / 4.0));
    }
}

#[test]
fn a_sweep_and_what_shares_its_surfaces_unite_without_slivers() {
    let p = [v3(0.0, 0.0, 0.0), v3(3.0, 0.0, 0.0), v3(4.0, 3.0, 1.0), v3(4.0, 3.0, 5.0)];
    let pieces: Vec<Leg> = p.windows(2).map(|w| line(w[0], w[1])).collect();
    let mut registry = Registry::default();
    for round in 0..4 {
        registry.stale = false;
        // The rods that lengthen both ends are divided before the sweep is.
        let sleeve = |registry: &mut Registry, o: V3, z: V3| {
            let profile = Profile::new(vec![disc(0.0, 0.0, 0.5)]);
            prism(registry, &Frame::new(o, z, v3(0.3, 0.5, 0.2)), &profile, -0.5, 1.0, 0.0, &ends()).unwrap()
        };
        let (one, two) = (sleeve(&mut registry, p[0], -V3::X), sleeve(&mut registry, p[3], V3::Z));
        let tube = along(&mut registry, V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], &pieces).unwrap();
        if registry.stale {
            assert!(round < 3, "the divisions do not settle");
            continue;
        }
        let whole = combine(&combine(&tube.solid, &one, Op::Union).unwrap(), &two, Op::Union).unwrap();
        let b = Brep::of(&whole);
        assert_eq!(counts(&b).0, 5);
        close(b.volume, PI * 0.25 * (2.0 + p.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>()));
        return;
    }
}

#[test]
fn a_pipe_bends_in_every_direction() {
    // Round bends of all sorts, each in a plane of its own, for a profile that is not round.
    let mut at = Frame::new(V3::ZERO, V3::X, V3::Y);
    let (mut pieces, mut long) = (Vec::new(), 0.0);
    for (around, sweep) in [(0.3, 1.2), (2.0, 0.4), (4.0, 1.9), (5.5, 0.9), (1.1, 1.5)] {
        let end = at.o + at.z * 3.0;
        pieces.push(line(at.o, end));
        let out = at.dir(v3(f64::cos(around), f64::sin(around), 0.0));
        let axis = at.z.cross(out);
        let c = end + out * 1.5;
        pieces.push(Leg::Arc { c, z: axis, a: end, sweep });
        at = Frame::rotation(c, axis, sweep).then(&Frame { o: end, ..at });
        long += 3.0 + 1.5 * sweep;
    }
    let slot = vec![
        (Curve::Line { a: v2(-0.4, -0.3), b: v2(0.4, -0.3) }, label("low")),
        (Curve::Arc { c: v2(0.4, 0.0), r: 0.3, start: -PI / 2.0, sweep: PI }, label("right")),
        (Curve::Line { a: v2(0.4, 0.3), b: v2(-0.4, 0.3) }, label("high")),
        (Curve::Arc { c: v2(-0.4, 0.0), r: 0.3, start: PI / 2.0, sweep: PI }, label("left")),
    ];
    for (profile, faces) in [(slot, 42), (disc(0.0, 0.0, 0.5), 12)] {
        let area = Profile::new(vec![profile.clone()]).area();
        let b = along(&mut Registry::default(), V3::ZERO, V3::X, vec![profile], &pieces).unwrap();
        assert_eq!(b.faces.len(), faces);
        close(b.volume, area * long);
        assert_eq!(of_kind(&b, "NurbsCurve3D"), 0);
    }
}

fn polygon(points: &[V2]) -> Loop {
    let ends = points.iter().zip(points.iter().cycle().skip(1));
    ends.map(|(a, b)| (Curve::Line { a: *a, b: *b }, label("side"))).collect()
}

fn plate(loops: Vec<Loop>, taper: f64) -> Solid {
    prism(&mut Registry::default(), &Frame::WORLD, &Profile::new(loops), 0.0, 1.0, taper, &ends()).unwrap()
}

/// The triangles of every facet have to cover it once, and together they have to close.
#[track_caller]
fn check_triangles(s: &Solid) {
    let mut covered = vec![0.0; s.facets.len()];
    let mut edges = std::collections::HashMap::new();
    for (t, f) in s.triangles() {
        let [a, b, c] = t.map(|v| s.points[v as usize]);
        let area = (b - a).cross(c - a).dot(s.facets[f as usize].flat.n) * 0.5;
        assert!(area > -1e-9, "a triangle of {area} on {}", s.faces[s.facets[f as usize].face as usize].label);
        covered[f as usize] += area;
        (0..3).for_each(|k| *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1);
    }
    for (facet, covered) in s.facets.iter().zip(covered) {
        let ends = facet.loops.iter().flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)));
        let twice = ends.fold(V3::ZERO, |sum, (a, b)| sum + s.points[*a as usize].cross(s.points[*b as usize]));
        close(covered, twice.dot(facet.flat.n) * 0.5);
    }
    assert!(edges.iter().all(|((a, b), n)| *n == 1 && edges.get(&(*b, *a)) == Some(&1)));
}

#[test]
fn triangles_leave_every_hole_open() {
    let mut loops = vec![rect(-2.0, -2.0, 2.0, 2.0)];
    loops.extend([(-1.5, -1.4), (-1.5, 1.4), (1.5, -1.4), (1.5, 1.4)].map(|(x, y)| disc(x, y, 0.1)));
    check_triangles(&plate(loops, 0.0));
}

fn turned(angle: f64, points: &[(f64, f64)]) -> Loop {
    let (sin, cos) = angle.sin_cos();
    polygon(&points.iter().map(|(x, y)| v2(x * cos - y * sin, x * sin + y * cos)).collect::<Vec<_>>())
}

#[test]
fn triangles_stay_in_a_plate_with_its_holes_in_line() {
    // At a slant rounding puts corners that are in line on either side of the line.
    let slant = 204f64.to_radians();
    let mut loops = vec![turned(slant, &[(0.0, 0.0), (1.0, 0.0), (1.0, 3.0), (0.0, 3.0)])];
    loops.extend([0.5, 1.5, 2.5].map(|y| turned(slant, &[(0.6, y + 0.2), (0.6, y - 0.2), (0.3, y)])));
    check_triangles(&plate(loops, 0.0));
}

#[test]
fn triangles_leave_holes_open_whose_tips_meet_at_the_top() {
    let mut loops = vec![rect(0.0, 0.0, 3.0, 2.0)];
    loops.extend([1.0, 2.0].map(|x| polygon(&[v2(x + 0.3, 1.0), v2(x, 1.3), v2(x - 0.3, 1.0), v2(x, 0.7)])));
    check_triangles(&plate(loops, -(0.2 / 2f64.sqrt()).atan()));
}

#[test]
fn triangles_leave_pits_open_that_share_a_tip() {
    // Pairs of pits in rows with some left out, so that much is in line. They narrow away from the
    // plane they are drawn on, which leaves only their rims touching.
    for turn in 0..4 {
        let (sin, cos) = (PI / 2.0 * f64::from(turn)).sin_cos();
        let plane = Frame::new(V3::ZERO, -V3::Z, v3(cos, sin, 0.0));
        let mut r = Registry::default();
        let mut cut = |shape: Loop, depth: f64, taper: f64| {
            prism(&mut r, &plane, &Profile::new(vec![shape]), 0.0, depth, taper, &ends()).unwrap()
        };
        let mut s = cut(rect(0.0, 0.0, 4.0, 4.0), 1.0, 0.0);
        for i in (0..16).filter(|i| 0b1110_0000_1000_0011 >> i & 1 == 1) {
            let (x, y) = (f64::from(i % 4) + 0.5, f64::from(i / 4) + 0.5);
            for side in [1.0, -1.0] {
                let p = [v2(x + 0.4, y), v2(x - 0.2, y + 0.1 * side), v2(x, y + 0.4 * side)];
                s = combine(&s, &cut(polygon(&p), 0.1, -0.3), Op::Difference).unwrap();
            }
        }
        check_triangles(&s);
    }
}

/// Builds again until the round faces that lie on one another have their facets in the same places.
fn learned(build: impl Fn(&mut Registry) -> Solid) -> Brep {
    let mut registry = Registry::default();
    loop {
        registry.stale = false;
        let solid = build(&mut registry);
        if !registry.stale {
            return Brep::of(&solid);
        }
    }
}

/// A round hole right through, along x.
fn bored(registry: &mut Registry, s: &Solid, y: f64, z: f64, r: f64) -> Solid {
    let across = Frame::new(v3(0.0, y, z), V3::X, V3::Y);
    let bar = prism(registry, &across, &Profile::new(vec![disc(0.0, 0.0, r)]), -9.0, 9.0, 0.0, &ends()).unwrap();
    combine(s, &bar, Op::Difference).unwrap()
}

#[test]
fn a_rod_with_a_flat_or_a_hole_is_hollowed_out() {
    let cut = learned(|r| {
        let post = rod(r, 0.0, 0.0, 2.0, 0.0, 4.0);
        let post = blended(r, &post, Blend::Chamfer(1.0), |e| e.points[0].z > 3.9);
        combine(&post, &cuboid(v3(1.5, -3.0, 2.0), v3(3.0, 3.0, 5.0)), Op::Difference).unwrap()
    });
    let low = cut.face_at(v3(0.0, 0.0, 0.0), 1e-6).unwrap();
    let hollow = Brep::of(&shell(&cut, &[low], 0.03).unwrap());
    assert_eq!(hollow.faces.len(), 11);
    assert!((hollow.volume - 1.613_703).abs() < 1e-6, "{}", hollow.volume);

    let holed = learned(|r| {
        let post = rod(r, 0.0, 0.0, 2.0, 0.0, 4.0);
        bored(r, &post, 0.0, 2.0, 0.3)
    });
    let top = holed.face_at(v3(0.0, 0.0, 4.0), 1e-6).unwrap();
    let hollow = Brep::of(&shell(&holed, &[top], 0.1).unwrap());
    assert!((hollow.volume - 6.806_66).abs() < 1e-5, "{}", hollow.volume);
    // As in Fusion, where two facets of a round face came to cross at the hole.
    assert_eq!((hollow.faces.len(), hollow.vertices.len(), of_kind(&hollow, "NurbsCurve3D")), (7, 8, 4));
    assert!(hollow.faces.iter().all(|f| f.area > 0.1));
}

/// The groove in the walls and in what is taken out of them, each a part of a disc.
#[test]
fn a_block_with_a_round_groove_is_hollowed_out() {
    let block = learned(|r| bored(r, &cuboid(v3(0.0, -1.0, 0.0), v3(3.0, 1.0, 2.0)), 0.0, 1.7, 0.5));
    let low = block.face_at(v3(1.0, 0.0, 0.0), 1e-6).unwrap();
    let hollow = Brep::of(&shell(&block, &[low], 0.15).unwrap());
    let below = |r: f64, h: f64| r * r * (PI - (h / r).acos()) + h * (r * r - h * h).sqrt();
    close(hollow.volume, 3.0 * (4.0 - below(0.5, 0.3)) - 2.7 * (1.7 * 1.85 - below(0.65, 0.15)));
}

/// A chamfer or fillet at the end of a cylinder keeps its size when that gets another radius.
#[test]
fn a_cylinder_gets_another_radius() {
    let mut r = Registry::default();
    for (round, volume) in [
        (
            Blend::Chamfer(0.1),
            2.9 * 0.4925f64.powi(2) + 0.1 * (0.4925 * 0.4925 + 0.4925 * 0.3925 + 0.3925 * 0.3925) / 3.0,
        ),
        // The round is half a disc's quarter further in, by Pappus.
        (Blend::Fillet(0.1), {
            let middle = 0.3925 + 4.0 * 0.1 / (3.0 * PI);
            2.9 * 0.4925f64.powi(2) + 0.1 * 0.3925 * 0.3925 + 2.0 * middle * 0.25 * PI * 0.01
        }),
    ] {
        let shaft = rod(&mut r, 0.0, 0.0, 0.5, 0.0, 3.0);
        let b = Brep::of(&blended(&mut r, &shaft, round, |e| e.points[0].z > 2.9));
        let side = b.face_at(v3(0.5, 0.0, 1.0), 1e-3).unwrap();
        let narrow = Brep::of(&resize(&b, &[side], 0.4925, |l| l.starts_with("blend")).unwrap());
        assert_eq!(counts(&narrow), counts(&b));
        close(narrow.volume, PI * volume);
    }
    // A shaft that is much thinner than its thread, and the volume that Fusion has for it.
    let thin = rod(&mut r, 0.0, 0.0, 0.45, 0.0, 3.0);
    let b = Brep::of(&blended(&mut r, &thin, Blend::Fillet(0.05), |e| e.points[0].z > 2.9));
    let side = b.face_at(v3(0.45, 0.0, 1.0), 1e-3).unwrap();
    let wide = Brep::of(&resize(&b, &[side], 0.4925, |_| true).unwrap()).volume;
    assert!((wide - 2.284_416).abs() < 1e-6, "{wide}");
    // A bore does not get wider than the block it is in.
    let block =
        combine(&cuboid(V3::ZERO, v3(2.0, 2.0, 1.0)), &rod(&mut r, 1.0, 1.0, 0.5, -1.0, 2.0), Op::Difference).unwrap();
    let b = Brep::of(&block);
    let bore = b.face_at(v3(1.5, 1.0, 0.5), 1e-3).unwrap();
    close(Brep::of(&resize(&b, &[bore], 0.9, |_| false).unwrap()).volume, 4.0 - 0.81 * PI);
    let got = resize(&b, &[bore], 1.5, |_| false);
    assert!(matches!(got, Err(KernelError::Unsupported(_))), "{got:?}");
}

/// It comes out as if it was drawn with that radius, whatever else was cut from it.
#[test]
fn a_shaft_that_is_cut_gets_another_radius() {
    type Cut = fn(&mut Registry, Solid) -> Solid;
    let flat: Cut = |_, s| combine(&s, &cuboid(v3(0.35, -1.0, -1.0), v3(2.35, 1.0, 4.0)), Op::Difference).unwrap();
    let hole: Cut = |r, s| bored(r, &s, 0.0, 1.0, 0.1);
    // Its side passes facets of the shaft.
    let beside: Cut = |r, s| bored(r, &s, 0.1006, 1.54, 0.17);
    for (which, cut) in [flat, hole, beside].into_iter().enumerate() {
        for round in [Blend::Chamfer(0.08), Blend::Fillet(0.05)] {
            let made = |radius: f64| {
                learned(|r| {
                    let shaft = rod(r, 0.0, 0.0, radius, 0.0, 3.0);
                    let shaft = blended(r, &shaft, round, |e| e.points[0].z > 2.9);
                    cut(r, shaft)
                })
            };
            for (from, to) in [(0.5, 0.4925), (0.48, 0.4925)] {
                if (which, from, round) == (0, 0.48, Blend::Fillet(0.05)) {
                    continue; // is refused: the flat gets wider than the facets of the round
                }
                let (drawn, wanted) = (made(from), made(to));
                let side = drawn.face_at(v3(-from, 0.0, 0.3), 1e-3).unwrap();
                let got = resize(&drawn, &[side], to, |l| l.starts_with("blend"));
                let got = Brep::of(&got.unwrap_or_else(|e| panic!("{which} {round:?} {from}: {e}")));
                assert_eq!(counts(&got), counts(&wanted), "{which} {round:?} {from}");
                close(got.volume, wanted.volume);
            }
        }
    }
}

/// Two bars cut from a shaft leave a sliver that is gone between the two radii, or an edge that comes out there.
#[test]
fn a_shaft_does_not_lose_a_sliver() {
    let up = |x: f64, y: f64| Frame::new(v3(x, y, 0.0), V3::Z, V3::X);
    let sliver = [(up(0.84, -0.72), 0.53), (Frame::new(v3(0.14, 0.0, 0.33), V3::Y, V3::Z), 0.59)];
    let edge =
        [(up(0.626_047, -0.691_389), 0.279_028), (Frame::new(v3(0.0, -0.676_378, 0.835), V3::X, V3::Y), 0.094_481)];
    for (from, to, high, bars, lumps) in [(1.39, 1.3442, 2.46, sliver, 2), (0.883, 0.843_25, 1.032, edge, 1)] {
        let shaft = learned(|registry| {
            let shaft = rod(registry, 0.0, 0.0, from, 0.0, high);
            bars.iter().fold(shaft, |s, (at, r)| {
                let bar = prism(registry, at, &Profile::new(vec![disc(0.0, 0.0, *r)]), -9.0, 9.0, 0.0, &ends());
                combine(&s, &bar.unwrap(), Op::Difference).unwrap()
            })
        });
        assert_eq!(shaft.solid.lumps().len(), lumps);
        let least = shaft.solid.lumps().iter().map(Brep::of).min_by(|a, b| a.volume.total_cmp(&b.volume)).unwrap();
        let is_side = |f: &usize| matches!(least.surface(*f), Surface::Cylinder { r, .. } if (r - from).abs() < 1e-9);
        let sides: Vec<usize> = (0..least.faces.len()).filter(is_side).collect();
        let got = resize(&least, &sides, to, |_| false);
        assert!(matches!(got, Err(KernelError::Unsupported(_))), "{from}");
    }
}

/// In Fusion a round that goes over into the cylinder moves along with it, however it was made, and a
/// cone only when it is a chamfer.
#[test]
fn a_round_moves_along_and_a_drawn_cone_stays() {
    let line = |a: V2, b: V2| (Curve::Line { a, b }, label("line"));
    let turned = |end: (Curve, Label)| {
        let (from, to) = (end.0.at(0.0), end.0.at(1.0));
        let (low, foot) = (v2(0.0, 0.0), v2(0.5, 0.0));
        let tip = v2(0.0, to.y);
        let outline = vec![line(low, foot), line(foot, from), end, line(to, tip), line(tip, low)];
        let outline = Profile::new(vec![outline]);
        Brep::of(&revolve(&mut Registry::default(), &Frame::WORLD, &outline, 0.0, TAU, &ends()).unwrap())
    };
    let arc = Curve::Arc { c: v2(0.4, 2.9), r: 0.1, start: 0.0, sweep: PI / 2.0 };
    for (shape, volume) in [
        (turned((arc, label("line"))), 2.279_699),
        (turned(line(v2(0.5, 2.9), v2(0.4, 3.0))), 2.273_629),
        (turned(line(v2(0.5, 2.0), v2(0.2, 3.0))), 1.932_141),
    ] {
        let side = shape.face_at(v3(0.5, 0.0, 1.0), 1e-3).unwrap();
        let got = Brep::of(&resize(&shape, &[side], 0.4925, |_| false).unwrap());
        assert!((got.volume - volume).abs() < 1e-6, "{} is not {volume}", got.volume);
    }
}

/// Fusion was not asked what becomes of a pipe where only one of its legs gets wider or narrower.
#[test]
fn a_leg_of_a_bent_rod_keeps_its_radius() {
    let sharp = [line(V3::ZERO, v3(3.0, 0.0, 0.0)), line(v3(3.0, 0.0, 0.0), v3(3.0, 3.0, 0.0))];
    for path in [&bend()[..], &sharp] {
        let rod = along(&mut Registry::default(), V3::ZERO, V3::X, vec![disc(0.0, 0.0, 0.5)], path).unwrap();
        let leg = rod.face_at(v3(1.0, 0.0, 0.5), 1e-3).unwrap();
        for radius in [0.4925, 0.51] {
            let got = resize(&rod, &[leg], radius, |_| false);
            assert!(matches!(got, Err(KernelError::Unsupported(_))), "{radius}");
        }
    }
}

/// The corners of the flat slide along its round edges, past the points that are there.
#[test]
fn a_shaft_with_a_flat_gets_another_radius() {
    let mut r = Registry::default();
    let shaft = rod(&mut r, 0.0, 0.0, 0.5, 0.0, 5.0);
    for deep in (0..40).map(|i| 0.05 + 0.01 * f64::from(i)) {
        let cut = combine(&shaft, &cuboid(v3(-2.0, deep, 1.7), v3(2.0, 2.0, 2.7)), Op::Difference).unwrap();
        let b = Brep::of(&cut);
        let side = b.face_at(v3(0.0, -0.5, 1.0), 1e-3).unwrap();
        for radius in [0.4785, 0.4925, 0.4988, 0.51] {
            let made = Brep::of(&resize(&b, &[side], radius, |_| false).unwrap());
            assert_eq!(counts(&made), counts(&b), "{deep} {radius}");
            let segment = radius * radius * (deep / radius).acos() - deep * (radius * radius - deep * deep).sqrt();
            close(made.volume, 5.0 * PI * radius * radius - segment);
        }
    }
}

/// Where all of the start of one is put on all of the end of another, the circle runs as it did on both.
#[test]
fn a_whole_end_that_is_joined_keeps_the_way_of_its_edge() {
    let mut registry = Registry::default();
    let round = Profile::new(vec![vec![(Curve::circle(v2(0.0, 0.0), 2.0), "side".into())]]);
    let mut part =
        |from: f64, to: f64, taper: f64| prism(&mut registry, &Frame::WORLD, &round, from, to, taper, &ends()).unwrap();
    let (low, high) = (part(0.0, 1.0, 0.0), part(1.0, 3.0, -0.2));
    let between = |solid: &Solid| {
        let edges = Brep::of(solid).edges;
        edges.into_iter().find(|e| e.points.iter().all(|p| (p.z - 1.0).abs() < 1e-9)).unwrap().heads().z
    };
    assert_eq!(between(&low), between(&high));
    assert_eq!(between(&combine(&low, &high, Op::Union).unwrap()), between(&low));
    assert_eq!(between(&combine(&high, &low, Op::Union).unwrap()), between(&high));
}

#[test]
fn solids_unite_as_they_do_one_at_a_time() {
    let mut registry = Registry::default();
    let block = |x: f64, y: f64, r: f64| cuboid(v3(x - r, y - r, 0.0), v3(x + r, y + r, 1.0));
    let mut seed = 7u64;
    let mut random = |upto: f64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64 * upto
    };
    let mut rows: Vec<Vec<Solid>> = Vec::new();
    // On a grid: clear of one another, a hair apart, side by side, and overlapping.
    for step in [1.5, 1.0 + 1e-6, 1.0, 0.8] {
        let at = |i: usize| ((i % 5) as f64 * step, (i / 5) as f64 * step);
        rows.push((0..20).map(|i| rod(&mut registry, at(i).0, at(i).1, 0.5, 0.0, 1.0)).collect());
        rows.push((0..20).map(|i| block(at(i).0, at(i).1, 0.5)).collect());
    }
    // Anywhere, so that parts get in between, and join what was apart.
    for wide in [4.0, 8.0, 16.0, 16.0, 30.0] {
        let mut one = |i: usize| {
            let (x, y, r) = (random(wide), random(wide), 0.2 + random(0.6));
            if i.is_multiple_of(3) { block(x, y, r) } else { rod(&mut registry, x, y, r, 0.0, 1.0 + random(1.0)) }
        };
        rows.push((0..30).map(&mut one).collect());
    }
    // A ring with things in it: their boxes meet, but they do not.
    let ring = combine(
        &rod(&mut registry, 0.0, 0.0, 5.0, 0.0, 1.0),
        &rod(&mut registry, 0.0, 0.0, 4.0, -1.0, 2.0),
        Op::Difference,
    );
    let inside = rows[0].clone();
    rows.push([ring.unwrap()].into_iter().chain(inside).chain([block(9.0, 9.0, 1.0)]).collect());
    // Balls and rods that go a few µm into blocks, or not quite, by less than what their facets show.
    let arc = Curve::Arc { c: v2(0.0, 0.0), r: 2.0, start: -PI / 2.0, sweep: PI };
    let half =
        Profile::new(vec![vec![(arc, label("a")), (Curve::Line { a: v2(0.0, 2.0), b: v2(0.0, -2.0) }, label("b"))]]);
    let ball = revolve(&mut registry, &Frame::WORLD, &half, 0.0, TAU, &ends()).unwrap();
    for deep in [1e-3, 3e-4, -3e-4] {
        let mut row: Vec<Solid> = (0..10)
            .map(|i| cuboid(v3(-2.0, 5.0 * f64::from(i), 0.0), v3(2.0, 5.0 * f64::from(i) + 4.0, 1.0)))
            .collect();
        row.extend((0..10).map(|i| {
            let there = Frame::translation(v3(0.0, 5.0 * f64::from(i) + 2.0, 3.0 - deep));
            let turned = there.then(&Frame::rotation(V3::ZERO, V3::X, f64::from(i) * 1.9f64.to_radians()));
            let lying = turned.then(&Frame::rotation(V3::ZERO, V3::X, PI / 2.0));
            if i % 2 == 0 { ball.moved(&turned) } else { rod(&mut registry, 0.0, 0.0, 2.0, -0.5, 0.5).moved(&lying) }
        }));
        rows.push(row.clone());
        // And the first two on their own.
        rows.push(vec![row[2].clone(), row[12].clone()]);
    }
    let mut beside = 0;
    for (n, parts) in rows.iter().enumerate() {
        let (mut one_by_one, mut united) = (Ok(Solid::default()), Ok(United::default()));
        for (i, part) in parts.iter().enumerate() {
            one_by_one = one_by_one.and_then(|whole| combine(&whole, part, Op::Union));
            united = united.and_then(|mut all: United| all.add(part).map(|()| all));
            match (&one_by_one, &united) {
                (Ok(a), Ok(b)) => {
                    assert!(a.is_exactly(&b.whole), "row {n}, part {i}");
                    beside += usize::from(b.ready);
                }
                (a, b) => assert_eq!(a.as_ref().err(), b.as_ref().err(), "row {n}, part {i}"),
            }
        }
    }
    assert!(beside > 40, "only {beside} were quick");
}

/// The curves of an outline that goes on through several corners, by the names `c0`, `c1` ...
fn chain(corners: &[(f64, f64)]) -> Loop {
    let at = |i: usize| v2(corners[i % corners.len()].0, corners[i % corners.len()].1);
    (0..corners.len()).map(|i| (Curve::Line { a: at(i), b: at(i + 1) }, label(&format!("c{i}")))).collect()
}

/// A circle in arcs that begin at these degrees, by the names `c9`, `c10` ...
fn ring(at: &[f64], sweep: f64) -> Loop {
    let next = |i: usize| at.get(i + 1).copied().unwrap_or(at[0] + sweep.signum() * 360.0);
    let arc = |i: usize| {
        let [from, to] = [at[i], next(i)].map(f64::to_radians);
        Curve::Arc { c: v2(3.0, 2.0), r: 1.0, start: from, sweep: to - from }
    };
    (0..at.len()).map(|i| (arc(i), label(&format!("c{}", 9 + i)))).collect()
}

fn joined(outline: Loop) -> Loop {
    Profile { loops: vec![outline] }.joined().loops.remove(0)
}

fn names(outline: &Loop) -> Vec<&str> {
    outline.iter().map(|(_, name)| &**name).collect()
}

#[test]
fn pieces_of_one_line_or_circle_are_one_side() {
    let corners = [(0.0, 0.0), (2.0, 0.0), (5.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
    // Wherever the outline begins, the side has the same ends and the same name.
    for first in 0..corners.len() {
        let mut outline = chain(&corners);
        outline.rotate_left(first);
        let sides = joined(outline);
        assert_eq!(sides.len(), 4, "from {first}");
        let long = sides.iter().find(|(_, name)| &**name == "c0+c1+c2").unwrap();
        assert_eq!(long.0, Curve::Line { a: v2(0.0, 0.0), b: v2(6.0, 0.0) });
        assert!((0..4).all(|i| sides[i].0.at(1.0) == sides[(i + 1) % 4].0.at(0.0)));
    }
    for sweep in [1.0, -1.0] {
        for at in [&[0.0, 180.0][..], &[20.0, 140.0, 260.0], &[30.0, 90.0]] {
            let at: Vec<f64> = at.iter().map(|a| a * sweep).collect();
            let whole = joined(ring(&at, sweep));
            assert!(whole.len() == 1 && whole[0].0.is_circle(), "{whole:?}");
            // `c9` was drawn before `c10`.
            assert_eq!(names(&whole), [["c9", "c10", "c11"][..at.len()].join("+")]);
        }
    }
    let solid = prism(
        &mut Registry::default(),
        &Frame::WORLD,
        &Profile::new(vec![chain(&corners), ring(&[0.0, 180.0], 1.0)]).joined(),
        0.0,
        1.0,
        0.0,
        &ends(),
    );
    let b = Brep::of(&solid.unwrap());
    assert_eq!(counts(&b), (7, 14, 10));
    close(b.volume, 24.0 - PI);
}

#[test]
fn what_only_nearly_goes_on_stays_in_pieces() {
    // Fusion takes the first two for one line at an angle of 8e-11 between them, and not at 1.2e-10.
    for (angle, sides) in [(8e-11, 4), (1.2e-10, 5)] {
        let bent = [(0.0, 0.0), (2.0, angle / -0.75), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
        assert_eq!(joined(chain(&bent)).len(), sides, "{angle}");
    }
    // Out and back again is no line that goes on.
    let back = [(0.0, 0.0), (6.0, 0.0), (2.0, 0.0), (2.0, 4.0), (0.0, 4.0)];
    assert_eq!(joined(chain(&back)).len(), 5);
    let half = |x: f64, r: f64, start: f64, sweep: f64| Curve::Arc { c: v2(x, 0.0), r, start, sweep };
    // Another radius, another centre, and the other way round.
    let others = [half(0.0, 1.0 + 2e-6, PI, PI), half(2e-6, 1.0, PI, PI), half(-2.0, 1.0, 0.0, -PI)];
    for (other, sides) in others.map(|other| (other, 2)).into_iter().chain([(half(9e-7, 1.0, PI, PI), 1)]) {
        let outline = vec![(half(0.0, 1.0, 0.0, PI), label("a")), (other, label("b"))];
        assert_eq!(joined(outline).len(), sides, "{other:?}");
    }
    // The line after an arc begins where the whole arc ends.
    let (one, two) = (half(0.0, 1.0, -PI / 2.0, PI / 2.0), half(5e-7, 1.0, 0.0, PI / 2.0));
    let line = |a, b| (Curve::Line { a, b }, label("line"));
    let corners = [two.at(1.0), v2(-2.0, 1.0), v2(-2.0, -1.0), one.at(0.0)];
    let sides = joined(
        [vec![(one, label("a")), (two, label("b"))], corners.windows(2).map(|w| line(w[0], w[1])).collect()].concat(),
    );
    assert_eq!(names(&sides), ["a+b", "line", "line", "line"]);
    assert!((0..4).all(|i| sides[i].0.at(1.0).dist(sides[(i + 1) % 4].0.at(0.0)) < 1e-15));
    // As it was, to the last bit.
    assert_eq!(joined(rect(0.0, 0.0, 3.0, 2.0)), rect(0.0, 0.0, 3.0, 2.0));
}
