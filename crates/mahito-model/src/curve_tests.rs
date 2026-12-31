//! Ellipses and splines in sketches, against what Fusion makes of them.

use mahito_kernel::curves::{Drawn, Oval, meets};
use mahito_kernel::{V2, v2};

use crate::doc::{PlaneRef, Quantity};
use crate::sketch::{Constraint, Dimension, Measure, Rule, Shape, Sketch};

fn sketch() -> Sketch {
    Sketch::new(PlaneRef::Origin("XY".into()))
}

fn points(s: &mut Sketch, at: &[(f64, f64)]) -> Vec<String> {
    at.iter().map(|&(x, y)| s.add_point(v2(x, y))).collect()
}

fn spline(s: &mut Sketch, at: &[(f64, f64)], closed: bool) -> String {
    let points = points(s, at);
    s.add_curve(Shape::Spline { points, closed })
}

fn line(s: &mut Sketch, a: (f64, f64), b: (f64, f64)) -> String {
    let [start, end] = [a, b].map(|p| s.add_point(v2(p.0, p.1)));
    s.add_curve(Shape::Line { start, end })
}

/// About (2, 3), 3 long and 1.5 high.
fn ellipse(s: &mut Sketch) -> String {
    let at = points(s, &[(2.0, 3.0), (-1.0, 3.0), (5.0, 3.0), (2.0, 4.5), (2.0, 1.5)]);
    let [centre, ends @ ..] = <[String; 5]>::try_from(at).unwrap();
    s.add_curve(Shape::Ellipse { centre, ends, major: [3.0, 0.0], minor: 1.5 })
}

fn arc(s: &mut Sketch, c: V2, major: V2, minor: f64, start: f64, sweep: f64) -> String {
    let oval = Drawn::Oval(Oval { c, major, minor, start, sweep });
    let [centre, start, end] = [c, oval.at(0.0), oval.at(1.0)].map(|p| s.add_point(p));
    s.add_curve(Shape::EllipseArc { centre, start, end, major: [major.x, major.y], minor })
}

fn rule(s: &mut Sketch, rule: Rule, on: &[&str]) {
    let (id, on) = (s.fresh("k"), on.iter().map(|x| (*x).to_owned()).collect());
    s.constraints.push(Constraint { id, rule, on, strength: None });
}

fn dim(s: &mut Sketch, measure: Measure, on: &str) {
    let (value, on) = (Quantity::default(), vec![on.to_owned()]);
    s.dimensions.push(Dimension { value, measure, on, text: [0.0; 2], way: None });
}

fn radii(s: &Sketch, id: &str) -> (V2, V2, f64) {
    let Drawn::Oval(o) = s.geometry(s.curve(id).unwrap()) else { panic!("{id} is no ellipse") };
    (o.c, o.major, o.minor)
}

fn near(a: V2, b: (f64, f64)) {
    assert!(a.dist(v2(b.0, b.1)) < 1e-9, "{a:?} is not {b:?}");
}

/// As measured in Fusion: the point goes to the curve, and the curve stays.
#[test]
fn a_point_goes_to_the_curve_it_is_put_on() {
    let mut s = sketch();
    let e = ellipse(&mut s);
    let p = s.add_point(v2(4.0, 5.0));
    rule(&mut s, Rule::Coincident, &[&p, &e]);
    s.solve(&[]).unwrap();
    near(s.at(&p), (3.727_536_422_003_484, 4.226_337_831_783_253));
    assert_eq!(radii(&s, &e), (v2(2.0, 3.0), v2(3.0, 0.0), 1.5));
    let mut s = sketch();
    let c = spline(&mut s, &[(0.0, 0.0), (1.0, 2.0), (4.0, 1.0)], false);
    let p = s.add_point(v2(2.5, 3.0));
    rule(&mut s, Rule::Coincident, &[&p, &c]);
    s.solve(&[]).unwrap();
    near(s.at(&p), (2.166_777_705_325_739, 1.950_792_889_328_308_4));
    near(s.at("p2"), (1.0, 2.0));
    assert_eq!(s.freedom(&[]), Ok(7));
    // Where a point that cannot move would take the curve is not known.
    s.points.last_mut().unwrap().at = [2.0, 3.0];
    s.points.last_mut().unwrap().fixed = true;
    assert_eq!(s.solve(&[]).unwrap_err().error.code, "NEEDS_FUSION");
    // The curve bends for none, however far the point is.
    for (at, p) in
        [([(5.0, 1.0), (0.0, 0.0), (10.0, 5.0)], (9.0, 9.0)), ([(1.0, 4.0), (0.0, 5.0), (2.0, 9.0)], (8.0, 0.0))]
    {
        let mut s = sketch();
        let c = spline(&mut s, &at, false);
        let p = s.add_point(v2(p.0, p.1));
        rule(&mut s, Rule::Coincident, &[&p, &c]);
        let there = s.geometry(s.curve(&c).unwrap());
        let nearest = there.at(there.nearest(s.at(&p)));
        s.solve(&[]).unwrap();
        near(s.at(&p), (nearest.x, nearest.y));
        for (i, at) in at.iter().enumerate() {
            near(s.at(&format!("p{}", i + 1)), *at);
        }
    }
}

/// As measured in Fusion. Where two ways out are as long it takes one side.
#[test]
fn a_point_in_the_middle_of_a_curve_goes_to_it() {
    for (from, to) in [
        ((2.0, 3.0), (2.0, 4.5)),
        ((2.5, 3.0), (2.666_666_666_666_667, 4.462_494_064_565_353_5)),
        ((2.0, 3.4), (2.0, 4.5)),
        ((1.0, 3.0), (0.666_666_666_666_666_7, 4.343_709_624_716_425)),
        ((2.4, 3.2), (2.510_317_129_726_443_5, 4.478_138_730_558_449)),
        ((8.0, 8.0), (4.558_213_214_966_087, 3.783_508_957_634_321_5)),
        ((-3.0, 0.0), (-0.681_308_503_941_018_3, 2.327_210_154_154_066_4)),
    ] {
        let mut s = sketch();
        let e = ellipse(&mut s);
        let p = s.add_point(v2(from.0, from.1));
        rule(&mut s, Rule::Coincident, &[&p, &e]);
        s.solve(&[]).unwrap();
        near(s.at(&p), to);
        assert_eq!(radii(&s, &e), (v2(2.0, 3.0), v2(3.0, 0.0), 1.5));
    }
}

/// As measured in Fusion: the end the dimension begins at stays, and the other radius too.
#[test]
fn a_dimension_along_an_axis_moves_the_centre() {
    let mut s = sketch();
    let e = ellipse(&mut s);
    dim(&mut s, Measure::Distance, "p2");
    s.dimensions[0].on.push("p3".into());
    s.solve(&[8.0]).unwrap();
    let (c, major, minor) = radii(&s, &e);
    near(c, (3.0, 3.0));
    near(major, (4.0, 0.0));
    assert!((minor - 1.5).abs() < 1e-9);
}

/// Fusion does this in ways that no rule was found for.
#[test]
fn ellipses_do_not_go_where_fusion_would_not_put_them() {
    let lead = |s: &mut Sketch| {
        let l = line(s, (-1.0, 5.0), (6.0, 5.4));
        s.points.iter_mut().rev().take(2).for_each(|p| p.fixed = true);
        l
    };
    let mut s = sketch();
    let e = ellipse(&mut s);
    let l = lead(&mut s);
    rule(&mut s, Rule::Tangent, &[&l, &e]);
    assert_eq!(s.solve(&[]).unwrap_err().error.code, "NEEDS_FUSION");
    // About its centre there are two ways to turn.
    s.points[1].fixed = true;
    assert_eq!(s.solve(&[]).unwrap_err().error.code, "NEEDS_FUSION");
    // With an end of an axis fixed too, the line moves.
    s.points[3].fixed = true;
    s.points.iter_mut().rev().take(2).for_each(|p| p.fixed = false);
    s.solve(&[]).unwrap();
    near(s.at("p3"), (5.0, 3.0));
    near(s.at("p4"), (2.0, 4.5));
    let mut s = sketch();
    arc(&mut s, v2(2.0, 3.0), v2(3.0, 0.0), 1.5, 0.4, 1.8);
    s.points[1].fixed = true;
    dim(&mut s, Measure::DistanceX, "p1");
    s.dimensions[0].on.push("p2".into());
    let now = s.at("p2").x - 2.0;
    s.solve(&[now]).unwrap();
    assert_eq!(s.solve(&[now + 0.3]).unwrap_err().error.code, "NEEDS_FUSION");
}

/// Neither does it say where these go: nobody measured it, or there is more than one way.
#[test]
fn what_holds_an_axis_does_not_move_an_ellipse() {
    let drawn = |major: (f64, f64)| {
        let mut s = sketch();
        whole(&mut s, (0.0, 0.0), major, 1.25_f64.sqrt());
        s
    };
    let refused = |mut s: Sketch, values: &[f64], what: &str| match s.solve(values) {
        Err(why) => assert_eq!(why.error.code, "NEEDS_FUSION", "{what}"),
        Ok(()) => panic!("{what}: {s:?}"),
    };
    // Its ends are p2 to p5: of the first axis, and of the other.
    let between = |s: &mut Sketch, measure: Measure, a: &str, b: &str| {
        dim(s, measure, a);
        s.dimensions.last_mut().unwrap().on.push(b.into());
    };
    let mut s = drawn((2.0, 1.0));
    between(&mut s, Measure::DistanceY, "p5", "p3");
    refused(s.clone(), &[4.0], "a dimension between the ends of both axes");
    s.points[1].fixed = true;
    refused(s, &[4.0], "the same with the centre fixed");
    let mut s = drawn((2.0, 1.0));
    between(&mut s, Measure::DistanceX, "p2", "p3");
    refused(s, &[5.0], "a level dimension along a slanted axis");
    let mut s = drawn((2.0, 1.0));
    between(&mut s, Measure::Distance, "p1", "p3");
    refused(s, &[3.0], "a dimension from the centre to an end");
    let mut s = drawn((2.0, 0.0));
    let axis = s.add_curve(Shape::Line { start: "p2".into(), end: "p3".into() });
    rule(&mut s, Rule::Horizontal, &[&axis]);
    let l = line(&mut s, (-5.0, 1.0), (5.0, 2.0));
    s.points.iter_mut().rev().take(2).for_each(|p| p.fixed = true);
    rule(&mut s, Rule::Coincident, &["p3", &l]);
    refused(s, &[], "an end on a line, of one that can't turn");
    // Along a level axis it is as one from end to end.
    let mut s = drawn((2.0, 0.0));
    between(&mut s, Measure::DistanceX, "p2", "p3");
    s.solve(&[5.0]).unwrap();
    near(s.at("p2"), (-2.0, 0.0));
    near(s.at("p3"), (3.0, 0.0));
    for fixed in [false, true] {
        let mut s = drawn((2.0, 1.0));
        s.points[1].fixed = fixed;
        let l = line(&mut s, (-5.0, 1.2), (5.0, 1.4));
        s.points.iter_mut().rev().take(2).for_each(|p| p.fixed = true);
        rule(&mut s, Rule::Coincident, &["p3", &l]);
        refused(s, &[], "an end on a line");
        let mut s = drawn((2.0, 1.0));
        s.points[1].fixed = fixed;
        let p = s.add_point(v2(5.0, 1.2));
        s.points.last_mut().unwrap().fixed = true;
        rule(&mut s, Rule::LevelPoints, &["p3", &p]);
        refused(s, &[], "an end level with a point");
    }
    // Turning about a fixed centre is measured, and moving a centre is moving a point.
    let mut s = drawn((2.0, 1.0));
    let axis = s.add_curve(Shape::Line { start: "p2".into(), end: "p3".into() });
    rule(&mut s, Rule::Horizontal, &[&axis]);
    refused(s.clone(), &[], "turning one that can move");
    s.points[1].fixed = true;
    s.solve(&[]).unwrap();
    near(s.at("p3"), (5.0_f64.sqrt(), 0.0));
    s.points[1].fixed = false;
    between(&mut s, Measure::DistanceX, "p0", "p1");
    s.solve(&[1.0]).unwrap();
    near(s.at("p3"), (1.0 + 5.0_f64.sqrt(), 0.0));
}

/// A point that is fixed is not moved by hand, and neither is what hangs on it.
#[test]
fn an_ellipse_stays_where_its_centre_is_fixed() {
    let mut s = sketch();
    ellipse(&mut s);
    s.points[1].fixed = true;
    let before = s.clone();
    s.shift("p1", v2(0.7, 0.3));
    assert_eq!(s, before);
}

#[test]
fn an_ellipse_has_a_centre_a_direction_and_two_radii() {
    let mut s = sketch();
    let e = ellipse(&mut s);
    assert_eq!(s.freedom(&[]), Ok(5));
    dim(&mut s, Measure::MajorRadius, &e);
    dim(&mut s, Measure::MinorRadius, &e);
    assert_eq!(s.read(Measure::MajorRadius, std::slice::from_ref(&e)), Ok(3.0));
    s.solve(&[4.0, 1.0]).unwrap();
    let (c, major, minor) = radii(&s, &e);
    near(c, (2.0, 3.0));
    near(major, (4.0, 0.0));
    assert!((minor - 1.0).abs() < 1e-12);
    near(s.at("p3"), (6.0, 3.0));
    near(s.at("p4"), (2.0, 4.0));
    s.points[1].fixed = true;
    assert_eq!(s.freedom(&[4.0, 1.0]), Ok(1));
    // With all its points fixed an arc can still get other radii, as in Fusion.
    let mut s = sketch();
    arc(&mut s, v2(2.0, 3.0), v2(3.0, 0.0), 1.5, 0.4, 1.8);
    assert_eq!(s.freedom(&[]), Ok(7));
    s.points.iter_mut().for_each(|p| p.fixed = true);
    assert_eq!(s.freedom(&[]), Ok(1));
}

#[test]
fn ellipses_touch_lines_and_circles() {
    let mut s = sketch();
    let e = ellipse(&mut s);
    s.points.iter_mut().for_each(|p| p.fixed = true);
    let l = line(&mut s, (-1.0, 5.0), (6.0, 5.4));
    rule(&mut s, Rule::Tangent, &[&l, &e]);
    s.solve(&[]).unwrap();
    let (_, major, minor) = radii(&s, &e);
    assert!((major.len() - 3.0).abs() < 1e-9 && (minor - 1.5).abs() < 1e-9, "it keeps its radii: {major:?} {minor}");
    let touch = |s: &Sketch, a: &str, b: &str| {
        let found = meets(&s.geometry(s.curve(a).unwrap()), &s.geometry(s.curve(b).unwrap()));
        let first = found.first().copied().unwrap_or_else(|| panic!("{a} does not touch {b}"));
        assert!(found.iter().all(|f| (f.0 - first.0).abs() < 1e-3), "{found:?}");
    };
    touch(&s, &e, &l);
    for (at, r) in [((6.0, 6.0), 1.0), ((1.5, 3.2), 0.4), ((2.2, 3.1), 4.0)] {
        let mut s = sketch();
        let e = ellipse(&mut s);
        s.points.iter_mut().for_each(|p| p.fixed = true);
        let centre = s.add_point(v2(at.0, at.1));
        let c = s.add_curve(Shape::Circle { centre, radius: r });
        rule(&mut s, Rule::Tangent, &[&c, &e]);
        s.solve(&[]).unwrap();
        touch(&s, &e, &c);
    }
    // At an end they share, the arc runs on along the line.
    let mut s = sketch();
    let a = arc(&mut s, v2(2.0, 3.0), v2(3.0, 0.0), 1.5, 0.4, 1.8);
    s.points.iter_mut().for_each(|p| p.fixed = true);
    let (end, other) = ("p3".to_owned(), s.add_point(v2(-3.0, 5.0)));
    let l = s.add_curve(Shape::Line { start: end, end: other.clone() });
    rule(&mut s, Rule::Tangent, &[&l, &a]);
    s.solve(&[]).unwrap();
    let run = s.geometry(s.curve(&a).unwrap()).run(1.0);
    assert!(run.cross((s.at(&other) - s.at("p3")).unit()).abs() < 1e-9);
}

#[test]
fn curves_are_mirrored_in_a_line() {
    let mut s = sketch();
    let (e, f) = (ellipse(&mut s), whole(&mut s, (9.0, -4.0), (2.0, 1.0), 1.0));
    let (c, d) = (
        spline(&mut s, &[(0.0, 0.0), (1.0, 2.0), (4.0, 1.0)], false),
        spline(&mut s, &[(4.0, -2.2), (1.0, -4.0), (0.3, -2.0)], false),
    );
    let l = line(&mut s, (0.0, -1.0), (8.0, -1.0));
    s.points.iter_mut().rev().take(2).for_each(|p| p.fixed = true);
    rule(&mut s, Rule::Symmetry, &[&e, &f, &l]);
    // Which of two moves is not known, unless one is fixed.
    assert_eq!(s.clone().solve(&[]).unwrap_err().error.code, "NEEDS_FUSION");
    s.points[1..6].iter_mut().for_each(|p| p.fixed = true);
    rule(&mut s, Rule::Symmetry, &[&c, &d, &l]);
    s.solve(&[]).unwrap();
    let ((p, u, r), (q, v, t)) = (radii(&s, &e), radii(&s, &f));
    near(v2(p.x, -2.0 - p.y), (q.x, q.y));
    assert!(u.unit().cross(v2(v.x, -v.y).unit()).abs() < 1e-9);
    assert!((u.len() - v.len()).abs() < 1e-9 && (r - t).abs() < 1e-9);
    let [one, two] = [&c, &d].map(|id| s.geometry(s.curve(id).unwrap()));
    let (a, b) = (one.at(0.3), two.at(0.7));
    near(v2(a.x, -2.0 - a.y), (b.x, b.y));
}

/// Regions with such a curve round them are told from those without.
#[test]
fn they_part_a_sketch() {
    let mut s = sketch();
    let p = points(&mut s, &[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
    for i in 0..4 {
        s.add_curve(Shape::Line { start: p[i].clone(), end: p[(i + 1) % 4].clone() });
    }
    assert_eq!(s.profiles(str::to_owned).unwrap().iter().filter(|f| !f.is_free()).count(), 1);
    let c = s.add_point(v2(8.0, 0.0));
    s.add_curve(Shape::Circle { centre: c, radius: 1.0 });
    spline(&mut s, &[(1.0, -1.0), (2.0, 1.0), (1.0, 3.0)], false);
    let found = s.profiles(str::to_owned).unwrap();
    assert_eq!(found.iter().map(|f| f.is_free()).collect::<Vec<_>>(), [true, true, false]);
    // A closed spline that crosses itself has a region in each of its loops.
    let mut s = sketch();
    spline(&mut s, &[(0.0, 0.0), (4.0, 2.0), (4.0, 0.0), (0.0, 2.0)], true);
    assert_eq!(s.profiles(str::to_owned).unwrap().len(), 2);
    // An ellipse that touches two sides of a square leaves its corners.
    let mut s = sketch();
    ellipse(&mut s);
    let p = points(&mut s, &[(-1.0, 1.5), (5.0, 1.5), (5.0, 4.5), (-1.0, 4.5)]);
    for i in 0..4 {
        s.add_curve(Shape::Line { start: p[i].clone(), end: p[(i + 1) % 4].clone() });
    }
    assert_eq!(s.profiles(str::to_owned).unwrap().len(), 5);
    // Fusion measures 1.8588 cm² between an arc and its chord.
    let mut s = sketch();
    arc(&mut s, v2(2.0, 3.0), v2(3.0, 0.0), 1.5, 0.4, 1.8);
    s.add_curve(Shape::Line { start: "p2".into(), end: "p3".into() });
    let found = s.profiles(str::to_owned).unwrap();
    assert!(found.len() == 1 && (found[0].area() - 1.858_842_830_524_059_9).abs() < 1e-9);
}

fn circle(s: &mut Sketch, at: (f64, f64), radius: f64) -> String {
    let centre = s.add_point(v2(at.0, at.1));
    s.add_curve(Shape::Circle { centre, radius })
}

fn whole(s: &mut Sketch, c: (f64, f64), major: (f64, f64), minor: f64) -> String {
    let (c, major) = (v2(c.0, c.1), v2(major.0, major.1));
    let across = major.unit().left() * minor;
    let at = [c, c - major, c + major, c + across, c - across].map(|p| s.add_point(p));
    let [centre, ends @ ..] = at;
    s.add_curve(Shape::Ellipse { centre, ends, major: [major.x, major.y], minor })
}

fn areas(s: &Sketch) -> Vec<f64> {
    let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
    found.sort_by(f64::total_cmp);
    found
}

/// A circle begins at its right, and what meets it there in all but the last digit parts it there too.
#[test]
fn a_circle_is_cut_where_it_begins() {
    let same = |s: &Sketch, want: &[f64]| {
        let found = areas(s);
        let same = found.len() == want.len() && found.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(same, "{found:?} are not {want:?}");
    };
    let half = std::f64::consts::FRAC_PI_2;
    let mut s = sketch();
    circle(&mut s, (0.0, 0.3), 1.0);
    line(&mut s, (1.0, 0.1 + 0.2), (-1.0, 0.1 + 0.2));
    whole(&mut s, (5.0, 5.0), (1.0, 0.0), 0.5);
    same(&s, &[half, half, half]);
    let mut s = sketch();
    let (x, y, r) = (2.9, -1.3, 2.5);
    circle(&mut s, (x, y), r);
    let (left, right, low, high) = (x - r, x + r, y - r, y + r);
    let at = [(left, low), (right, low), (right, high), (left, high)];
    (0..4).for_each(|i| drop(line(&mut s, at[i], at[(i + 1) % 4])));
    spline(&mut s, &[(20.0, 0.0), (21.0, 1.0), (23.0, 0.0)], false);
    let corner = r * r * (1.0 - half / 2.0);
    same(&s, &[corner, corner, corner, corner, half * 2.0 * r * r]);
}

/// A part of an ellipse typed in to a few decimals lies on the ellipse, and what touches or crosses both
/// there finds one curve. The areas are known.
#[test]
fn a_part_typed_in_to_a_few_decimals_lies_on_the_whole() {
    let round = |x: f64, to: f64| (x * to).round() / to;
    // Far off, for a gap in an outline to show in its area.
    let c = v2(100.0, 50.0);
    for to in [1e6, 1e5, 1e4] {
        for turn in [0.3, std::f64::consts::FRAC_PI_6, 1.0, 1.9, 2.6] {
            let (major, up) = (v2(f64::cos(turn), f64::sin(turn)) * 2.0, v2(-f64::sin(turn), f64::cos(turn)));
            let typed = v2(round(major.x, to), round(major.y, to));
            let on = Oval { c, major, minor: 1.0, start: 0.0, sweep: std::f64::consts::TAU };
            for t in [0.07, 0.123, 0.3, 0.41] {
                let p = Drawn::Oval(on).at(t);
                let run = Drawn::Oval(on).run(t);
                for first in [false, true] {
                    let mut s = sketch();
                    let part = |s: &mut Sketch| arc(s, c, typed, 1.0, 0.0, std::f64::consts::PI);
                    if first {
                        part(&mut s);
                    }
                    whole(&mut s, (c.x, c.y), (major.x, major.y), 1.0);
                    if !first {
                        part(&mut s);
                    }
                    let inner = p + run.left() * 0.2;
                    circle(&mut s, (round(inner.x, to), round(inner.y, to)), 0.2);
                    let (small, all) = (std::f64::consts::PI * 0.04, std::f64::consts::TAU);
                    let found = s.profiles(str::to_owned).unwrap();
                    let sum: f64 = found.iter().map(|f| f.area()).sum();
                    assert!((sum - all).abs() < 20.0 / to, "{to} {turn} {t} {first}: {sum} is not {all}");
                    let has = |a: f64| found.iter().any(|f| (f.area() - a).abs() < 20.0 / to);
                    assert!(has(small) || found.len() > 2, "{to} {turn} {t} {first}: {:?}", areas(&s));
                    let mut s = sketch();
                    whole(&mut s, (c.x, c.y), (major.x, major.y), 1.0);
                    part(&mut s);
                    let [a, b] = [p - up * 2.0, p + up].map(|p| (p.x, p.y));
                    line(&mut s, a, b);
                    assert_eq!(areas(&s).len(), 2, "{to} {turn} {t}");
                }
            }
        }
    }
}

/// The areas as measured in Fusion, however close the curves run side by side.
#[test]
fn curves_that_touch_or_share_a_part_bound_what_fusion_finds() {
    type Draw = fn(&mut Sketch);
    let cases: [(&str, Draw, &[f64]); 8] = [
        (
            "a circle in the end of an ellipse",
            |s| {
                whole(s, (0.0, 0.0), (5.0, 0.0), 2.0);
                circle(s, (4.5, 0.0), 0.5);
            },
            &[std::f64::consts::FRAC_PI_4, 30.630_528],
        ),
        (
            "a smaller one",
            |s| {
                whole(s, (0.0, 0.0), (3.0, 0.0), 1.0);
                circle(s, (2.7, 0.0), 0.3);
            },
            &[0.282_743, 9.142_035],
        ),
        (
            "the circle that fits the end best",
            |s| {
                whole(s, (0.0, 0.0), (3.0, 0.0), 1.0);
                circle(s, (3.0 - 1.0 / 3.0, 0.0), 1.0 / 3.0);
            },
            &[0.349_066, 9.075_712],
        ),
        (
            "a circle that touches top and bottom",
            |s| {
                whole(s, (0.0, 0.0), (2.02, 0.0), 2.0);
                circle(s, (0.0, 0.0), 2.0);
            },
            &[0.062_832, 0.062_832, 12.566_371],
        ),
        (
            "a part of an ellipse on it",
            |s| {
                whole(s, (0.0, 0.0), (3.0, 0.0), 1.0);
                arc(s, v2(0.0, 0.0), v2(3.0, 0.0), 1.0, 0.5, 1.2);
            },
            &[9.424_778],
        ),
        (
            "an ellipse that is a circle on a circle",
            |s| {
                whole(s, (0.0, 0.0), (2.0, 0.0), 2.0);
                circle(s, (0.0, 0.0), 2.0);
            },
            &[12.566_371],
        ),
        (
            "a closed spline on itself",
            |s| {
                spline(s, &[(0.0, 0.0), (2.0, 0.0), (1.0, 2.0)], true);
                spline(s, &[(2.0, 0.0), (1.0, 2.0), (0.0, 0.0)], true);
            },
            &[4.665_024],
        ),
        (
            "two parts of an ellipse that overlap",
            |s| {
                let at = |t: f64| (3.0 * t.cos(), t.sin());
                arc(s, v2(0.0, 0.0), v2(3.0, 0.0), 1.0, 0.5, 1.5);
                arc(s, v2(0.0, 0.0), v2(3.0, 0.0), 1.0, 1.2, 2.0);
                line(s, at(0.5), at(3.2));
            },
            &[3.408_93],
        ),
    ];
    for (name, draw, areas) in cases {
        let mut s = sketch();
        draw(&mut s);
        let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
        found.sort_by(f64::total_cmp);
        let same = found.len() == areas.len() && found.iter().zip(areas).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(same, "{name}: {found:?} are not {areas:?}");
    }
}

/// An ellipse, a smaller copy in it that touches it, and the circle that fits both best there: which is
/// inside which is told where they are 1e-6 cm apart. The areas are known.
#[test]
fn curves_that_touch_at_one_point_are_told_apart() {
    for (r, k, turn) in [(1.2, 0.7, 0.3), (0.8, 0.97, 2.0), (2.5, 0.35, -1.1), (0.6, 1.0 + 4e-4, 0.0)] {
        let long = 3.0;
        let (major, off) = (v2(f64::cos(turn), f64::sin(turn)) * long, v2(1.0, -2.0));
        let top = off + major.unit().left() * r;
        let mut s = sketch();
        whole(&mut s, (off.x, off.y), (major.x, major.y), r);
        let small = top + (off - top) * k;
        whole(&mut s, (small.x, small.y), (major.x * k, major.y * k), r * k);
        let fit = long * long / r;
        let centre = top + (off - top).unit() * fit;
        circle(&mut s, (centre.x, centre.y), fit);
        let round = |a: f64, b: f64| std::f64::consts::PI * a * b;
        let (one, two) = (round(long, r), round(long * k, r * k));
        let mut areas = [one.min(two), (one - two).abs(), round(fit, fit) - one.max(two)];
        areas.sort_by(f64::total_cmp);
        let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
        found.sort_by(f64::total_cmp);
        let same = found.len() == 3 && found.iter().zip(areas).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(same, "{r} {k}: {found:?} are not {areas:?}");
    }
}

/// A line cuts a flat cap off an ellipse, and goes on on both sides of it. The areas are known.
#[test]
fn a_line_cuts_a_flat_cap_off_an_ellipse() {
    let (long, r) = (3.0, 1.5);
    for turn in [0.0, 0.4, 0.8, 1.3] {
        let (along, up) = (v2(f64::cos(turn), f64::sin(turn)), v2(-f64::sin(turn), f64::cos(turn)));
        for h in [0.9, 0.97, 0.99, 0.995, 0.999, 0.9999] {
            for far in [0.5, 1.5, 4.0] {
                let mut s = sketch();
                whole(&mut s, (0.0, 0.0), (along.x * long, along.y * long), r);
                let half = long * f64::sqrt(1.0 - h * h) + far;
                let [a, b] = [-half, half].map(|x| along * x + up * (r * h));
                line(&mut s, (a.x, a.y), (b.x, b.y));
                let cap = long * r * (f64::acos(h) - h * f64::sqrt(1.0 - h * h));
                let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
                found.sort_by(f64::total_cmp);
                let areas = [cap, std::f64::consts::PI * long * r - cap];
                let same = found.len() == 2 && found.iter().zip(areas).all(|(a, b)| (a - b).abs() < 1e-6);
                assert!(same, "{turn} {h} {far}: {found:?} are not {areas:?}");
            }
        }
    }
}

/// A circle that fits an ellipse at the end of its short axis is 1e-6 cm from it for some way, and a
/// smaller ellipse touches it within that. The areas are known.
#[test]
fn a_curve_may_touch_another_where_a_third_runs_beside_it() {
    let (c, major, r) = (v2(-0.62, -0.018), v2(0.167, -2.182), 0.602);
    let round = Oval { c, major, minor: r, start: 0.0, sweep: std::f64::consts::TAU };
    let (at, k) = (Drawn::Oval(round).at(0.7393), 0.98);
    let mut s = sketch();
    whole(&mut s, (c.x, c.y), (major.x, major.y), r);
    let fit = major.dot(major) / r;
    let centre = c - major.unit().left() * r + major.unit().left() * fit;
    circle(&mut s, (centre.x, centre.y), fit);
    let small = at + (c - at) * k;
    whole(&mut s, (small.x, small.y), (major.x * k, major.y * k), r * k);
    let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
    found.sort_by(f64::total_cmp);
    let one = std::f64::consts::PI * major.len() * r;
    let areas = [one * (1.0 - k * k), one * k * k, std::f64::consts::PI * fit * fit - one];
    let same = found.len() == 3 && found.iter().zip(areas).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(same, "{found:?} are not {areas:?}");
}

/// A part of an ellipse that is 5e-5 cm from a circle is on it. What ends there does not end on the circle,
/// and a body has no gaps.
#[test]
fn lines_and_arcs_with_a_gap_make_no_profile() {
    let profiles = |r: f64| {
        let mut s = sketch();
        circle(&mut s, (0.0, 0.0), 2.0);
        let a = arc(&mut s, v2(0.0, 0.0), v2(r, 0.0), r, 0.5, 1.2);
        let [start, end] = s.curve(&a).unwrap().shape.ends().unwrap().map(String::clone);
        s.add_curve(Shape::Line { start, end });
        s.profiles(str::to_owned)
    };
    assert_eq!(profiles(2.0).unwrap().len(), 2);
    assert_eq!(profiles(1.99995).unwrap_err().code, "NEEDS_FUSION");
}

/// As measured in Fusion: two closed splines that cross are one up to 1e-4 cm from each other, and two that
/// don't are never one.
#[test]
fn closed_curves_close_to_each_other_are_one_if_they_cross() {
    let areas = |other: &dyn Fn(f64, f64) -> (f64, f64)| {
        let (mut s, at) = (sketch(), [(0.0, 0.0), (2.0, 0.0), (1.0, 2.0)]);
        spline(&mut s, &at, true);
        spline(&mut s, &at.map(|(x, y)| other(x, y)), true);
        let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
        found.sort_by(|a, b| b.total_cmp(a));
        found
    };
    let is = |got: Vec<f64>, want: &[f64]| {
        // Fusion measures these to 2e-6.
        let same = got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 3e-6);
        assert!(same, "{got:?} are not {want:?}");
    };
    for d in [1e-6, 2e-5, 9e-5] {
        is(areas(&|x, y| (x + d, y)), &[4.665_026]);
    }
    is(areas(&|x, y| (x + 1.1e-4, y)), &[4.664_743, 0.000_283, 0.000_283]);
    for d in [1e-6, 1e-5, 9e-5, 1e-3] {
        let found = areas(&|x, y| (1.0 + (x - 1.0) * (1.0 + d), 0.7 + (y - 0.7) * (1.0 + d)));
        is(found.clone(), &[4.665_026, 4.665_026 * (2.0 * d + d * d)]);
        assert!((found[1] / 9.33 - d - d * d / 2.0).abs() < 1e-3 * d, "the ring of {d} is {}", found[1]);
    }
}

/// Circles are told apart as they are without an ellipse in the sketch.
#[test]
fn an_ellipse_changes_nothing_for_the_circles_beside_it() {
    for second in [((-0.00004, 0.0), 1.00004), ((0.0, 0.0), 1.00004), ((0.00004, 0.0), 1.0), ((0.0, 0.0), 1.0)] {
        let areas = |beside: bool| {
            let mut s = sketch();
            circle(&mut s, (0.0, 0.0), 1.0);
            circle(&mut s, second.0, second.1);
            if beside {
                whole(&mut s, (20.0, 0.0), (3.0, 0.0), 1.5);
            }
            let mut found: Vec<f64> = s.profiles(str::to_owned).unwrap().iter().map(|f| f.area()).collect();
            found.sort_by(f64::total_cmp);
            found
        };
        let (alone, mut with) = (areas(false), areas(true));
        assert!((with.pop().unwrap() - std::f64::consts::PI * 4.5).abs() < 1e-9);
        let same = alone.len() == with.len() && alone.iter().zip(&with).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "{second:?}: {with:?} are not {alone:?}");
    }
}
