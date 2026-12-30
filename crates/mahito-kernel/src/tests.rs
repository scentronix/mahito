use std::f64::consts::{PI, TAU};

use crate::*;

fn label(text: &str) -> Label {
    text.into()
}

fn ends() -> Ends {
    Ends { start: label("start"), end: label("end"), ranks: [-1, 1] }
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
