//! The curve Fusion lays through the points of a fitted spline.
//!
//! It has five spans of degree 5 between two points, and of all curves like that through the points
//! at their parameters it is the one that bends the least: what is weighed is the integral of its
//! first three derivatives squared. So its control points come from one system of linear equations.
//! The numbers in it were measured in Fusion.

use crate::math::{V2, V3, WELD, v2, v3};
use crate::nurbs::{NurbsCurve, basis, spans};
use crate::solid::{KernelError, Result};

const DEGREE: usize = 5;
/// Spans between two points.
const SPANS: usize = 5;
/// What the first, second and third derivative count for.
const WEIGHTS: [f64; 3] = [125.0, 4.882_812_202_5, 1.0];
/// Is added to the length of every chord, over their number, before its root is taken. In cm. Fitted to
/// the control points Fusion has for 29 sets of 2 to 30 points, 0.1 to 100 cm wide, which then come out
/// to 4e-11.
const SLACK: f64 = 0.22;
/// Half the length of a tangent handle that pulls with 1, for a curve of size 1. Fitted to some 315
/// handles on 15 curves, to 1e-8.
const HANDLE: f64 = 0.102;
/// How much wider and higher than the curve the box is that its size is taken from. In cm. Fitted to 5
/// handles read to 1e-15, on two straight curves and three bent ones; without it they are 2e-9 to 6e-9 off.
const ROOM: f64 = 2e-8;

/// A fitted spline.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    pub points: Vec<V2>,
    pub closed: bool,
    /// What pulls at its first and its last point.
    pub ends: [Option<Pull>; 2],
}

/// How a curve runs through an end: which way, and how fast for the distance to the next point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub along: V2,
    pub strength: f64,
}

impl Fitted {
    pub fn new(points: Vec<V2>, closed: bool) -> Fitted {
        Fitted { points, closed, ends: [None; 2] }
    }

    fn chords(&self) -> Vec<V2> {
        let mut out: Vec<V2> = self.points.windows(2).map(|w| w[1] - w[0]).collect();
        if let (true, [first, .., last]) = (self.closed, &self.points[..]) {
            out.push(*first - *last);
        }
        out
    }

    /// The steps of the parameter from each point to the next, which make 1 together.
    fn steps(&self) -> Vec<f64> {
        let chords = self.chords();
        let roots: Vec<f64> = chords.iter().map(|c| (c.len() + SLACK / chords.len() as f64).sqrt()).collect();
        let whole: f64 = roots.iter().sum();
        roots.iter().map(|r| r / whole).collect()
    }

    /// How fast a curve runs through an end that is pulled there with a strength of 1.
    fn pace(&self, last: bool, along: V2) -> f64 {
        let (chords, steps) = (self.chords(), self.steps());
        let i = if last { chords.len() - 1 } else { 0 };
        (3.0 * chords[i].len() - along.unit().dot(chords[i])) * 0.5 / steps[i]
    }

    pub fn curve(&self) -> Result<NurbsCurve> {
        if self.points.len() < 2 {
            return Err(KernelError::Impossible("A spline needs two points or more.".into()));
        }
        if self.closed && self.points.len() < 3 {
            return Err(KernelError::Impossible("A closed spline needs three points or more.".into()));
        }
        let twice = |i: usize| self.points[..i].iter().any(|p| p.dist(self.points[i]) < WELD);
        if (1..self.points.len()).any(twice) {
            return Err(KernelError::Unsupported("A spline with two of its points in one place".into()));
        }
        let steps = self.steps();
        let pieces = SPANS * steps.len();
        let mut knots = vec![0.0; DEGREE];
        knots.extend((0..=pieces).map(|i| i as f64 / pieces as f64));
        knots.extend([1.0; DEGREE]);
        let bases = Bases::new(&knots);
        let n = pieces + DEGREE;
        // What it has to meet: a row of numbers for the control points, and what they come to.
        let mut rows: Vec<(Vec<f64>, V2)> = Vec::new();
        let mut t = 0.0;
        for (i, p) in self.points.iter().enumerate() {
            rows.push((bases.at(t, 0), *p));
            t = if i + 1 == steps.len() { 1.0 } else { t + steps.get(i).unwrap_or(&0.0) };
        }
        if self.closed {
            // It runs on where it began, up to the fourth derivative.
            for order in 0..DEGREE {
                let (end, start) = (bases.at(1.0, order), bases.at(0.0, order));
                let row: Vec<f64> = end.iter().zip(&start).map(|(a, b)| a - b).collect();
                let most = row.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
                rows.push((row.iter().map(|v| v / most).collect(), v2(0.0, 0.0)));
            }
        } else {
            for (last, pull) in [false, true].into_iter().zip(self.ends) {
                if let Some(Pull { along, strength }) = pull {
                    let v = along.unit() * (strength * self.pace(last, along));
                    rows.push((bases.at(f64::from(u8::from(last)), 1), v));
                }
            }
        }
        let bend = bases.bend();
        let most = bend.iter().flatten().fold(0.0, |m: f64, v| m.max(v.abs()));
        let size = n + rows.len();
        let mut a = vec![vec![0.0; size]; size];
        let mut b = vec![v2(0.0, 0.0); size];
        for (to, from) in a.iter_mut().zip(&bend) {
            to.iter_mut().zip(from).for_each(|(to, from)| *to = from / most);
        }
        for (i, (row, value)) in rows.into_iter().enumerate() {
            for (j, v) in row.into_iter().enumerate() {
                a[n + i][j] = v;
                a[j][n + i] = v;
            }
            b[n + i] = value;
        }
        let points: Vec<V3> = eliminate(a, b)?[..n].iter().map(|p| v3(p.x, p.y, 0.0)).collect();
        NurbsCurve::new(DEGREE, knots, points, vec![1.0; n])
    }

    /// How the curve runs through an end as it is.
    pub fn pull(&self, last: bool) -> Result<Pull> {
        Ok(self.pulled(last, &self.curve()?))
    }

    /// How a curve through these points runs through an end, whatever pulls at it there.
    pub fn pulled(&self, last: bool, curve: &NurbsCurve) -> Pull {
        let v = derived(curve, f64::from(u8::from(last)), 1);
        Pull { along: v.unit(), strength: v.len() / self.pace(last, v) }
    }

    /// Half the length of a tangent handle that pulls with a strength of 1. Fusion takes the size of
    /// the curve from a few points of it. With more than three to go through it is not known how many.
    pub fn handle(&self) -> Option<f64> {
        if self.points.len() > 3 || self.closed {
            return None;
        }
        let free = Fitted { ends: [None; 2], ..self.clone() }.curve().ok()?;
        const PARTS: usize = 8;
        let ts: Vec<f64> = (0..=PARTS).map(|i| i as f64 / PARTS as f64).collect();
        let at: Vec<V2> = ts.iter().map(|t| free.at(*t)).map(|p| v2(p.x, p.y)).collect();
        let runs: Vec<V2> = ts.iter().map(|t| derived(&free, *t, 1)).collect();
        let middle = at.iter().fold(v2(0.0, 0.0), |s, p| s + *p) * (1.0 / at.len() as f64);
        let sum = |f: &dyn Fn(V2) -> f64| at.iter().map(|p| f(*p - middle)).sum::<f64>();
        let (xx, yy, xy) = (sum(&|p| p.x * p.x), sum(&|p| p.y * p.y), sum(&|p| p.x * p.y));
        let (s, c) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
        // The box along the way it lies, pushed out where it goes furthest between two of the points.
        let wide = |axis: V2| {
            let far: Vec<f64> = at.iter().map(|p| (*p - middle).dot(axis)).collect();
            let out =
                |i: usize| if i.is_multiple_of(PARTS) { 0.0 } else { 2.0 * runs[i].dot(axis).abs() / PARTS as f64 };
            let order = |i: &usize, j: &usize| far[*i].total_cmp(&far[*j]);
            let (low, high) = ((0..=PARTS).min_by(order).unwrap_or(0), (0..=PARTS).max_by(order).unwrap_or(0));
            far[high] + out(high) - far[low] + out(low) + ROOM
        };
        let (long, across) = (wide(v2(c, s)), wide(v2(-s, c)));
        Some(HANDLE * v2(c.abs() * long + s.abs() * across, s.abs() * long + c.abs() * across).len())
    }
}

/// The first derivative of a curve without weights, or one of a higher order.
pub fn derived(curve: &NurbsCurve, t: f64, order: usize) -> V2 {
    let (p, knots) = (curve.degree, &curve.knots);
    let span = (p..curve.points.len()).rev().find(|&i| knots[i] <= t && knots[i] < knots[i + 1]).unwrap_or(p);
    let wide = knots[span + 1] - knots[span];
    let k = (t - knots[span]) / wide;
    let v = basis(knots, p, span)
        .iter()
        .zip(&curve.points[span - p..])
        .fold(V3::ZERO, |sum, (terms, q)| sum + *q * value(terms, k, order));
    v2(v.x, v.y) * wide.powi(-(order as i32))
}

/// A derivative of a polynomial.
fn value(terms: &[f64], x: f64, order: usize) -> f64 {
    terms.iter().enumerate().skip(order).map(|(i, c)| c * falling(i, order) * x.powi((i - order) as i32)).sum()
}

/// The basis functions of a row of knots, as polynomials on each span.
struct Bases {
    /// Where each span begins, how wide it is, and the functions that are not zero there.
    spans: Vec<(f64, f64, Vec<Vec<f64>>)>,
}

/// The number that comes before a power of `x` when `x` to that power is derived.
fn falling(power: usize, order: usize) -> f64 {
    (0..order).map(|i| power as f64 - i as f64).product()
}

impl Bases {
    fn new(knots: &[f64]) -> Bases {
        let of = |i: usize| (knots[i], knots[i + 1] - knots[i], basis(knots, DEGREE, i));
        Bases { spans: spans(knots, DEGREE).into_iter().map(of).collect() }
    }

    /// A derivative of every function at a parameter.
    fn at(&self, t: f64, order: usize) -> Vec<f64> {
        let span = self.spans.iter().rposition(|s| s.0 <= t).unwrap_or(0);
        let (from, wide, functions) = &self.spans[span];
        let x = (t - from) / wide;
        let mut out = vec![0.0; self.spans.len() + DEGREE];
        for (out, terms) in out[span..].iter_mut().zip(functions) {
            *out = value(terms, x, order) / wide.powi(order as i32);
        }
        out
    }

    /// What is weighed of a curve, for each two of its control points.
    fn bend(&self) -> Vec<Vec<f64>> {
        let n = self.spans.len() + DEGREE;
        let mut out = vec![vec![0.0; n]; n];
        for (span, (_, wide, functions)) in self.spans.iter().enumerate() {
            for (order, weight) in (1..).zip(WEIGHTS) {
                let scale = weight * wide.powi(1 - 2 * order as i32);
                let derived: Vec<Vec<f64>> = functions
                    .iter()
                    .map(|f| f.iter().enumerate().skip(order).map(|(i, c)| c * falling(i, order)).collect())
                    .collect();
                for (i, f) in derived.iter().enumerate() {
                    for (j, g) in derived.iter().enumerate() {
                        let mut whole = 0.0;
                        for (p, a) in f.iter().enumerate() {
                            whole += g.iter().enumerate().map(|(q, b)| a * b / (p + q + 1) as f64).sum::<f64>();
                        }
                        out[span + i][span + j] += scale * whole;
                    }
                }
            }
        }
        out
    }
}

/// Solves `a x = b`.
fn eliminate(mut a: Vec<Vec<f64>>, mut b: Vec<V2>) -> Result<Vec<V2>> {
    let n = b.len();
    for i in 0..n {
        let best = (i..n).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs())).unwrap_or(i);
        a.swap(i, best);
        b.swap(i, best);
        if a[i][i].abs() < 1e-300 {
            return Err(KernelError::Broken("The spline has no one curve through its points.".into()));
        }
        let (done, left) = a.split_at_mut(i + 1);
        let row = &done[i];
        for (k, other) in left.iter_mut().enumerate() {
            let f = other[i] / row[i];
            if f != 0.0 {
                other[i..].iter_mut().zip(&row[i..]).for_each(|(x, y)| *x -= f * y);
                b[i + 1 + k] = b[i + 1 + k] - b[i] * f;
            }
        }
    }
    for i in (0..n).rev() {
        let sum = (i + 1..n).fold(b[i], |s, j| s - b[j] * a[i][j]);
        b[i] = sum * (1.0 / a[i][i]);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(text: &str) -> Vec<V2> {
        let number = |s: &str| s.parse::<f64>().unwrap();
        text.split_whitespace().map(|p| p.split_once(',').unwrap()).map(|(x, y)| v2(number(x), number(y))).collect()
    }

    fn off(curve: &NurbsCurve, wanted: &[V2]) -> f64 {
        assert_eq!(curve.points.len(), wanted.len());
        curve.points.iter().zip(wanted).map(|(p, q)| p.dist(v3(q.x, q.y, 0.0))).fold(0.0, f64::max)
    }

    /// The points of splines and the control points Fusion made of them.
    #[test]
    fn runs_as_fusion_draws_it() {
        let all = include_str!("fitted_splines.txt");
        assert_eq!(all.lines().count(), 13);
        for line in all.lines() {
            let (from, to) = line.split_once(" : ").unwrap();
            let (kind, from) = from.split_once(' ').unwrap();
            let curve = Fitted::new(points(from), kind == "closed").curve().unwrap();
            let miss = off(&curve, &points(to));
            assert!(miss < 1e-9, "{from}: {miss:e}");
        }
    }

    fn near(p: V3, x: f64, y: f64) {
        assert!(p.dist(v3(x, y, 0.0)) < 1e-9, "{p:?} is not {x}, {y}");
    }

    /// A line along the end, then one along the start, and then a point that moves.
    #[test]
    fn tangents_keep_their_strength() {
        let mut s = Fitted::new(points("0,0 1,2 4,1 6,3"), false);
        let line = |s: &Fitted, last: bool, along: V2| Pull { along, ..s.pull(last).unwrap() };
        s.ends[1] = Some(line(&s, true, v2(2.0, 0.5)));
        let curve = s.curve().unwrap();
        near(curve.points[1], -0.030_499_693_270_162, 0.210_602_318_717_911);
        near(curve.points[18], 5.823_853_035_650_268, 2.955_963_258_912_567);
        let one = s.ends[1].unwrap().strength;
        let mut moved = s.clone();
        moved.points[1] = v2(1.4, 1.3);
        near(moved.curve().unwrap().points[1], 0.012_909_329_015_678, 0.134_604_692_892_741);
        // The two of them get the mean of what each would have.
        let second = line(&s, false, v2(-2.0, 0.0));
        assert!((one - 1.524_494_0).abs() < 1e-6 && (second.strength - 1.982_528_1).abs() < 1e-6);
        let strength = (one + second.strength) * 0.5;
        s.ends = [Some(Pull { strength, ..second }), Some(Pull { strength, ..s.ends[1].unwrap() })];
        let curve = s.curve().unwrap();
        near(curve.points[1], -0.297_775_825_336_003, 0.0);
        near(curve.points[18], 5.797_391_363_204_18, 2.949_347_840_801_045);
    }

    /// Where the end of a handle lies when it is switched on, and one that was drawn longer.
    #[test]
    fn handles_are_as_long_as_fusion_draws_them() {
        for (from, x, y) in [
            ("0,0 3,0", 0.306_000_002_000_158, 0.0),
            ("0,0 0.3623577544766736,0.9320390859672263", 0.036_960_492_170_875, 0.095_067_989_891_876),
            ("0,0 1,0 1,2", 0.419_311_455_447_164, -0.177_899_868_299_354),
            ("0,0 1,0 1,1", 0.306_482_630_073_523, -0.094_837_257_533_880),
            (
                "0,0 0.9659258262890683,0.25881904510252074 0.7071067811865476,1.224744871391589",
                0.310_894_197_305_630,
                -0.011_910_935_258_172,
            ),
        ] {
            let s = Fitted::new(points(from), false);
            let pull = s.pull(false).unwrap();
            let half = pull.along * (pull.strength * s.handle().unwrap());
            assert!(half.dist(v2(x, y)) < 1e-9, "{half:?} {x} {y}");
        }
        let mut s = Fitted::new(points("0,0 1,0 1,2"), false);
        s.ends[0] = Some(Pull { along: v2(1.0, 0.0), strength: 1.0 / s.handle().unwrap() });
        near(s.curve().unwrap().points[1], 0.154_235_148_816_428, 0.0);
    }
}
