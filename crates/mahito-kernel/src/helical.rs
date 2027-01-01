//! The surface a curve makes that turns about an axis as it moves along it: a side of a helical gear, or a
//! flank of a thread. It is exact. Only what is written for other programs is a B-spline, which is near it.

use std::f64::consts::TAU;

use crate::freeform::{Bend, Spans, Spot};
use crate::math::{Frame, V3, v3};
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
        let even = |(a, b): (f64, f64), n: f64| {
            let n = (n - 1e-9).ceil().max(1.0) as usize;
            (0..n).map(move |i| (a + (b - a) * i as f64 / n as f64, a + (b - a) * (i + 1) as f64 / n as f64))
        };
        let across = self.pieces.iter().flat_map(|(ends, _)| {
            let long = self.at(ends.0).0.dist(self.at(ends.1).0);
            even(*ends, if self.curve.degree == 1 { long * self.turn.abs() } else { 1.0 })
        });
        let along = even((self.from, self.to), (self.to - self.from) * self.turn.abs() / STRETCH);
        Spans([across.collect(), along.collect()])
    }

    /// The point of the curve at a parameter, and how it moves and bends there.
    fn at(&self, u: f64) -> (V3, V3, V3) {
        let i = self.pieces.partition_point(|((_, b), _)| *b <= u).min(self.pieces.len() - 1);
        let ((a, b), terms) = &self.pieces[i];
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
        let i = self.pieces.partition_point(|((_, b), _)| *b <= u).min(self.pieces.len() - 1);
        let ((a, b), terms) = &self.pieces[i];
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

    /// The radius, if it is a piece of a cylinder about its axis.
    pub fn radius(&self) -> Option<f64> {
        let r = self.at(self.curve_start()).0;
        let r = r.x.hypot(r.y);
        let near = 1e-7 * r.max(1.0);
        let on = |((a, b), _): &((f64, f64), Vec<P4>)| {
            (0..=12).all(|i| {
                let p = self.at(a + (b - a) * f64::from(i) / 12.0).0;
                (p.x.hypot(p.y) - r).abs() < near
            })
        };
        self.pieces.iter().all(on).then_some(r)
    }

    fn curve_start(&self) -> f64 {
        self.curve.range().0
    }

    /// Moved by a frame read as a transform. In a mirror it turns the other way, and the curve begins at its other
    /// end, so that the normal goes with the points.
    pub fn moved(&self, by: &Frame) -> Option<Helical> {
        let frame = by.then(&self.frame);
        if !by.is_mirrored() {
            return Helical::new(frame, self.curve.clone(), self.turn, self.from, self.to).ok();
        }
        let (low, high) = self.curve.range();
        let mut curve = self.curve.clone();
        curve.points.reverse();
        curve.points.iter_mut().for_each(|p| p.y = -p.y);
        curve.weights.reverse();
        curve.knots = self.curve.knots.iter().rev().map(|k| low + high - k).collect();
        Helical::new(Frame { y: -frame.y, ..frame }, curve, -self.turn, self.from, self.to).ok()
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
    use crate::{Brep, Curve, Ends, Leg, Path, Profile, Registry, Solid, Twist, V2, Ways, twisted, v2};

    const Z: [V3; 2] = [V3::ZERO, V3 { x: 0.0, y: 0.0, z: 3.0 }];

    fn outline(points: &[V2]) -> Profile {
        let side = |i: usize| Curve::Line { a: points[i], b: points[(i + 1) % points.len()] };
        Profile { loops: vec![(0..points.len()).map(|i| (side(i), format!("s{i}").into())).collect()] }
    }

    fn square(x: f64, y: f64, a: f64) -> Profile {
        outline(&[v2(x - a, y - a), v2(x + a, y - a), v2(x + a, y + a), v2(x - a, y + a)])
    }

    fn turned(profile: &Profile, [a, b]: [V3; 2], at: f64, degrees: f64) -> Solid {
        let path = Path::new(vec![(Leg::Line { a, b }, "p".into())]).unwrap();
        let (path, _) = path.from_profile(&Frame { o: a.lerp(b, at), ..Frame::WORLD }, V3::ZERO).unwrap();
        let plane = Frame { o: v3(0.0, 0.0, a.lerp(b, at).z), ..Frame::WORLD };
        let twist = Twist { angle: degrees.to_radians(), joints: Vec::new() };
        let ends = Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::Y };
        twisted(&mut Registry::default(), &plane, profile, (&path, at * a.dist(b)), &twist, &ends).unwrap()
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
        let b = Brep::of(&turned(&Profile { loops: vec![vec![(arc, "a".into()), (line, "l".into())]] }, Z, 0.0, 75.0));
        near(b.volume, 3.015_928_947_446_201_7, 1e-9);
        near(b.area, 16.096_600_528_905_515, 1e-7);
        assert!(b.centre.dist(v3(0.914_620_3, 1.099_874_8, 1.5)) < 1e-7, "{:?}", b.centre);
        assert_eq!(b.faces.len(), 4);
    }
}
