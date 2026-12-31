//! B-spline curves, rational ones too: what a spline or an ellipse of a sketch is.

use std::f64::consts::TAU;

use crate::math::{Frame, V3, v3};
use crate::solid::{KernelError, Result};

/// A point with its weight, all but the weight multiplied by it.
type P4 = [f64; 4];

fn heavy(p: V3, w: f64) -> P4 {
    [p.x * w, p.y * w, p.z * w, w]
}

fn light(p: P4) -> (V3, f64) {
    (v3(p[0], p[1], p[2]) * (1.0 / p[3]), p[3])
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
