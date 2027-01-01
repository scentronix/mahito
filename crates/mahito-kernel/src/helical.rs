//! The surface a curve makes that turns about an axis as it moves along it: a side of a helical gear, or a
//! flank of a thread. It is exact. Only what is written for other programs is a B-spline, which is near it.

use std::f64::consts::TAU;

use crate::freeform::{Bend, Spans, Spot};
use crate::math::{Frame, V3, WELD, v3};
use crate::nurbs::{Nurbs, NurbsCurve, P4, basis, heavy, mix, spans};
use crate::solid::{Bounds, KernelError, Result};

/// The most it turns in one of the stretches that a search for the nearest point begins in, or a facet is in.
const STRETCH: f64 = TAU / 12.0;
/// How far the B-splines for other programs are from it at most.
const FIT: f64 = 5e-8;

/// At `(u, v)` is the point of the curve at `u`, turned about z of the frame by `turn * v`, and `v` up along it.
#[derive(Clone, Debug)]
pub(crate) struct Helical {
    /// Right-handed.
    pub frame: Frame,
    /// As the frame has it.
    pub curve: NurbsCurve,
    /// How far it turns on a centimetre along the axis. Above zero by the right hand.
    pub turn: f64,
    pub from: f64,
    pub to: f64,
    /// Between its knots the curve is a polynomial: by the power of the part of the way from one to the next.
    pieces: Vec<((f64, f64), Vec<P4>)>,
    /// How far up the curve itself goes.
    high: (f64, f64),
}

impl PartialEq for Helical {
    fn eq(&self, o: &Helical) -> bool {
        (self.frame, self.turn, self.from, self.to) == (o.frame, o.turn, o.from, o.to) && self.curve == o.curve
    }
}

impl Helical {
    pub fn new(frame: Frame, curve: NurbsCurve, turn: f64, from: f64, to: f64) -> Result<Helical> {
        let sound = turn.is_finite() && turn != 0.0 && to - from > 1e-9 && !frame.is_mirrored();
        if !sound || !curve.points.iter().all(|p| p.len().is_finite()) {
            return Err(KernelError::Impossible("A helical surface that goes nowhere.".into()));
        }
        let of = |span: usize| {
            let functions = basis(&curve.knots, curve.degree, span);
            let mut terms = vec![[0.0; 4]; curve.degree + 1];
            for (i, function) in functions.iter().enumerate() {
                let at = span - curve.degree + i;
                let p = heavy(curve.points[at], curve.weights[at]);
                for (term, c) in terms.iter_mut().zip(function) {
                    *term = mix(*term, p, *c);
                }
            }
            ((curve.knots[span], curve.knots[span + 1]), terms)
        };
        let pieces = spans(&curve.knots, curve.degree).into_iter().map(of).collect();
        let high = curve.points.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.z), h.max(p.z)));
        Ok(Helical { frame, curve, turn, from, to, pieces, high })
    }

    /// Stretches that it turns little in, and that the normal turns little in across it: that goes from one side
    /// to the other where the curve passes the axis.
    pub fn spans(&self) -> Spans {
        let normal = |u: f64| {
            let (p, d, _) = self.at(u);
            d.cross(v3(-self.turn * p.y, self.turn * p.x, 1.0)).unit()
        };
        let mut across = Vec::new();
        for ((a, b), _) in &self.pieces {
            let mut rest = vec![(*a, *b)];
            while let Some((a, b)) = rest.pop() {
                let middle = (a + b) * 0.5;
                let [one, two, three] = [a, middle, b].map(normal);
                let much = self.curve.degree == 1 && one.dot(two).min(two.dot(three)) < (STRETCH * 0.5).cos();
                if much && b - a > 1e-6 {
                    rest.extend([(middle, b), (a, middle)]);
                } else {
                    across.push((a, b));
                }
            }
        }
        let n = ((self.to - self.from) * self.turn.abs() / STRETCH - 1e-9).ceil().max(1.0) as usize;
        let place = |i: usize| self.from + (self.to - self.from) * i as f64 / n as f64;
        Spans([across, (0..n).map(|i| (place(i), place(i + 1))).collect()])
    }

    fn piece(&self, u: f64) -> &((f64, f64), Vec<P4>) {
        &self.pieces[self.pieces.partition_point(|((_, b), _)| *b <= u).min(self.pieces.len() - 1)]
    }

    /// The point of the curve at a parameter, and how it moves and bends there.
    fn at(&self, u: f64) -> (V3, V3, V3) {
        let ((a, b), terms) = self.piece(u);
        let (k, mut s, mut d, mut dd) = (1.0 / (b - a), [0.0; 4], [0.0; 4], [0.0; 4]);
        let t = (u - a) * k;
        for term in terms.iter().rev() {
            dd = mix(d, dd, t);
            d = mix(s, d, t);
            s = mix(*term, s, t);
        }
        let flat = |p: P4| v3(p[0], p[1], p[2]);
        let w = 1.0 / s[3];
        let p = flat(s) * w;
        let first = (flat(d) - p * d[3]) * w;
        // Horner's rule leaves half of a second derivative.
        let second = (flat(dd) * 2.0 - first * (2.0 * d[3]) - p * (2.0 * dd[3])) * w;
        (p, first * k, second * (k * k))
    }

    pub fn weight(&self, u: f64) -> f64 {
        let ((a, b), terms) = self.piece(u);
        terms.iter().rev().fold(0.0, |sum, term| term[3] + sum * (u - a) / (b - a))
    }

    pub fn jet(&self, u: f64, v: f64) -> (Spot, Bend) {
        let (c, d, dd) = self.at(u);
        let (sin, cos) = (self.turn * v).sin_cos();
        let round = |p: V3| v3(cos * p.x - sin * p.y, sin * p.x + cos * p.y, p.z);
        let k = self.turn;
        let (p, du) = (round(c), round(d));
        let world = |d: V3| self.frame.dir(d);
        let spot = Spot {
            u,
            v,
            p: self.frame.point(v3(p.x, p.y, p.z + v)),
            du: world(du),
            dv: world(v3(-k * p.y, k * p.x, 1.0)),
        };
        let bend = Bend {
            uu: world(round(dd)),
            uv: world(v3(-k * du.y, k * du.x, 0.0)),
            vv: world(v3(-k * k * p.x, -k * k * p.y, 0.0)),
        };
        (spot, bend)
    }

    /// Round its part with these parameters: each control point of the curve stays within such a box as it turns.
    pub fn bounds(&self, (a, b): (f64, f64), (from, to): (f64, f64)) -> Bounds {
        let points: Vec<V3> = if self.curve.degree == 1 {
            vec![self.at(a).0, self.at(b).0]
        } else {
            let span = spans(&self.curve.knots, self.curve.degree)
                .into_iter()
                .rfind(|&i| self.curve.knots[i] <= (a + b) * 0.5)
                .unwrap_or(self.curve.degree);
            self.curve.points[span - self.curve.degree..=span].to_vec()
        };
        let mut out = Bounds::EMPTY;
        for p in points {
            let (r, start) = (p.x.hypot(p.y), p.y.atan2(p.x));
            let along = |axis: V3| {
                let (x, y, z) = (self.frame.x.dot(axis), self.frame.y.dot(axis), self.frame.z.dot(axis));
                let (far, top) = (r * x.hypot(y), y.atan2(x));
                let turned = |v: f64| start + self.turn * v - top;
                let (s, e) = (turned(from).min(turned(to)), turned(from).max(turned(to)));
                // Whether it passes the place where it is furthest one way, and the other.
                let passes = |at: f64| ((e - at) / TAU).floor() * TAU + at >= s;
                let high = if passes(0.0) { 1.0 } else { s.cos().max(e.cos()) };
                let low = if passes(TAU / 2.0) { -1.0 } else { s.cos().min(e.cos()) };
                let (one, two) = (z * (p.z + from), z * (p.z + to));
                let base = self.frame.o.dot(axis);
                (base + far * low + one.min(two), base + far * high + one.max(two))
            };
            let [x, y, z] = [V3::X, V3::Y, V3::Z].map(along);
            out = out.join(&Bounds { min: v3(x.0, y.0, z.0), max: v3(x.1, y.1, z.1) });
        }
        out
    }

    /// Between which values along it the nearest point to this one is. It can go round many times.
    pub fn around(&self, p: V3) -> (f64, f64) {
        let q = self.frame.local(p);
        let (low, high) = self.curve.range();
        let round = TAU / self.turn.abs();
        let far = |t: f64| {
            let c = self.at(low + (high - low) * t).0;
            // Where it comes by the side of the axis that the point is on.
            let v = (q.y.atan2(q.x) - c.y.atan2(c.x)) / self.turn;
            let v = v + ((q.z - c.z - v) / round).round() * round;
            let v = v.clamp(self.from, self.to);
            self.jet(low + (high - low) * t, v).0.p.dist(p)
        };
        let most = [0.0, 0.5, 1.0].into_iter().map(far).fold(f64::INFINITY, f64::min) + 1e-9;
        (q.z - self.high.1 - most, q.z - self.high.0 + most)
    }

    /// The radius, if it is round its axis.
    pub fn radius(&self) -> Option<f64> {
        let (low, high) = self.curve.range();
        let far = |i: u32| {
            let p = self.at(low + (high - low) * f64::from(i) / 24.0).0;
            p.x.hypot(p.y)
        };
        let r = far(0);
        (r > WELD && (1..=24).all(|i| (far(i) - r).abs() < 1e-9)).then_some(r)
    }

    /// Where a point of it is about the axis, as an angle that goes on past a whole turn, for a curve that is round
    /// the axis or beside it.
    pub fn angle(&self, u: f64, v: f64) -> f64 {
        let (low, high) = self.curve.range();
        let round = |u: f64| self.at(u).0;
        let (start, middle, p) = (round(low), round(low + (high - low) * 0.01), round(u));
        let way = if start.x * middle.y - start.y * middle.x < 0.0 { -1.0 } else { 1.0 };
        let ahead = (way * (p.y.atan2(p.x) - start.y.atan2(start.x))).rem_euclid(TAU);
        let ahead = match ahead {
            // The two ends of a whole turn are in one place.
            a if a.min(TAU - a) < 1e-7 => {
                if u - low > (high - low) * 0.5 && start.dist(round(high)) < WELD {
                    TAU
                } else {
                    0.0
                }
            }
            a => a,
        };
        start.y.atan2(start.x) + way * ahead + self.turn * v
    }

    /// A point turned about the axis.
    pub fn about(&self, p: V3, angle: f64) -> V3 {
        let (q, (sin, cos)) = (self.frame.local(p), angle.sin_cos());
        self.frame.point(v3(q.x * cos - q.y * sin, q.x * sin + q.y * cos, q.z))
    }

    /// Where the curve goes square to the way to the axis, between its ends and where it closes. There the normal is
    /// the same however fast it turns. One that is round the axis does so all along, and no place of it is unlike the others.
    pub fn level(&self) -> Vec<V3> {
        const STEPS: usize = 48;
        if self.radius().is_some() {
            return Vec::new();
        }
        let (low, high) = self.curve.range();
        let place = |i: usize| low + (high - low) * i as f64 / STEPS as f64;
        let out = |u: f64| {
            let (p, d, _) = self.at(u);
            p.x * d.x + p.y * d.y
        };
        let mut found = Vec::new();
        for i in 0..STEPS {
            let (mut a, mut b) = (place(i), place(i + 1));
            let (one, two) = (out(a), out(b));
            if (one > 0.0) == (two > 0.0) {
                continue;
            }
            for _ in 0..60 {
                let middle = (a + b) * 0.5;
                if (out(middle) > 0.0) == (one > 0.0) { a = middle } else { b = middle }
            }
            if a - low > 1e-9 * (high - low) && high - b > 1e-9 * (high - low) {
                found.push(self.frame.point(self.at((a + b) * 0.5).0));
            }
        }
        let (begins, heads, _) = self.at(low);
        if begins.dist(self.at(high).0) < WELD && out(low).abs() < 1e-9 * begins.len() * heads.len() {
            found.push(self.frame.point(begins));
        }
        found
    }

    /// Moved by a frame read as a transform. In a mirror it turns the other way, and the curve begins at its other
    /// end, so that the normal goes with the points.
    pub fn moved(&self, by: &Frame) -> Helical {
        let frame = by.then(&self.frame);
        if !by.is_mirrored() {
            return Helical { frame, ..self.clone() };
        }
        let (low, high) = self.curve.range();
        let mut curve = self.curve.clone();
        curve.points.reverse();
        curve.points.iter_mut().for_each(|p| p.y = -p.y);
        curve.weights.reverse();
        curve.knots = self.curve.knots.iter().rev().map(|k| low + high - k).collect();
        Helical::new(Frame { y: -frame.y, ..frame }, curve, -self.turn, self.from, self.to)
            .expect("it is as sound in a mirror")
    }

    /// What turns and rises as it does, as the control points of a B-spline of degree five: its knots, and for each
    /// of its control points how the x of a point is turned and how far up it is.
    fn motion(&self, from: f64, to: f64, far: f64) -> (Vec<f64>, Vec<(f64, f64, f64)>) {
        // A polynomial with the place, the speed and the bend of an arc at both ends is this near to it.
        let step = (46080.0 * FIT / far.max(1e-3)).powf(1.0 / 6.0).min(1.0);
        let n = ((to - from) * self.turn.abs() / step).ceil().max(1.0) as usize;
        let h = (to - from) / n as f64;
        let (mut knots, mut out) = (vec![from; 6], Vec::with_capacity(3 * n + 3));
        for i in 0..n {
            let (a, b) = (from + h * i as f64, if i + 1 == n { to } else { from + h * (i + 1) as f64 });
            let end = |v: f64, back: f64| {
                let ((s, c), k) = ((self.turn * v).sin_cos(), self.turn * h);
                let (d, dd) = (back * k / 5.0, k * k / 20.0);
                [
                    (c, s, v),
                    (c - d * s, s + d * c, v + back * h / 5.0),
                    (c - 2.0 * d * s - dd * c, s + 2.0 * d * c - dd * s, v + back * 2.0 * h / 5.0),
                ]
            };
            let ([b0, b1, b2], [b5, b4, b3]) = (end(a, 1.0), end(b, -1.0));
            if i == 0 {
                out.extend([b0, b1]);
            }
            out.extend([b2, b3]);
            if i + 1 == n {
                out.extend([b4, b5]);
                knots.extend([to; 6]);
            } else {
                // It bends the same on both sides of a knot, so three of those do, and one point stands for three.
                let on = |p: f64, q: f64| p + (q - p) * 2.0;
                out.push((on(b3.0, b4.0), on(b3.1, b4.1), on(b3.2, b4.2)));
                knots.extend([b; 3]);
            }
        }
        (knots, out)
    }

    fn put(&self, p: V3, (c, s, up): (f64, f64, f64)) -> V3 {
        self.frame.point(v3(c * p.x - s * p.y, s * p.x + c * p.y, p.z + up))
    }

    /// A B-spline that is as good as it.
    pub fn nurbs(&self) -> Result<Nurbs> {
        let far = self.curve.points.iter().map(|p| p.x.hypot(p.y)).fold(0.0, f64::max);
        let (knots, motion) = self.motion(self.from, self.to, far);
        let all = || (0..self.curve.points.len()).flat_map(|i| motion.iter().map(move |m| (i, *m)));
        let points = all().map(|(i, m)| self.put(self.curve.points[i], m)).collect();
        let weights = all().map(|(i, _)| self.curve.weights[i]).collect();
        Nurbs::new([self.curve.degree, 5], [self.curve.knots.clone(), knots], points, weights)
    }

    /// The part of the curve where a parameter stands still, see [`FreeForm::iso`](crate::FreeForm::iso).
    pub fn iso(&self, dir: usize, at: f64, from: f64, to: f64) -> Result<NurbsCurve> {
        if dir == 1 {
            // The curve itself, in another place. Of two of them that make a surface, a part is known already.
            let (sin, cos) = (self.turn * at).sin_cos();
            let mut curve = self.curve.clone();
            curve.points.iter_mut().for_each(|p| *p = self.put(*p, (cos, sin, at)));
            let mut other = curve.clone();
            other.points.iter_mut().for_each(|p| *p += self.frame.z);
            return Ok(Nurbs::over(&[curve, other], 1, vec![0.0, 0.0, 1.0, 1.0])?.iso(1, 0.0, from, to));
        }
        let p = self.at(at).0;
        let (low, high) = (from.min(to), from.max(to));
        let (mut knots, motion) = self.motion(low, high, p.x.hypot(p.y));
        let mut points: Vec<V3> = motion.into_iter().map(|m| self.put(p, m)).collect();
        if from > to {
            points.reverse();
            knots = knots.iter().rev().map(|k| low + high - k).collect();
        }
        NurbsCurve::new(5, knots, points.clone(), vec![1.0; points.len()])
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::{
        Brep, Curve, EdgeCurve, Ends, Leg, Op, Path, Profile, Registry, Solid, Twist, V2, Ways, combine, twisted, v2,
    };

    const O: V2 = V2 { x: 0.0, y: 0.0 };
    const Z: [V3; 2] = [V3::ZERO, V3 { x: 0.0, y: 0.0, z: 3.0 }];

    fn outline(points: &[V2]) -> Profile {
        let side = |i: usize| Curve::Line { a: points[i], b: points[(i + 1) % points.len()] };
        Profile { loops: vec![(0..points.len()).map(|i| (side(i).into(), format!("s{i}").into())).collect()] }
    }

    fn square(x: f64, y: f64, a: f64) -> Profile {
        outline(&[v2(x - a, y - a), v2(x + a, y - a), v2(x + a, y + a), v2(x - a, y + a)])
    }

    fn turned(profile: &Profile, path: [V3; 2], at: f64, degrees: f64) -> Solid {
        turned_in(&mut Registry::default(), profile, path, at, degrees)
    }

    fn turned_in(registry: &mut Registry, profile: &Profile, [a, b]: [V3; 2], at: f64, degrees: f64) -> Solid {
        let path = Path::new(vec![(Leg::Line { a, b }, "p".into())]).unwrap();
        let (path, _) = path.from_profile(&Frame { o: a.lerp(b, at), ..Frame::WORLD }, V3::ZERO).unwrap();
        let plane = Frame { o: v3(0.0, 0.0, a.lerp(b, at).z), ..Frame::WORLD };
        let twist = Twist { angle: degrees.to_radians(), joints: Vec::new() };
        let ends = Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::Y };
        twisted(registry, &plane, profile, (&path, at * a.dist(b)), &twist, &ends).unwrap()
    }

    fn near(got: f64, want: f64, room: f64) {
        assert!((got - want).abs() < room, "{got}, wanted {want}");
    }

    /// The numbers are Fusion's, which are exact here.
    #[test]
    fn a_square_turns_about_the_line_of_its_path() {
        let b = Brep::of(&turned(&square(2.0, 0.0, 0.5), Z, 0.0, 90.0));
        near(b.volume, 3.0, 1e-9);
        near(b.area, 16.778_437_100_705_51, 1e-8);
        let middle = 4.0 / PI;
        assert!(b.centre.dist(v3(middle, middle, 1.5)) < 1e-9, "{:?}", b.centre);
        let reach = 6.5f64.sqrt();
        assert!(b.bounds.min.dist(v3(-0.5, -0.5, 0.0)) < 1e-7, "{:?}", b.bounds);
        assert!(b.bounds.max.dist(v3(reach, reach, 3.0)) < 1e-7, "{:?}", b.bounds);
        assert_eq!((b.faces.len(), b.edges.len(), b.vertices.len()), (6, 12, 8));
    }

    #[test]
    fn a_half_disc_has_one_face_for_its_arc() {
        let c = v2(1.5, 0.0);
        let arc = Curve::Arc { c, r: 0.8, start: 0.0, sweep: PI };
        let line = Curve::Line { a: v2(0.7, 0.0), b: v2(2.3, 0.0) };
        let b = Brep::of(&turned(
            &Profile { loops: vec![vec![(arc.into(), "a".into()), (line.into(), "l".into())]] },
            Z,
            0.0,
            75.0,
        ));
        near(b.volume, 3.015_928_947_446_201_7, 1e-9);
        near(b.area, 16.096_600_528_905_515, 1e-7);
        assert!(b.centre.dist(v3(0.914_620_3, 1.099_874_8, 1.5)) < 1e-7, "{:?}", b.centre);
        assert_eq!(b.faces.len(), 4);
    }

    /// Each side from an edge of the profile, by the integral of its length as it turns.
    fn side(a: V2, b: V2, long: f64, turn: f64) -> f64 {
        const N: usize = 200_000;
        let d = b - a;
        let step = |i: usize| {
            let p = a + d * ((i as f64 + 0.5) / N as f64);
            (d.dot(d) + (turn * p.dot(d)).powi(2)).sqrt() / N as f64
        };
        long * (0..N).map(step).sum::<f64>()
    }

    #[test]
    fn many_turns_are_as_exact_as_one() {
        for turns in [2.0, -6.0] {
            let b = Brep::of(&turned(&square(2.0, 0.0, 0.5), Z, 0.0, 360.0 * turns));
            near(b.volume, 3.0, 1e-8);
            let p = [v2(1.5, -0.5), v2(2.5, -0.5), v2(2.5, 0.5), v2(1.5, 0.5)];
            let sides = (0..4).map(|i| side(p[i], p[(i + 1) % 4], 3.0, TAU * turns / 3.0)).sum::<f64>();
            near(b.area, 2.0 + sides, 1e-8);
            assert!(b.centre.dist(v3(0.0, 0.0, 1.5)) < 1e-8, "{:?}", b.centre);
            assert_eq!((b.faces.len(), b.edges.len()), (6, 12));
        }
        // With a hole about the path, that the seam of its side goes round and round in.
        let mut holed = square(0.0, 0.0, 2.0);
        holed.loops.push(vec![(Curve::circle(O, 0.4).into(), "hole".into())]);
        let volume = 3.0 * (16.0 - PI * 0.16);
        for degrees in [150.0, 345.0, 360.0, 470.0, -500.0, 720.0, 870.0, 945.0, 1020.0, 2500.0] {
            let solid = turned(&holed, Z, 0.0, degrees);
            let b = Brep::of(&solid);
            b.check_measures().unwrap();
            near(b.volume, volume, 1e-8);
            let hole = (0..b.faces.len()).find(|f| b.label(*f).contains("hole")).unwrap();
            near(b.faces[hole].area, TAU * 0.4 * 3.0, 1e-8);
            assert!(b.centre.dist(v3(0.0, 0.0, 1.5)) < 1e-8, "{degrees} {:?}", b.centre);
            assert_eq!((b.faces.len(), b.edges.len()), (7, 15), "{degrees}");
        }
    }

    /// Fusion has a line at a tenth of a degree and no arc at any of these, which one comes near to.
    #[test]
    fn a_long_edge_that_hardly_turns_is_no_arc() {
        for (degrees, line) in [(0.1, true), (0.5, false), (1.0, false), (2.0, false)] {
            let b = Brep::of(&turned(&square(0.0, 0.0, 0.5), [V3::ZERO, v3(0.0, 0.0, 2.0)], 0.0, degrees));
            let long: Vec<_> = b.edges.iter().filter(|e| e.length > 1.5).collect();
            assert_eq!(long.len(), 4);
            for edge in long {
                let is = matches!((&edge.curve, line), (EdgeCurve::Line, true) | (EdgeCurve::Free, false));
                assert!(is, "{degrees}: {:?}", edge.curve);
                near(edge.length, (4.0 + 0.5 * f64::to_radians(degrees).powi(2)).sqrt(), 1e-6);
            }
        }
    }

    /// A profile in the middle turns the whole angle on each side, by the right hand about the way the path goes.
    #[test]
    fn each_side_of_the_profile_gets_the_whole_angle() {
        let solid = turned(&square(2.0, 0.0, 0.5), [V3::ZERO, v3(0.0, 0.0, 4.0)], 0.25, 80.0);
        let b = Brep::of(&solid);
        near(b.volume, 4.0, 1e-9);
        assert_eq!((b.faces.len(), b.edges.len(), b.vertices.len()), (10, 22, 14));
        // The middle of what turns `w` over a length is at sin(w) / w and (1 - cos(w)) / w, one side back.
        let w = 80f64.to_radians();
        let (s, c) = (2.0 * w.sin() / w, 2.0 * (1.0 - w.cos()) / w);
        assert!(b.centre.dist(v3(s, (3.0 - 1.0) * c / 4.0, 2.0)) < 1e-9, "{:?}", b.centre);
        let mirrored = Brep::of(&solid.moved(&Frame { z: -V3::Z, ..Frame::WORLD }));
        near(mirrored.volume, 4.0, 1e-9);
        assert!(mirrored.centre.dist(v3(b.centre.x, b.centre.y, -2.0)) < 1e-9, "{:?}", mirrored.centre);
    }

    /// An arc about the path is as round on both sides of the profile, however fast each of them turns.
    #[test]
    fn a_profile_with_arcs_about_its_path_begins_anywhere_on_it() {
        let arc = |r: f64, start: f64, sweep: f64| Curve::Arc { c: O, r, start, sweep };
        let circle = |r: f64| vec![(Curve::circle(O, r).into(), "c".into())];
        let mut bored = square(0.0, 0.0, 2.0);
        bored.loops.push(circle(0.4));
        let mut rim = square(0.0, 0.0, 0.5);
        rim.loops.insert(0, circle(1.0));
        let at = |r: f64, a: f64| v2(r * a.cos(), r * a.sin());
        let across = |r: f64, q: f64, a: f64| Curve::Line { a: at(r, a), b: at(q, a) };
        let sector = [arc(1.0, 0.2, 1.1), across(1.0, 0.6, 1.3), arc(0.6, 1.3, -1.1), across(0.6, 1.0, 0.2)];
        let sector = Profile::new(vec![sector.into_iter().map(|c| (c, "s".into())).collect()]);
        for (profile, area) in [(bored, 16.0 - PI * 0.16), (rim, PI - 1.0), (sector, 0.55 * 0.64)] {
            for (height, degrees) in [(0.1, 20.0), (0.25, -70.0), (0.5, 20.0), (0.6, 0.5), (0.9, 20.0)] {
                let b = Brep::of(&turned(&profile, Z, height, degrees));
                b.check_measures().unwrap();
                near(b.volume, 3.0 * area, 1e-8);
            }
        }
    }

    /// Nor does it matter where the profile is for what is cut off later, also beside a hole that winds round the path.
    #[test]
    fn what_winds_on_both_sides_of_its_profile_can_be_cut() {
        let mut plate = square(0.0, 0.0, 2.0);
        plate.loops.push(vec![(Curve::circle(v2(-1.2, 0.0), 0.3).into(), "c".into())]);
        let area = 16.0 - PI * 0.09;
        for (height, degrees) in [(0.25, 20.0), (0.35, 5.0), (0.5, 40.0), (0.65, -80.0)] {
            let whole = turned(&plate, Z, height, degrees);
            let slab = turned(&square(0.0, 0.0, 9.0), [v3(0.0, 0.0, 2.0), v3(0.0, 0.0, 9.0)], 0.0, 30.0);
            near(Brep::of(&combine(&whole, &slab, Op::Difference).unwrap()).volume, 2.0 * area, 1e-8);
        }
    }

    /// Cut, joined and kept with a round bar about its path and a slab across it, it is the section times the length.
    #[test]
    fn cuts_square_to_the_axis_and_round_it_are_exact() {
        let bar = turned(&square(0.0, 0.0, 1.0), Z, 0.0, 60.0);
        let rod =
            |r: f64| turned(&Profile { loops: vec![vec![(Curve::circle(O, r).into(), "c".into())]] }, Z, 0.0, 10.0);
        let volume = |solid: Solid| Brep::of(&solid).volume;
        // What is left of each corner of the square outside the circle is four times the same.
        let r = 1.2f64;
        let half = (1.0 / r).acos();
        let common = PI * r * r - 4.0 * (r * r * half - r * half.sin());
        for (op, want) in
            [(Op::Intersection, common), (Op::Union, 4.0 + PI * r * r - common), (Op::Difference, 4.0 - common)]
        {
            near(volume(combine(&bar, &rod(r), op).unwrap()), 3.0 * want, 1e-8);
        }
        near(volume(combine(&bar, &rod(0.4), Op::Difference).unwrap()), 3.0 * (4.0 - PI * 0.16), 1e-8);
        let slab = turned(&square(0.0, 0.0, 2.0), [v3(0.0, 0.0, 1.0), v3(0.0, 0.0, 9.0)], 0.0, 30.0);
        near(volume(combine(&bar, &slab, Op::Difference).unwrap()), 4.0, 1e-8);
    }

    /// Teeth all round give a circle about the axis points that are all but the same. Those are one.
    #[test]
    fn a_ring_with_teeth_closes_however_it_is_turned() {
        let at = |r: f64, a: f64| v2(r * a.cos(), r * a.sin());
        let step = TAU / 54.0;
        // The last begins a hair before where the circle does.
        for start in [0.0, 1.0, -0.016] {
            let mut teeth = Vec::new();
            for i in 0..54 {
                let a = step * (f64::from(i) + 0.5 * start);
                let arc = |r: f64, start: f64| Curve::Arc { c: O, r, start, sweep: step * 0.5 };
                let line = |r: f64, q: f64, a: f64| Curve::Line { a: at(r, a), b: at(q, a) };
                let (b, c) = (a + step * 0.5, a + step);
                teeth.extend([arc(5.0, a), line(5.0, 5.5, b), arc(5.5, b), line(5.5, 5.0, c)]);
            }
            let named = |(i, curve): (usize, Curve)| (curve, format!("t{i}").into());
            let round = vec![(Curve::circle(O, 6.0), "rim".into())];
            let profile = Profile::new(vec![round, teeth.into_iter().enumerate().map(named).collect()]);
            let b = Brep::of(&turned(&profile, Z, 0.0, -13.0));
            near(b.volume, 3.0 * PI * (36.0 - (25.0 + 30.25) / 2.0), 1e-8);
            assert_eq!(b.faces.len(), 54 * 4 + 3);
        }
    }

    /// A tooth that stands on the rim of a wheel has a foot as round as that, though it is no cylinder to Fusion.
    #[test]
    fn round_sides_lie_on_round_faces() {
        let registry = &mut Registry::default();
        let at = |r: f64, a: f64| v2(r * a.cos(), r * a.sin());
        let arc = |r: f64, start: f64, end: f64| Curve::Arc { c: O, r, start, sweep: end - start };
        let line = |r: f64, a: f64, q: f64, b: f64| Curve::Line { a: at(r, a), b: at(q, b) };
        let outline = [arc(1.0, 0.3, -0.3), line(1.0, -0.3, 1.4, -0.2), arc(1.4, -0.2, 0.2), line(1.4, 0.2, 1.0, 0.3)];
        let tooth = Profile::new(vec![outline.into_iter().map(|c| (c, "t".into())).collect()]);
        let wheel = Profile { loops: vec![vec![(Curve::circle(O, 1.0).into(), "w".into())]] };
        let over = Profile { loops: vec![vec![(Curve::circle(O, 1.4).into(), "o".into())]] };
        // The second time each knows where the others end.
        let [_, [tooth, wheel, over]] = [0, 1]
            .map(|_| [(&tooth, 70.0), (&wheel, 0.1), (&over, 0.1)].map(|(p, a)| turned_in(registry, p, Z, 0.0, a)));
        // Triangles from the middle to the lines, and the parts of the two circles.
        let area = 2.0 * (0.5 * 1.4 * 0.1f64.sin()) + 0.5 * 1.96 * 0.4 - 0.5 * 0.6;
        let volume = |solid: &Solid| Brep::of(solid).volume;
        near(volume(&tooth), 3.0 * area, 1e-8);
        let joined = combine(&wheel, &tooth, Op::Union).unwrap();
        near(volume(&joined), 3.0 * (PI + area), 1e-8);
        assert_eq!(Brep::of(&joined).faces.len(), 6);
        near(volume(&combine(&tooth, &over, Op::Intersection).unwrap()), 3.0 * area, 1e-8);
        assert!(combine(&tooth, &over, Op::Difference).unwrap().facets.is_empty());
    }

    /// The B-splines that other programs get are as near to it as they say.
    #[test]
    fn its_b_spline_is_near_it() {
        let arc = NurbsCurve::arc(&Frame::translation(v3(1.5, 0.0, 0.0)), 0.8, 0.3, 4.0);
        for turn in [0.02, -2.0, 40.0] {
            let s = Helical::new(Frame::WORLD, arc.clone(), turn, -1.0, 2.0).unwrap();
            let (nurbs, edge) = (s.nurbs().unwrap(), s.iso(0, 0.9, 2.0, -1.0).unwrap());
            let (low, high) = arc.range();
            for k in 0..=400 {
                let (u, v) = (low + (high - low) * f64::from(k % 21) / 20.0, -1.0 + 3.0 * f64::from(k) / 400.0);
                assert!(nurbs.jet::<false>(u, v).0.p.dist(s.jet(u, v).0.p) < FIT, "{turn} {u} {v}");
                assert!(edge.at(1.0 - v).dist(s.jet(0.9, v).0.p) < FIT, "{turn} {v}");
            }
        }
    }
}
