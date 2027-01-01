//! B-spline surfaces and curves, rational ones too: what the sides of a loft lie on, and what a spline or
//! an ellipse of a sketch is.
//!
//! A surface is kept as it was given and, for working with it, as one polynomial for each pair of
//! spans between its knots. What is asked of a surface is in [`FreeForm`](crate::freeform::FreeForm).

use std::f64::consts::TAU;

use crate::freeform::{Bend, Spans, Spot};
use crate::math::{Frame, V3, v3};
use crate::solid::{Bounds, KernelError, Result};

/// A point with its weight, all but the weight multiplied by it.
pub(crate) type P4 = [f64; 4];

pub(crate) fn heavy(p: V3, w: f64) -> P4 {
    [p.x * w, p.y * w, p.z * w, w]
}

fn light(p: P4) -> (V3, f64) {
    (v3(p[0], p[1], p[2]) * (1.0 / p[3]), p[3])
}

pub(crate) fn mix(a: P4, b: P4, k: f64) -> P4 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

/// The basis functions that are not zero between two knots, each as a polynomial in how far it is
/// between them, from 0 to 1.
pub(crate) fn basis(knots: &[f64], degree: usize, span: usize) -> Vec<Vec<f64>> {
    let (from, wide) = (knots[span], knots[span + 1] - knots[span]);
    let mut out = vec![vec![1.0]];
    for q in 1..=degree {
        let mut next = vec![vec![0.0; q + 1]; q + 1];
        for (r, old) in out.iter().enumerate() {
            // The function that begins at this knot, times what it rises by and falls by.
            let first = span + r + 1 - q;
            let (low, high) = (knots[first], knots[first + q]);
            let k = 1.0 / (high - low);
            let (rise, fall) = ([(from - low) * k, wide * k], [(high - from) * k, -wide * k]);
            for (power, c) in old.iter().enumerate() {
                for i in 0..2 {
                    next[r + 1][power + i] += c * rise[i];
                    next[r][power + i] += c * fall[i];
                }
            }
        }
        out = next;
    }
    out
}

fn check_knots(knots: &[f64], degree: usize, count: usize) -> Result<()> {
    let wrong = |why: &str| Err(KernelError::Impossible(format!("The B-spline has {why}.")));
    if degree == 0 || count <= degree {
        return wrong("fewer control points than its degree asks for");
    }
    if knots.len() != count + degree + 1 {
        return wrong("a number of knots that does not fit its control points and degree");
    }
    if knots.iter().any(|k| !k.is_finite()) || knots.windows(2).any(|w| w[0] > w[1]) {
        return wrong("knots that are not in order");
    }
    // More of the same knot than this in the middle would part it.
    let parted = (1..count).any(|i| knots[i] == knots[i + degree] && i + degree < count);
    if parted || knots[degree] >= knots[count] {
        return wrong("a gap in it");
    }
    Ok(())
}

/// The stretches between knots that are no point: the number of the knot each begins at.
pub(crate) fn spans(knots: &[f64], degree: usize) -> Vec<usize> {
    let whole = knots[knots.len() - 1 - degree] - knots[degree];
    (degree..knots.len() - 1 - degree).filter(|&i| knots[i + 1] - knots[i] > 1e-12 * whole).collect()
}

/// A B-spline curve.
#[derive(Clone, Debug, PartialEq)]
pub struct NurbsCurve {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub points: Vec<V3>,
    pub weights: Vec<f64>,
}

impl NurbsCurve {
    /// The same from its end to its beginning.
    pub fn reversed(&self) -> NurbsCurve {
        let mut out = self.clone();
        out.points.reverse();
        out.weights.reverse();
        out.knots = self.knots.iter().rev().map(|k| 1.0 - k).collect();
        out
    }

    pub fn new(degree: usize, knots: Vec<f64>, points: Vec<V3>, weights: Vec<f64>) -> Result<NurbsCurve> {
        check_knots(&knots, degree, points.len())?;
        if weights.len() != points.len() || weights.iter().any(|w| !w.is_finite() || *w <= 0.0) {
            return Err(KernelError::Impossible("A B-spline curve needs a weight above zero for each point.".into()));
        }
        Ok(NurbsCurve { degree, knots, points, weights })
    }

    pub fn line(a: V3, b: V3) -> NurbsCurve {
        NurbsCurve { degree: 1, knots: vec![0.0, 0.0, 1.0, 1.0], points: vec![a, b], weights: vec![1.0; 2] }
    }

    /// An arc about the frame's z axis, exactly. It is as many pieces as quarter turns.
    pub fn arc(frame: &Frame, r: f64, start: f64, sweep: f64) -> NurbsCurve {
        let pieces = (sweep.abs() / (TAU / 4.0) - 1e-9).ceil().max(1.0) as usize;
        let half = sweep / pieces as f64 * 0.5;
        let (mut points, mut weights, mut knots) = (Vec::new(), Vec::new(), vec![0.0; 3]);
        for i in 0..=2 * pieces {
            let (between, (s, c)) = (i % 2 == 1, (start + half * i as f64).sin_cos());
            let out = if between { r / half.cos() } else { r };
            points.push(frame.point(v3(out * c, out * s, 0.0)));
            weights.push(if between { half.cos() } else { 1.0 });
            if !between && i > 0 {
                knots.extend([i as f64 / (2 * pieces) as f64; 2]);
            }
        }
        knots.push(1.0);
        if sweep.abs() > TAU - 1e-9 {
            points[2 * pieces] = points[0];
        }
        NurbsCurve { degree: 2, knots, points, weights }
    }

    pub fn is_rational(&self) -> bool {
        self.weights.iter().any(|w| (w - self.weights[0]).abs() > 1e-12 * self.weights[0])
    }

    /// Where its parameter begins and ends.
    pub fn range(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.points.len()])
    }

    pub fn at(&self, t: f64) -> V3 {
        let p = self.degree;
        let t = t.clamp(self.range().0, self.range().1);
        let span = (p..self.points.len()).rev().find(|&i| self.knots[i] <= t && self.knots[i] < self.knots[i + 1]);
        let span = span.unwrap_or(p);
        let mut d: Vec<P4> = (0..=p).map(|j| heavy(self.points[span - p + j], self.weights[span - p + j])).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let (low, high) = (self.knots[span - p + j], self.knots[span + 1 + j - r]);
                let k = (t - low) / (high - low);
                d[j] = std::array::from_fn(|i| d[j - 1][i] * (1.0 - k) + d[j][i] * k);
            }
        }
        light(d[p]).0
    }
}

/// One of the polynomials a surface is made of.
#[derive(Clone, Debug)]
struct Cell {
    /// By the power of u and then of v, both from 0 to 1 over the cell.
    terms: Vec<P4>,
    /// Round its control points, so round all of it.
    bounds: Bounds,
}

/// A B-spline surface.
#[derive(Clone, Debug)]
pub struct Nurbs {
    degree: [usize; 2],
    count: [usize; 2],
    knots: [Vec<f64>; 2],
    points: Vec<V3>,
    weights: Vec<f64>,
    spans: Spans,
    cells: Vec<Cell>,
    rational: bool,
}

impl PartialEq for Nurbs {
    fn eq(&self, o: &Nurbs) -> bool {
        self.degree == o.degree && self.knots == o.knots && self.points == o.points && self.weights == o.weights
    }
}

impl Nurbs {
    /// From its degrees, knots, control points (all of the first row along v first) and weights.
    pub fn new(degree: [usize; 2], knots: [Vec<f64>; 2], points: Vec<V3>, weights: Vec<f64>) -> Result<Nurbs> {
        let count = [0, 1].map(|i| knots[i].len().saturating_sub(degree[i] + 1));
        if points.len() != count[0] * count[1] || points.iter().any(|p| !p.len().is_finite()) {
            return Err(KernelError::Impossible(
                "The B-spline surface has not as many points as its knots ask for.".into(),
            ));
        }
        if weights.len() != points.len() || weights.iter().any(|w| !w.is_finite() || *w <= 0.0) {
            return Err(KernelError::Impossible("A B-spline surface needs a weight above zero for each point.".into()));
        }
        for i in 0..2 {
            check_knots(&knots[i], degree[i], count[i])?;
        }
        let rational = weights.iter().any(|w| (w - weights[0]).abs() > 1e-12 * weights[0]);
        let [us, vs] = [0, 1].map(|i| {
            spans(&knots[i], degree[i]).into_iter().map(|s| (s, basis(&knots[i], degree[i], s))).collect::<Vec<_>>()
        });
        let mut cells = Vec::with_capacity(us.len() * vs.len());
        for (su, bu) in &us {
            for (sv, bv) in &vs {
                let mut terms = vec![[0.0; 4]; (degree[0] + 1) * (degree[1] + 1)];
                let mut bounds = Bounds::EMPTY;
                for (i, fu) in bu.iter().enumerate() {
                    for (j, fv) in bv.iter().enumerate() {
                        let at = (su - degree[0] + i) * count[1] + sv - degree[1] + j;
                        let p = heavy(points[at], weights[at]);
                        bounds = bounds.join(&Bounds { min: points[at], max: points[at] });
                        for (a, cu) in fu.iter().enumerate() {
                            for (b, cv) in fv.iter().enumerate() {
                                let term = &mut terms[a * (degree[1] + 1) + b];
                                *term = mix(*term, p, cu * cv);
                            }
                        }
                    }
                }
                cells.push(Cell { terms, bounds });
            }
        }
        let ends = |i: usize, list: &[(usize, Vec<Vec<f64>>)]| -> Vec<(f64, f64)> {
            list.iter().map(|(s, _)| (knots[i][*s], knots[i][s + 1])).collect()
        };
        let spans = Spans([ends(0, &us), ends(1, &vs)]);
        Ok(Nurbs { degree, count, knots, points, weights, spans, cells, rational })
    }

    /// The surface through curves that take the place of control points along v: each has the same
    /// degree, knots and weights, as the sections of a loft and what is between them have.
    pub fn over(rows: &[NurbsCurve], degree: usize, knots: Vec<f64>) -> Result<Nurbs> {
        let Some(first) = rows.first() else {
            return Err(KernelError::Impossible("A surface over no curves.".into()));
        };
        let like =
            |c: &NurbsCurve| c.degree == first.degree && c.points.len() == first.points.len() && c.knots == first.knots;
        if !rows.iter().all(like) {
            return Err(KernelError::Impossible("The curves a surface is made over have different knots.".into()));
        }
        let each = || (0..first.points.len()).flat_map(|i| rows.iter().map(move |c| (c.points[i], c.weights[i])));
        let (points, weights) = each().unzip();
        Nurbs::new([first.degree, degree], [first.knots.clone(), knots], points, weights)
    }

    pub fn degree(&self) -> [usize; 2] {
        self.degree
    }

    /// How many control points there are along u and along v.
    pub fn count(&self) -> [usize; 2] {
        self.count
    }

    pub fn knots(&self) -> [&[f64]; 2] {
        [&self.knots[0], &self.knots[1]]
    }

    pub fn points(&self) -> &[V3] {
        &self.points
    }

    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    pub fn is_rational(&self) -> bool {
        self.rational
    }

    /// The point times its weight, and that.
    pub(crate) fn heavy_at(&self, u: f64, v: f64) -> P4 {
        let (iu, iv) = (self.spans.of(0, u), self.spans.of(1, v));
        let part = |(a, b): (f64, f64), t: f64| (t - a) / (b - a);
        let (tu, tv) = (part(self.spans.0[0][iu], u), part(self.spans.0[1][iv], v));
        let terms = &self.cells[iu * self.spans.0[1].len() + iv].terms;
        terms
            .chunks_exact(self.degree[1] + 1)
            .rev()
            .fold([0.0; 4], |sum, row| mix(row.iter().rev().fold([0.0; 4], |sum, term| mix(*term, sum, tv)), sum, tu))
    }

    pub(crate) fn jet<const SECOND: bool>(&self, u: f64, v: f64) -> (Spot, Bend) {
        let (iu, iv) = (self.spans.of(0, u), self.spans.of(1, v));
        let ((ua, ub), (va, vb)) = (self.spans.0[0][iu], self.spans.0[1][iv]);
        let (hu, hv) = (1.0 / (ub - ua), 1.0 / (vb - va));
        let (tu, tv) = ((u - ua) * hu, (v - va) * hv);
        let terms = &self.cells[iu * self.spans.0[1].len() + iv].terms;
        const O: P4 = [0.0; 4];
        let (mut s, mut su, mut suu, mut sv, mut suv, mut svv) = (O, O, O, O, O, O);
        for row in terms.chunks_exact(self.degree[1] + 1).rev() {
            let (mut r, mut rv, mut rvv) = (O, O, O);
            for term in row.iter().rev() {
                if SECOND {
                    rvv = mix(rv, rvv, tv);
                }
                rv = mix(r, rv, tv);
                r = mix(*term, r, tv);
            }
            if SECOND {
                suu = mix(su, suu, tu);
                suv = mix(sv, suv, tu);
                svv = mix(rvv, svv, tu);
            }
            su = mix(s, su, tu);
            s = mix(r, s, tu);
            sv = mix(rv, sv, tu);
        }
        let flat = |p: P4| v3(p[0], p[1], p[2]);
        let k = 1.0 / s[3];
        let p = flat(s) * k;
        let (du, dv) = ((flat(su) - p * su[3]) * k, (flat(sv) - p * sv[3]) * k);
        let mut bend = Bend::default();
        if SECOND {
            // Horner's rule leaves half of a second derivative.
            bend = Bend {
                uu: (flat(suu) * 2.0 - du * (2.0 * su[3]) - p * (2.0 * suu[3])) * (k * hu * hu),
                uv: (flat(suv) - du * sv[3] - dv * su[3] - p * suv[3]) * (k * hu * hv),
                vv: (flat(svv) * 2.0 - dv * (2.0 * sv[3]) - p * (2.0 * svv[3])) * (k * hv * hv),
            };
        }
        (Spot { u, v, p, du: du * hu, dv: dv * hv }, bend)
    }

    /// Moved by a frame read as a transform. A reflection turns u round, so that the normal goes with
    /// the points.
    pub fn moved(&self, by: &Frame) -> Nurbs {
        let mut points: Vec<V3> = self.points.iter().map(|p| by.point(*p)).collect();
        let (mut weights, mut knots) = (self.weights.clone(), self.knots.clone());
        if by.is_mirrored() {
            let turned = |i: usize| (self.count[0] - 1 - i / self.count[1]) * self.count[1] + i % self.count[1];
            points = (0..points.len()).map(|i| points[turned(i)]).collect();
            weights = (0..weights.len()).map(|i| self.weights[turned(i)]).collect();
            let (low, high) = self.spans.range(0);
            knots[0] = knots[0].iter().rev().map(|k| low + high - k).collect();
        }
        // What was right stays so.
        Nurbs::new(self.degree, knots, points, weights).unwrap_or_else(|_| self.clone())
    }

    /// The part of the curve where a parameter stands still, from one value of the other to another,
    /// which may be the smaller.
    pub fn iso(&self, dir: usize, at: f64, from: f64, to: f64) -> NurbsCurve {
        let run = 1 - dir;
        let (low, high) = (from.min(to), from.max(to));
        let degree = self.degree[run];
        let still = self.spans.of(dir, at);
        let (a, b) = self.spans.0[dir][still];
        let x = (at - a) / (b - a);
        let mut pieces: Vec<(f64, Vec<P4>)> = Vec::new();
        for (i, (a, b)) in self.spans.0[run].iter().enumerate() {
            let (first, last) = (i == 0, i + 1 == self.spans.0[run].len());
            let (p, q) = (if first { low } else { low.max(*a) }, if last { high } else { high.min(*b) });
            if q - p <= 1e-12 * self.spans.wide(run) {
                continue;
            }
            let cell = if dir == 0 { still * self.spans.0[1].len() + i } else { i * self.spans.0[1].len() + still };
            // The polynomial along the curve, and then that over the part of the cell.
            let line: Vec<P4> = (0..=degree)
                .map(|k| {
                    (0..=self.degree[dir]).rev().fold([0.0; 4], |sum, m| {
                        let (iu, iv) = if dir == 0 { (m, k) } else { (k, m) };
                        mix(self.cells[cell].terms[iu * (self.degree[1] + 1) + iv], sum, x)
                    })
                })
                .collect();
            let (s, h) = ((p - a) / (b - a), (q - p) / (b - a));
            let mut part = vec![[0.0; 4]; degree + 1];
            for (k, term) in line.iter().enumerate() {
                for (m, out) in part.iter_mut().enumerate().take(k + 1) {
                    *out = mix(*out, *term, choose(k, m) * s.powi((k - m) as i32) * h.powi(m as i32));
                }
            }
            let control = (0..=degree)
                .map(|j| (0..=j).fold([0.0; 4], |sum, m| mix(sum, part[m], choose(j, m) / choose(degree, m))));
            pieces.push((q, control.collect()));
        }
        let mut knots = vec![low; degree + 1];
        let mut points: Vec<P4> = Vec::new();
        for (end, control) in pieces {
            points.extend(&control[usize::from(!points.is_empty())..]);
            knots.extend(vec![end; degree]);
        }
        knots.push(high);
        if from > to {
            points.reverse();
            knots = knots.iter().rev().map(|k| low + high - k).collect();
        }
        let (points, weights) = points.into_iter().map(light).unzip();
        NurbsCurve { degree, knots, points, weights }
    }

    pub(crate) fn spans(&self) -> &Spans {
        &self.spans
    }

    /// Round the part between two pairs of knots.
    pub(crate) fn bounds(&self, cell: usize) -> Bounds {
        self.cells[cell].bounds
    }
}

fn choose(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |c, i| c * (n - i) as f64 / (i + 1) as f64)
}
