//! B-spline surfaces and curves, rational ones too: what the sides of a loft lie on, and what a spline or
//! an ellipse of a sketch is.
//!
//! A surface is kept as it was given and, for working with it, as one polynomial for each pair of
//! spans between its knots. The first and the last of those go on a little past the border, so that
//! where two surfaces meet at one, both cross it and Newton's method finds it.

use std::f64::consts::TAU;

use crate::math::{Frame, V2, V3, v2, v3};
use crate::solid::{Bounds, KernelError, Result};
use crate::surface::Surface;

/// How far past its border a surface goes on, as a part of the span there.
const BEYOND: f64 = 0.1;
/// Between two places that a search for the nearest one begins at, the surface turns no further than this. From
/// so near, Newton's method does not end in another valley.
const TURN: f64 = std::f64::consts::PI / 12.0;
/// A border of a surface: the direction whose parameter stands still on it, and whether at its end.
pub type Side = (usize, bool);
pub const SIDES: [Side; 4] = [(0, false), (0, true), (1, false), (1, true)];

/// A point with its weight, all but the weight multiplied by it.
type P4 = [f64; 4];

fn heavy(p: V3, w: f64) -> P4 {
    [p.x * w, p.y * w, p.z * w, w]
}

fn light(p: P4) -> (V3, f64) {
    (v3(p[0], p[1], p[2]) * (1.0 / p[3]), p[3])
}

fn mix(a: P4, b: P4, k: f64) -> P4 {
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
        let t = t.clamp(self.range().0, self.range().1);
        light(blend(self.degree, &self.knots, |i| heavy(self.points[i], self.weights[i]), t)).0
    }

    /// The part of it from one parameter to another, which may be the smaller, with the knots it has there.
    pub(crate) fn part(&self, from: f64, to: f64) -> NurbsCurve {
        let (low, high) = (from.min(to), from.max(to));
        let mut ends = [low, high];
        let (cut, [low, high]) = (self.cut(&mut ends), ends);
        let p = self.degree;
        let first = cut.knots.partition_point(|k| *k <= low) - p;
        let last = cut.knots.partition_point(|k| *k < high);
        let mut knots = [&[low], &cut.knots[first..last + p], &[high]].concat();
        let (mut points, mut weights) = (cut.points[first - 1..last].to_vec(), cut.weights[first - 1..last].to_vec());
        if from > to {
            points.reverse();
            weights.reverse();
            knots = knots.iter().rev().map(|k| low + high - k).collect();
        }
        NurbsCurve { degree: p, knots, points, weights }
    }

    /// The same curve with control points of its own for each of its pieces.
    pub fn in_pieces(&self) -> NurbsCurve {
        let (low, high) = self.range();
        let mut at: Vec<f64> = self.knots.iter().copied().filter(|k| (low..=high).contains(k)).collect();
        at.dedup();
        self.cut(&mut at)
    }

    /// The same curve with a control point where it is at these parameters. One that is as good as a knot becomes that.
    fn cut(&self, at: &mut [f64]) -> NurbsCurve {
        let (p, mut knots) = (self.degree, self.knots.clone());
        let mut points: Vec<P4> = self.points.iter().zip(&self.weights).map(|(q, w)| heavy(*q, *w)).collect();
        let room = 1e-12 * (self.range().1 - self.range().0);
        for t in at {
            *t = knots.iter().copied().find(|k| (k - *t).abs() <= room).unwrap_or(*t);
            for _ in knots.iter().filter(|k| *k == t).count()..p {
                let k = knots.partition_point(|k| k <= t) - 1;
                let new = (k + 1 - p..=k)
                    .map(|i| mix_at(points[i - 1], points[i], (*t - knots[i]) / (knots[i + p] - knots[i])))
                    .collect::<Vec<_>>();
                points.splice(k + 1 - p..k, new);
                knots.insert(k + 1, *t);
            }
        }
        let (points, weights) = points.into_iter().map(light).unzip();
        NurbsCurve { degree: p, knots, points, weights }
    }
}

/// The point of a B-spline at a parameter, with its weight.
fn blend(p: usize, knots: &[f64], points: impl Fn(usize) -> P4, t: f64) -> P4 {
    let count = knots.len() - p - 1;
    let span = (p..count).rev().find(|&i| knots[i] <= t && knots[i] < knots[i + 1]).unwrap_or(p);
    let mut d: Vec<P4> = (0..=p).map(|j| points(span - p + j)).collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let (low, high) = (knots[span - p + j], knots[span + 1 + j - r]);
            d[j] = mix_at(d[j - 1], d[j], (t - low) / (high - low));
        }
    }
    d[p]
}

fn mix_at(a: P4, b: P4, k: f64) -> P4 {
    std::array::from_fn(|i| a[i] * (1.0 - k) + b[i] * k)
}

/// One of the polynomials a surface is made of.
#[derive(Clone, Debug)]
struct Cell {
    /// By the power of u and then of v, both from 0 to 1 over the cell.
    terms: Vec<P4>,
    /// Round its control points, so round all of it.
    bounds: Bounds,
    /// How many places there are along u and along v that a search for the nearest point can begin at.
    grid: [usize; 2],
    seeds: Vec<Seed>,
}

/// A place a search for the nearest point can begin at.
#[derive(Clone, Copy, Debug)]
struct Seed {
    p: V3,
    /// How far from it the surface is at most, up to the places round it. Below zero where another one says the same.
    reach: f64,
}

/// The point at two parameters, and how it moves with them.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub u: f64,
    pub v: f64,
    pub p: V3,
    pub du: V3,
    pub dv: V3,
}

#[derive(Clone, Copy, Debug, Default)]
struct Bend {
    uu: V3,
    uv: V3,
    vv: V3,
}

/// A B-spline surface. Its normal is `du × dv`.
#[derive(Clone, Debug)]
pub struct Nurbs {
    degree: [usize; 2],
    count: [usize; 2],
    knots: [Vec<f64>; 2],
    points: Vec<V3>,
    weights: Vec<f64>,
    /// Where each cell begins and ends, for u and for v.
    spans: [Vec<(f64, f64)>; 2],
    cells: Vec<Cell>,
    rational: bool,
    closed: [bool; 2],
    /// Which of its four borders are only a point.
    poles: [bool; 4],
    /// How far its parameters go on past each border.
    past: [f64; 4],
    /// Whether it turns back somewhere along u and along v, within so little that a search can step over it.
    sharp: [bool; 2],
    size: f64,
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
        let size = Bounds::of(points.iter().copied()).size();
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
                cells.push(Cell { terms, bounds, grid: [0; 2], seeds: Vec::new() });
            }
        }
        let ends = |i: usize, list: &[(usize, Vec<Vec<f64>>)]| -> Vec<(f64, f64)> {
            list.iter().map(|(s, _)| (knots[i][*s], knots[i][s + 1])).collect()
        };
        let spans = [ends(0, &us), ends(1, &vs)];
        let mut out = Nurbs {
            degree,
            count,
            points,
            weights,
            spans,
            cells,
            rational,
            closed: [false; 2],
            poles: [false; 4],
            past: [0.0; 4],
            sharp: [false; 2],
            size,
            knots,
        };
        let near = 1e-9 * size.max(1.0);
        for (i, side) in SIDES.into_iter().enumerate() {
            let points = out.along(side, 8);
            out.poles[i] = points.iter().all(|p| p.dist(points[0]) < near);
            // Past a border that is a point there is only the surface once more.
            out.past[i] = if out.poles[i] { 0.0 } else { out.beyond(side) };
        }
        for dir in 0..2 {
            let (one, two) = (out.along((dir, false), 16), out.along((dir, true), 16));
            // The data of other programs is rounded.
            out.closed[dir] = !out.poles[2 * dir] && one.iter().zip(&two).all(|(p, q)| p.dist(*q) < 1e-6);
        }
        for i in 0..out.cells.len() {
            let (grid, seeds, sharp) = out.sown(i);
            (out.cells[i].grid, out.cells[i].seeds) = (grid, seeds);
            out.sharp = [0, 1].map(|dir| out.sharp[dir] || sharp[dir]);
        }
        Ok(out)
    }

    /// Where a search for the nearest point can begin in a cell: closer together where it turns more. And whether
    /// it turns sharply.
    fn sown(&self, cell: usize) -> ([usize; 2], Vec<Seed>, [bool; 2]) {
        const LOOKS: usize = 8;
        let n = self.spans[1].len();
        let spans = [self.spans[0][cell / n], self.spans[1][cell % n]];
        let at = |dir: usize, k: usize, of: usize| {
            let (a, b) = spans[dir];
            a + (b - a) * k as f64 / of as f64
        };
        let mut sharp = [false; 2];
        let grid = [0, 1].map(|dir| {
            let mut turn = |k: usize| {
                let along = |i: usize| {
                    let (t, other) = (at(dir, i, LOOKS), at(1 - dir, k, 4));
                    let s = if dir == 0 { self.at(t, other) } else { self.at(other, t) };
                    if dir == 0 { s.du } else { s.dv }.unit()
                };
                let ways: Vec<V3> = (0..=LOOKS).map(along).collect();
                let turns = ways.windows(2).map(|w| w[0].cross(w[1]).len().atan2(w[0].dot(w[1])));
                // So much from one look to the next is a tip or a tight bend between the two, whatever the looks at it say.
                sharp[dir] |= turns.clone().any(|turn| turn > 1.0);
                turns.sum::<f64>()
            };
            let most = (0..=4).map(&mut turn).fold(0.0, f64::max);
            (most / TURN).ceil().clamp(2.0, 60.0) as usize + 1
        });
        // Every other one of a grid twice as fine is only there to tell how far the ones between reach.
        let fine = grid.map(|n| 2 * n - 1);
        let points: Vec<V3> = (0..fine[0] * fine[1])
            .map(|k| self.at(at(0, k / fine[1], fine[0] - 1), at(1, k % fine[1], fine[1] - 1)).p)
            .collect();
        let seed = |k: usize| {
            let (iu, iv) = (k / grid[1], k % grid[1]);
            let p = points[2 * iu * fine[1] + 2 * iv];
            let on_pole = SIDES.into_iter().enumerate().any(|(side, (dir, end))| {
                let (i, k) = if dir == 0 { (iu, iv) } else { (iv, iu) };
                let t = at(dir, i, grid[dir] - 1);
                self.poles[side] && k > 0 && t == self.end((dir, end))
            });
            let round = |i: usize, n: usize| (2 * i).saturating_sub(1)..=(2 * i + 1).min(n - 1);
            let far = round(iu, fine[0]).flat_map(|i| round(iv, fine[1]).map(move |j| i * fine[1] + j));
            let reach = far.map(|i| points[i].dist(p)).fold(0.0, f64::max);
            Seed { p, reach: if on_pole { -1.0 } else { 1.2 * reach } }
        };
        (grid, (0..grid[0] * grid[1]).map(seed).collect(), sharp)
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

    /// Whether its two ends in each direction are the same curve.
    pub fn closed(&self) -> [bool; 2] {
        self.closed
    }

    /// Whether one of the `SIDES` is only a point.
    pub fn is_pole(&self, side: Side) -> bool {
        self.poles[side.0 * 2 + usize::from(side.1)]
    }

    /// The border that is a point and that a place is on.
    pub fn pole_at(&self, u: f64, v: f64) -> Option<Side> {
        SIDES
            .into_iter()
            .find(|&side| self.is_pole(side) && ([u, v][side.0] - self.end(side)).abs() < 1e-6 * self.wide(side.0))
    }

    /// How far it is across its control points.
    pub fn size(&self) -> f64 {
        self.size
    }

    /// Where a parameter begins and ends.
    pub fn range(&self, dir: usize) -> (f64, f64) {
        (self.spans[dir][0].0, self.spans[dir][self.spans[dir].len() - 1].1)
    }

    /// The stretches of a parameter with one polynomial each.
    pub fn spans(&self, dir: usize) -> &[(f64, f64)] {
        &self.spans[dir]
    }

    /// The parameter that does not change on a border.
    pub fn end(&self, side: Side) -> f64 {
        let (low, high) = self.range(side.0);
        if side.1 { high } else { low }
    }

    /// How far a parameter goes on past a border: not so far that the weights become others there.
    fn beyond(&self, side: Side) -> f64 {
        let spans = &self.spans[side.0];
        let (a, b) = if side.1 { spans[spans.len() - 1] } else { spans[0] };
        let (low, high) = self.range(1 - side.0);
        let weight = |t: f64, k: usize| {
            let along = low + (high - low) * k as f64 / 16.0;
            if side.0 == 0 { self.heavy_at(t, along)[3] } else { self.heavy_at(along, t)[3] }
        };
        let mut past = BEYOND * (b - a);
        while self.rational
            && (0..=16).any(|k| {
                let out = if side.1 { b + past } else { a - past };
                !(0.5..=2.0).contains(&(weight(out, k) / weight(self.end(side), k)))
            })
        {
            past *= 0.5;
        }
        past
    }

    /// Evenly spaced points on a border.
    fn along(&self, side: Side, n: usize) -> Vec<V3> {
        let (low, high) = self.range(1 - side.0);
        (0..=n).map(|i| self.on_side(side, low + (high - low) * i as f64 / n as f64).p).collect()
    }

    /// The point of a border at the parameter that runs along it.
    pub fn on_side(&self, side: Side, t: f64) -> Spot {
        let end = self.end(side);
        if side.0 == 0 { self.at(end, t) } else { self.at(t, end) }
    }

    fn span(&self, dir: usize, t: f64) -> usize {
        let spans = &self.spans[dir];
        if spans.len() == 1 { 0 } else { spans.partition_point(|(_, b)| *b <= t).min(spans.len() - 1) }
    }

    pub fn at(&self, u: f64, v: f64) -> Spot {
        self.jet::<false>(u, v).0
    }

    /// The point times its weight, and that.
    fn heavy_at(&self, u: f64, v: f64) -> P4 {
        let (iu, iv) = (self.span(0, u), self.span(1, v));
        let part = |(a, b): (f64, f64), t: f64| (t - a) / (b - a);
        let (tu, tv) = (part(self.spans[0][iu], u), part(self.spans[1][iv], v));
        let terms = &self.cells[iu * self.spans[1].len() + iv].terms;
        terms
            .chunks_exact(self.degree[1] + 1)
            .rev()
            .fold([0.0; 4], |sum, row| mix(row.iter().rev().fold([0.0; 4], |sum, term| mix(*term, sum, tv)), sum, tu))
    }

    fn jet<const SECOND: bool>(&self, u: f64, v: f64) -> (Spot, Bend) {
        let (iu, iv) = (self.span(0, u), self.span(1, v));
        let ((ua, ub), (va, vb)) = (self.spans[0][iu], self.spans[1][iv]);
        let (hu, hv) = (1.0 / (ub - ua), 1.0 / (vb - va));
        let (tu, tv) = ((u - ua) * hu, (v - va) * hv);
        let terms = &self.cells[iu * self.spans[1].len() + iv].terms;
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

    /// The unit normal at two parameters. At a border that is only a point it is what the ones beside it
    /// come to.
    pub fn normal_at(&self, u: f64, v: f64) -> V3 {
        if let Some((dir, end)) = self.pole_at(u, v) {
            // Along the border nothing moves there, but it begins to, the further from it the more.
            let (s, bend) = self.jet::<true>(u, v);
            let n = if dir == 0 { s.du.cross(bend.uv) } else { bend.uv.cross(s.dv) };
            if n.len() * self.wide(0) * self.wide(1) * self.wide(dir) > 1e-7 * self.size * self.size {
                return if end { -n.unit() } else { n.unit() };
            }
        }
        let (mut u, mut v) = (u, v);
        let mut s = self.at(u, v);
        for _ in 0..3 {
            let n = s.du.cross(s.dv);
            let (wide, long) = (self.wide(0), self.wide(1));
            if n.len() * wide * long > 1e-7 * self.size * self.size {
                return n.unit();
            }
            let inward = |t: f64, dir: usize| {
                let (low, high) = self.range(dir);
                t + ((low + high) * 0.5 - t) * 1e-3
            };
            (u, v) = (inward(u, 0), inward(v, 1));
            s = self.at(u, v);
        }
        s.du.cross(s.dv).unit()
    }

    /// How fast the surface bends away from the plane that touches it: along u, across, and along v.
    pub fn bends(&self, u: f64, v: f64) -> [f64; 3] {
        let (n, bend) = (self.normal_at(u, v), self.jet::<true>(u, v).1);
        [bend.uu, bend.uv, bend.vv].map(|b| b.dot(n).abs())
    }

    /// The unit normal, and the two directions the surface curves most and least in, with how much. Away
    /// from the normal counts as positive.
    pub fn curvature(&self, u: f64, v: f64) -> (V3, [(V3, f64); 2]) {
        let (n, (s, bend)) = (self.normal_at(u, v), self.jet::<true>(u, v));
        let long = s.du.len();
        let x = if long > 1e-9 * self.size { s.du * (1.0 / long) } else { n.any_perpendicular() };
        let y = n.cross(x);
        let (skew, high) = (s.dv.dot(x) / long, s.dv.dot(y));
        // At a border that is only a point it goes no particular way.
        if long.min(high) < 1e-9 * self.size {
            return (n, [(x, 0.0), (y, 0.0)]);
        }
        let [uu, uv, vv] = [bend.uu, bend.uv, bend.vv].map(|b| -b.dot(n));
        let a = uu / (long * long);
        let b = (uv - skew * uu) / (long * high);
        let c = (vv - 2.0 * skew * uv + skew * skew * uu) / (high * high);
        let (sin, cos) = (0.5 * (2.0 * b).atan2(a - c)).sin_cos();
        let (middle, half) = ((a + c) * 0.5, ((a - c) * 0.5).hypot(b));
        (n, [(x * cos + y * sin, middle + half), (y * cos - x * sin, middle - half)])
    }

    fn wide(&self, dir: usize) -> f64 {
        let (low, high) = self.range(dir);
        high - low
    }

    /// A parameter brought back to where the surface is known: round it where it closes, and else to
    /// a little past its end.
    pub(crate) fn within(&self, dir: usize, t: f64) -> f64 {
        let (low, high) = self.range(dir);
        if self.closed[dir] {
            if (low..=high).contains(&t) { t } else { low + (t - low).rem_euclid(high - low) }
        } else {
            t.clamp(low - self.past[2 * dir], high + self.past[2 * dir + 1])
        }
    }

    /// The nearest point of the surface, looking from `near` or everywhere.
    pub fn foot(&self, p: V3, near: Option<(f64, f64)>) -> Spot {
        if let Some(near) = near {
            return self.foot_from(p, near);
        }
        let gap = |b: &Bounds| (b.min - p).max(p - b.max).max(V3::ZERO).len();
        // Every place that can have a nearer point beside it than the nearest place itself.
        let (mut left, mut nearest) = (Vec::new(), f64::INFINITY);
        for (cell, Cell { bounds, seeds, .. }) in self.cells.iter().enumerate() {
            if gap(bounds) > nearest {
                continue;
            }
            for (k, seed) in seeds.iter().enumerate().filter(|(_, s)| s.reach >= 0.0) {
                let far = seed.p.dist(p);
                nearest = nearest.min(far);
                if far - seed.reach < nearest {
                    left.push((far, cell, k));
                }
            }
        }
        let mut best: Option<Spot> = None;
        loop {
            left.retain(|&(far, cell, k)| far - self.cells[cell].seeds[k].reach < nearest);
            let Some(i) = (0..left.len()).min_by(|&i, &j| left[i].0.total_cmp(&left[j].0)) else { break };
            let (far, cell, k) = left.swap_remove(i);
            let Some((u, v)) = self.sows(p, far, cell, k, best.as_ref()) else { continue };
            let spot = self.foot_beside(p, (u, v));
            let d = spot.p.dist(p);
            if best.is_none_or(|best| d < best.p.dist(p)) {
                best = Some(spot);
                nearest = nearest.min(d);
            }
            // Nothing is nearer than on it.
            if d < 1e-12 * self.size {
                break;
            }
        }
        let best = best.unwrap_or_else(|| self.foot_from(p, (self.range(0).0, self.range(1).0)));
        if self.sharp == [false; 2] { best } else { self.past_bends(p, best) }
    }

    /// The nearest point beyond the sharp bends beside the one that was found, if that is nearer. From one flank of
    /// a tip the other is found only if the search begins on it, so it begins at every distance.
    fn past_bends(&self, p: V3, found: Spot) -> Spot {
        let mut best = found;
        for dir in (0..2).filter(|dir| self.sharp[*dir]) {
            for k in 0..16 {
                for side in [-1.0, 1.0] {
                    if best.p.dist(p) < 1e-12 * self.size {
                        return best;
                    }
                    let by = side * 0.5 * self.wide(dir) * 0.5f64.powi(k);
                    let near = if dir == 0 { (found.u + by, found.v) } else { (found.u, found.v + by) };
                    let other = self.foot_from(p, near);
                    if other.p.dist(p) < best.p.dist(p) {
                        best = other;
                    }
                }
            }
        }
        best
    }

    /// The parameters of a place, if looking from there can find another point than the best one so far.
    fn sows(&self, p: V3, far: f64, cell: usize, k: usize, best: Option<&Spot>) -> Option<(f64, f64)> {
        let Cell { grid, seeds, .. } = &self.cells[cell];
        let n = self.spans[1].len();
        let (iu, iv) = (k / grid[1], k % grid[1]);
        // Far from the surface only one with none nearer round it.
        let round = |i: usize, n: usize| i.saturating_sub(1)..=(i + 1).min(n - 1);
        let nearer = |i: usize, j: usize| seeds[i * grid[1] + j].p.dist(p) < far;
        if far > 2.0 * seeds[k].reach && round(iu, grid[0]).any(|i| round(iv, grid[1]).any(|j| nearer(i, j))) {
            return None;
        }
        let place = |(a, b): (f64, f64), k: usize, of: usize| {
            let step = (b - a) / (of - 1) as f64;
            (a + step * k as f64, 1.01 * step)
        };
        let (u, wide) = place(self.spans[0][cell / n], iu, grid[0]);
        let (v, high) = place(self.spans[1][cell % n], iv, grid[1]);
        // Beside the best one it would only be found again.
        let beside = |s: &Spot| (s.u - u).abs() <= wide && (s.v - v).abs() <= high;
        (!best.is_some_and(beside)).then_some((u, v))
    }

    /// The nearest point near a place that can be as far away as the size of a facet. Where the surface bends
    /// much more one way than the other, a step both ways at once would lose its place.
    fn foot_beside(&self, p: V3, (u, v): (f64, f64)) -> Spot {
        let (mut u, mut v) = (self.within(0, u), self.within(1, v));
        let s = self.at(u, v);
        let along = |d: V3| if d.dot(d) > 0.0 { (p - s.p).dot(d) / d.len() } else { 0.0 };
        let dir = usize::from(along(s.dv).abs() > along(s.du).abs());
        for _ in 0..20 {
            let (s, bend) = self.jet::<true>(u, v);
            let (d, turn) = if dir == 0 { (s.du, bend.uu) } else { (s.dv, bend.vv) };
            let (g, e) = ((p - s.p).dot(d), d.dot(d));
            let h = e - (p - s.p).dot(turn);
            let most = 0.25 * self.wide(dir);
            let step = (g / if h > 0.1 * e { h } else { e }).clamp(-most, most);
            // It need not be exact: this is where the search begins.
            if step.is_nan() || step.abs() < 1e-4 * self.wide(dir) {
                break;
            }
            let t = if dir == 0 { &mut u } else { &mut v };
            *t = self.within(dir, *t + step);
        }
        self.foot_from(p, (u, v))
    }

    /// The place of a point that is on the surface. A thin one can come as close on its other side, so the search
    /// begins `near`, and goes on everywhere only if it ends beside the point.
    pub fn place_of(&self, p: V3, near: (f64, f64)) -> Spot {
        let found = self.foot_from(p, near);
        if found.p.dist(p) < 1e-9 {
            return found;
        }
        let other = self.foot(p, None);
        if other.p.dist(p) < found.p.dist(p) { other } else { found }
    }

    /// The unit normal at a point of the surface, on the side of its seam that another point near it is on.
    pub(crate) fn normal_beside(&self, p: V3, next: V3) -> V3 {
        let near = self.foot(next, None);
        let at = self.place_of(p, (near.u, near.v));
        let on = |dir: usize, t: f64, near: f64| {
            let (low, high) = self.range(dir);
            self.unwound(dir, t, near).clamp(low, high)
        };
        self.normal_at(on(0, at.u, near.u), on(1, at.v, near.v))
    }

    /// The parameters of a point as they are, or at a border that is a point with those along it of another
    /// point near it: there they mean nothing.
    pub(crate) fn tip_beside(&self, q: V2, near: V2) -> V2 {
        match self.pole_at(q.x, q.y) {
            Some((0, _)) => v2(q.x, near.y),
            Some(_) => v2(near.x, q.y),
            None => q,
        }
    }

    fn foot_from(&self, p: V3, near: (f64, f64)) -> Spot {
        let (u, v) = near;
        let (mut u, mut v) = (self.within(0, u), self.within(1, v));
        let (mut s, mut bend) = self.jet::<true>(u, v);
        let mut far = s.p.dist(p);
        for _ in 0..40 {
            if far > 1e-14 * self.size
                && let Some(turned) = self.out_of_pole(&s, p)
            {
                (u, v) = turned;
                (s, bend) = self.jet::<true>(u, v);
            }
            let d = s.p - p;
            let (gu, gv) = (d.dot(s.du), d.dot(s.dv));
            let (euu, euv, evv) = (s.du.dot(s.du), s.du.dot(s.dv), s.dv.dot(s.dv));
            // Newton's method where the distance curves upwards, and else that of Gauss.
            let (a, b, c) = (euu + d.dot(bend.uu), euv + d.dot(bend.uv), evv + d.dot(bend.vv));
            let (a, b, c) = if a > 0.0 && a * c - b * b > 1e-6 * euu * evv { (a, b, c) } else { (euu, euv, evv) };
            // At its end a parameter stays there if the point pulls it further.
            let held = |dir: usize, t: f64, g: f64| {
                let to = self.within(dir, t - g.signum() * 1e-9 * self.wide(dir));
                !self.closed[dir] && (to - t) * -g <= 0.0 && g != 0.0
            };
            let tiny = 1e-20 * self.size * self.size;
            let (wu, wv) = (self.wide(0), self.wide(1));
            let still = [held(0, u, gu) || a * wu * wu < tiny, held(1, v, gv) || c * wv * wv < tiny];
            let (mut su, mut sv) = match still {
                [true, true] => break,
                [true, false] => (0.0, -gv / c),
                [false, true] => (-gu / a, 0.0),
                _ => {
                    let det = a * c - b * b;
                    if det < 1e-14 * a * c {
                        (-gu / a, 0.0)
                    } else {
                        ((b * gv - c * gu) / det, (b * gu - a * gv) / det)
                    }
                }
            };
            let most = (su.abs() / (0.25 * wu)).max(sv.abs() / (0.25 * wv));
            if most > 1.0 {
                (su, sv) = (su / most, sv / most);
            }
            let moved = (s.du * su).len() + (s.dv * sv).len();
            let mut next;
            loop {
                let (nu, nv) = (self.within(0, u + su), self.within(1, v + sv));
                next = self.jet::<true>(nu, nv);
                // Past rounding, a step has to bring it nearer.
                let goes_on = (s.du * su).len() + (s.dv * sv).len() >= 1e-12;
                if next.0.p.dist(p) <= far + 1e-14 * self.size || !goes_on {
                    break;
                }
                (su, sv) = (su * 0.3, sv * 0.3);
            }
            (s, bend) = next;
            (u, v) = (s.u, s.v);
            far = s.p.dist(p);
            if moved < 1e-15 * self.size.max(1.0) + 1e-9 * far.min(1e-6) {
                break;
            }
        }
        s
    }

    /// At a border that is a point, the parameter along it that a point is seen from there at. Nothing
    /// else says which way to go.
    fn out_of_pole(&self, s: &Spot, p: V3) -> Option<(f64, f64)> {
        const WAYS: usize = 16;
        let side = self.pole_at(s.u, s.v).filter(|&side| [s.u, s.v][side.0] == self.end(side))?;
        let (dir, spans) = (1 - side.0, &self.spans[side.0]);
        let (a, b) = if side.1 { spans[spans.len() - 1] } else { spans[0] };
        let inside = self.end(side) + if side.1 { a - b } else { b - a } * 1e-3;
        let place = |t: f64, end: f64| if dir == 0 { (t, end) } else { (end, t) };
        let way = |t: f64| {
            let (u, v) = place(t, inside);
            (self.at(u, v).p - s.p).unit().dot(p - s.p)
        };
        let (low, high) = self.range(dir);
        let n = WAYS * self.spans[dir].len();
        let best = (0..=n).map(|i| low + (high - low) * i as f64 / n as f64);
        let best = best.max_by(|a, b| way(*a).total_cmp(&way(*b)))?;
        Some(place(best, self.end(side)))
    }

    /// The place near two parameters where the surface goes furthest one way, if there is one.
    pub fn extreme(&self, to: V3, near: (f64, f64)) -> Option<Spot> {
        let (mut u, mut v) = near;
        for tries in 1..=30 {
            let (s, bend) = self.jet::<true>(u, v);
            let (gu, gv) = (s.du.dot(to), s.dv.dot(to));
            let level = |by: f64| gu.abs() <= by * s.du.len() && gv.abs() <= by * s.dv.len();
            // On something thin, rounding can keep it from coming to a stand.
            if level(1e-12) || tries == 30 && level(1e-7) {
                return Some(s);
            }
            let (a, b, c) = (bend.uu.dot(to), bend.uv.dot(to), bend.vv.dot(to));
            let det = a * c - b * b;
            let (su, sv) = ((b * gv - c * gu) / det, (b * gu - a * gv) / det);
            // Further than this the start was not near.
            if !(su.abs() < 0.25 * self.wide(0) && sv.abs() < 0.25 * self.wide(1)) {
                return None;
            }
            let (nu, nv) = (self.within(0, u + su), self.within(1, v + sv));
            if nu == u && nv == v {
                return level(1e-7).then_some(s);
            }
            (u, v) = (nu, nv);
        }
        None
    }

    /// The parameter as far as whole turns leave it from `near`, in a direction that closes.
    pub fn unwound(&self, dir: usize, t: f64, near: f64) -> f64 {
        if self.closed[dir] { t + ((near - t) / self.wide(dir)).round() * self.wide(dir) } else { t }
    }

    /// How far a point is from the surface, with a sign as its normal has it, and the normal there.
    pub fn off(&self, p: V3, s: &Spot) -> (f64, V3) {
        let n = self.normal_at(s.u, s.v);
        let (d, along) = ((p - s.p).len(), (p - s.p).dot(n));
        // Beyond where it ends, the point is not straight over it.
        (if d - along.abs() > 1e-3 * d && d > 1e-9 { d.copysign(along) } else { along }, n)
    }

    /// The parameter of the point on a border that is nearest, from one that is near it.
    pub fn foot_on(&self, side: Side, p: V3, near: f64) -> (f64, Spot) {
        let dir = 1 - side.0;
        let (low, high) = self.range(dir);
        let mut t = near.clamp(low, high);
        for _ in 0..30 {
            let end = self.end(side);
            let (s, bend) = if side.0 == 0 { self.jet::<true>(end, t) } else { self.jet::<true>(t, end) };
            let (along, turn) = if dir == 0 { (s.du, bend.uu) } else { (s.dv, bend.vv) };
            let d = s.p - p;
            let (g, e) = (d.dot(along), along.dot(along));
            let h = e + d.dot(turn);
            let step = -g / if h > 0.1 * e { h } else { e };
            let step = step.clamp(-0.25 * (high - low), 0.25 * (high - low));
            let next = t + step;
            let next = if self.closed[dir] && !(low..=high).contains(&next) {
                low + (next - low).rem_euclid(high - low)
            } else {
                next.clamp(low, high)
            };
            let done = next == t || !step.is_finite() || step.abs() * e.sqrt() < 1e-15 * self.size.max(1.0);
            if step.is_finite() {
                t = next;
            }
            if done {
                break;
            }
        }
        (t, self.on_side(side, t))
    }

    /// The parameter of a point on a border, wherever that is.
    pub fn find_on(&self, side: Side, p: V3) -> (f64, Spot) {
        let (low, high) = self.range(1 - side.0);
        let n = 8 * self.spans[1 - side.0].len();
        let at = |i: usize| low + (high - low) * i as f64 / n as f64;
        let far = |i: &usize| self.on_side(side, at(*i)).p.dist(p);
        let first = (0..=n).min_by(|i, j| far(i).total_cmp(&far(j))).unwrap_or(0);
        self.foot_on(side, p, at(first))
    }

    /// Whether another surface goes on where this one ends, near a place on a border: both have the
    /// border, and the same normal along it. The part of a free-form one past its own border does not
    /// count: beside a corner that can go on just as smoothly.
    pub fn goes_on_in(&self, side: Side, t: f64, other: &Surface) -> bool {
        const NEAR: f64 = 2e-6;
        let (low, high) = self.range(1 - side.0);
        let step = 0.03 * (high - low);
        [t - step, t, t + step].iter().all(|t| {
            let t = t.clamp(low, high);
            let p = self.on_side(side, t).p;
            let (u, v) = if side.0 == 0 { (self.end(side), t) } else { (t, self.end(side)) };
            let (on, n) = match other.free() {
                Some(o) => {
                    let foot = o.foot(p, None);
                    (foot.p.dist(p) < NEAR && o.is_within(&foot, NEAR), o.normal_at(foot.u, foot.v))
                }
                None => (other.dist(p).abs() < NEAR, other.normal(p)),
            };
            on && self.normal_at(u, v).cross(n).len() < 1e-3
        })
    }

    /// Whether a place is within the borders, give or take a length.
    fn is_within(&self, s: &Spot, room: f64) -> bool {
        [(s.u, s.du), (s.v, s.dv)].into_iter().enumerate().all(|(dir, (t, along))| {
            let (low, high) = self.range(dir);
            self.closed[dir] || (low - t).max(t - high) * along.len() < room
        })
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
            let (low, high) = self.range(0);
            knots[0] = knots[0].iter().rev().map(|k| low + high - k).collect();
        }
        // What was right stays so.
        Nurbs::new(self.degree, knots, points, weights).unwrap_or_else(|_| self.clone())
    }

    /// `k` times as large, seen from a point.
    pub(crate) fn scaled(&self, about: V3, k: f64) -> Nurbs {
        let points = self.points.iter().map(|p| about + (*p - about) * k).collect();
        Nurbs::new(self.degree, self.knots.clone(), points, self.weights.clone()).unwrap_or_else(|_| self.clone())
    }

    /// Whether two surfaces are the same where one lies over the other, and if so whether their
    /// normals agree. They can end in other places and have other parameters.
    pub fn same(&self, other: &Nurbs, near: f64) -> Option<bool> {
        let mut agree = None;
        for (one, two) in [(self, other), (other, self)] {
            for i in 0..100 {
                let at = |dir: usize, k: usize| {
                    let (low, high) = one.range(dir);
                    low + (high - low) * (k as f64 + 0.5) / 10.0
                };
                let (u, v) = (at(0, i / 10), at(1, i % 10));
                let p = one.at(u, v).p;
                let s = two.foot(p, None);
                let inside = |dir: usize, t: f64| {
                    let ((low, high), room) = (two.range(dir), 1e-4 * two.wide(dir));
                    two.closed[dir] || (low + room..=high - room).contains(&t)
                };
                if !inside(0, s.u) || !inside(1, s.v) {
                    continue;
                }
                if s.p.dist(p) > near {
                    return None;
                }
                agree = agree.or(Some(one.normal_at(u, v).dot(two.normal_at(s.u, s.v)) > 0.0));
            }
        }
        agree
    }

    /// Whether all of another surface lies on this one.
    pub fn covers(&self, other: &Nurbs, near: f64) -> bool {
        (0..121).all(|i| {
            let at = |dir: usize, k: usize| other.range(dir).0 + other.wide(dir) * k as f64 / 10.0;
            let p = other.at(at(0, i / 11), at(1, i % 11)).p;
            self.foot(p, None).p.dist(p) < near
        })
    }

    /// The curve that is swept straight along v, and how far it is swept, if that is what this is.
    fn straight(&self) -> Option<(NurbsCurve, V3)> {
        if self.degree[1] != 1 || self.count[1] != 2 {
            return None;
        }
        let row = |j: usize| self.points.iter().skip(j).step_by(2).copied();
        let along = self.points[1] - self.points[0];
        let level = row(0).zip(row(1)).all(|(a, b)| (b - a).dist(along) < 1e-9);
        let weights = self.weights.iter().step_by(2).copied().collect();
        let curve =
            NurbsCurve { degree: self.degree[0], knots: self.knots[0].clone(), points: row(0).collect(), weights };
        (level && self.weights.chunks(2).all(|w| w[0] == w[1])).then_some((curve, along))
    }

    /// One surface that is this one as far as the other reaches too, and whether the normal of that agrees,
    /// where both are swept straight from the same curve and go on in each other.
    pub fn joined(&self, other: &Nurbs, near: f64) -> Option<(Nurbs, bool)> {
        let ((curve, along), (theirs, their)) = (self.straight()?, other.straight()?);
        let (way, long, count) = (along.unit(), along.len(), curve.points.len());
        if curve.degree != theirs.degree || count != theirs.points.len() || way.cross(their.unit()).len() * long > near
        {
            return None;
        }
        // It can have been drawn the other way.
        let (begin, wide) = (curve.knots[0], curve.knots[count] - curve.knots[0]);
        let (first, scale) = (theirs.knots[0], wide / (theirs.knots[count] - theirs.knots[0]));
        let up_to = |back: bool| {
            let there = |i: usize, n: usize| if back { n - 1 - i } else { i };
            let up = (theirs.points[there(0, count)] - curve.points[0]).dot(way);
            let knots = curve.knots.iter().enumerate().all(|(i, k)| {
                let t = (theirs.knots[there(i, curve.knots.len())] - first) * scale;
                (k - begin - if back { wide - t } else { t }).abs() < 1e-9 * wide
            });
            let on = |i: usize| {
                let j = there(i, count);
                (curve.points[i] + way * up).dist(theirs.points[j]) < near
                    && (curve.weights[i] - theirs.weights[j]).abs() < 1e-12
            };
            (knots && (0..count).all(on)).then_some((up, back))
        };
        let (up, back) = up_to(false).or_else(|| up_to(true))?;
        let (from, to) = (up.min(up + their.dot(way)), up.max(up + their.dot(way)));
        if from > long + near || to < -near {
            return None;
        }
        let (from, to) = (from.min(0.0), to.max(long));
        let start = self.range(1).0;
        let rows = [from, to]
            .map(|t| NurbsCurve { points: curve.points.iter().map(|p| *p + way * t).collect(), ..curve.clone() });
        let both = Nurbs::over(&rows, 1, vec![start + from, start + from, start + to, start + to]).ok()?;
        Some((both, back != (their.dot(way) > 0.0)))
    }

    /// The plane, cylinder or cone it is a piece of, if it is one of those.
    pub fn plain(&self) -> Option<Surface> {
        let near = 1e-7 * self.size.max(1.0);
        let spot = |i: usize, j: usize| {
            let at = |dir: usize, k: usize| {
                let (low, high) = self.range(dir);
                low + (high - low) * (k as f64 + 0.5) / 12.0
            };
            let s = self.at(at(0, i), at(1, j));
            (s.p, self.normal_at(s.u, s.v))
        };
        let spots: Vec<(V3, V3)> = (0..144).map(|i| spot(i / 12, i % 12)).collect();
        let (p, n) = spots[0];
        let apart = |k: V3| spots.iter().max_by(|a, b| a.1.dist(k).total_cmp(&b.1.dist(k))).map_or(k, |s| s.1);
        let far = apart(n);
        let fits = |s: Surface| {
            let dense = 6 * (self.degree[0].max(self.degree[1]) + 1);
            let on = |cell: usize| {
                let (cu, cv) = (self.spans[0][cell / self.spans[1].len()], self.spans[1][cell % self.spans[1].len()]);
                let place = |(a, b): (f64, f64), k: usize| a + (b - a) * k as f64 / dense as f64;
                (0..(dense + 1) * (dense + 1)).all(|k| {
                    let q = self.at(place(cu, k / (dense + 1)), place(cv, k % (dense + 1))).p;
                    s.dist(q).abs() < near
                })
            };
            (0..self.cells.len()).all(on).then_some(s)
        };
        let flat = self.points.iter().all(|q| (*q - p).dot(n).abs() < near);
        if flat {
            return Some(Surface::Plane { o: p, n });
        }
        if n.dist(far) < 1e-6 {
            return None;
        }
        // A cylinder's normals are all at right angles to its axis, and a cone's all lean the same way.
        let third = spots.iter().max_by(|a, b| {
            let off = |s: &(V3, V3)| (n - far).cross(n - s.1).len();
            off(a).total_cmp(&off(b))
        })?;
        let across = (n - far).cross(n - third.1);
        let axis = if across.len() > 1e-7 { across.unit() } else { n.cross(far).unit() };
        let lean = axis.dot(n);
        if axis == V3::ZERO || spots.iter().any(|(_, m)| (axis.dot(*m) - lean).abs() > 1e-6) {
            return None;
        }
        if lean.abs() < 1e-7 {
            // Lines along the normals meet in the axis.
            let (q, m) = *spots.iter().find(|s| s.1 == far)?;
            let step = p - q;
            let step = step - axis * axis.dot(step);
            let r = step.dot(n - m) / (n - m).dot(n - m);
            let o = p - n * r;
            return fits(Surface::Cylinder { o: o - axis * axis.dot(o - p), axis, r: r.abs() });
        }
        // Every plane that touches a cone goes through its tip.
        let rows = [spots[0], *spots.iter().find(|s| s.1 == far)?, *third];
        let (a, b, c) = (rows[0].1, rows[1].1, rows[2].1);
        let det = a.dot(b.cross(c));
        if det.abs() < 1e-12 {
            return None;
        }
        let h = rows.map(|(q, m)| (q - p).dot(m));
        let tip = p + (b.cross(c) * h[0] + c.cross(a) * h[1] + a.cross(b) * h[2]) * (1.0 / det);
        let axis = if axis.dot(p - tip) < 0.0 { -axis } else { axis };
        fits(Surface::Cone { o: tip, axis, half: axis.dot(n).abs().asin() })
    }

    /// The part of the curve where a parameter stands still, from one value of the other to another,
    /// which may be the smaller.
    pub fn iso(&self, dir: usize, at: f64, from: f64, to: f64) -> NurbsCurve {
        let number = |i: usize, j: usize| if dir == 0 { j * self.count[1] + i } else { i * self.count[1] + j };
        let row = |i: usize| {
            let point = |j: usize| heavy(self.points[number(i, j)], self.weights[number(i, j)]);
            light(blend(self.degree[dir], &self.knots[dir], point, at))
        };
        let (points, weights) = (0..self.count[1 - dir]).map(row).unzip();
        let whole = NurbsCurve { degree: self.degree[1 - dir], knots: self.knots[1 - dir].clone(), points, weights };
        whole.part(from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    fn clamped(degree: usize, inner: &[f64]) -> Vec<f64> {
        [vec![0.0; degree + 1], inner.to_vec(), vec![1.0; degree + 1]].concat()
    }

    /// A wavy patch with weights, of different degrees and with knots in the middle.
    fn wavy() -> Nurbs {
        let wave = |i: usize, j: usize| {
            let (x, y) = (i as f64 * 0.8, j as f64 * 1.1);
            v3(x + 0.1 * y.sin(), y, 0.6 * (x * 1.3).sin() + 0.3 * (y * 0.9).cos())
        };
        let points = (0..30).map(|k| wave(k / 6, k % 6)).collect();
        let weights = (0..30).map(|k| 1.0 + 0.3 * f64::from(k * 7 % 5)).collect();
        Nurbs::new([2, 3], [clamped(2, &[0.3, 0.7]), clamped(3, &[0.4, 0.4])], points, weights).unwrap()
    }

    #[test]
    fn derivatives_are_what_the_points_do() {
        let s = wavy();
        let e = 1e-5;
        for (u, v) in [(0.1, 0.2), (0.35, 0.9), (0.99, 0.41), (0.6, 0.39)] {
            let (at, bend) = s.jet::<true>(u, v);
            let step = |du: f64, dv: f64| s.jet::<true>(u + du, v + dv).0;
            let half = 0.5 / e;
            let near = |a: V3, b: V3| assert!(a.dist(b) < 1e-5 * b.len().max(1.0), "{a:?} {b:?}");
            near(at.du, (step(e, 0.0).p - step(-e, 0.0).p) * half);
            near(at.dv, (step(0.0, e).p - step(0.0, -e).p) * half);
            near(bend.uu, (step(e, 0.0).du - step(-e, 0.0).du) * half);
            near(bend.uv, (step(0.0, e).du - step(0.0, -e).du) * half);
            near(bend.vv, (step(0.0, e).dv - step(0.0, -e).dv) * half);
        }
    }

    #[test]
    fn it_curves_as_it_is_seen_to() {
        let s = wavy();
        for (u, v) in [(0.31, 0.37), (0.77, 0.9), (0.05, 0.6)] {
            let (n, ways) = s.curvature(u, v);
            let p = s.at(u, v).p;
            for (d, k) in ways {
                assert!((d.len() - 1.0).abs() < 1e-12 && d.dot(n).abs() < 1e-12);
                // How far the surface is from its tangent plane a small step away, on either side.
                let away = |step: f64| {
                    let mut q = p + d * step;
                    for _ in 0..40 {
                        let foot = s.foot(q, None).p;
                        q += n * (foot - q).dot(n);
                    }
                    (p - q).dot(n)
                };
                let step = 1e-3;
                let seen = (away(step) + away(-step)) / (step * step);
                assert!((seen - k).abs() < 1e-3 * (1.0 + k.abs()), "{seen} is not {k}");
            }
            assert!(ways[0].0.dot(ways[1].0).abs() < 1e-12);
        }
    }

    #[test]
    fn a_foot_is_found_from_anywhere() {
        let s = wavy();
        for k in 0..400 {
            let (u, v) = (f64::from(k * 37 % 401) / 401.0, f64::from(k * 101 % 397) / 397.0);
            let p = s.at(u, v).p + s.normal_at(u, v) * 0.03;
            let foot = s.foot(p, None);
            assert!((foot.u - u).abs() < 1e-10 && (foot.v - v).abs() < 1e-10, "{u} {v}: {} {}", foot.u, foot.v);
            assert!((s.off(p, &foot).0 - 0.03).abs() < 1e-13);
        }
    }

    #[test]
    fn an_iso_curve_is_on_its_surface() {
        let s = wavy();
        for (dir, at, from, to) in [(0, 0.45, 0.1, 0.8), (1, 0.0, 1.0, 0.0), (1, 1.0, 0.25, 0.9), (0, 1.0, 0.5, 0.2)] {
            let c = s.iso(dir, at, from, to);
            let c = NurbsCurve::new(c.degree, c.knots, c.points, c.weights).unwrap();
            for i in 0..=20 {
                let t = f64::from(i) / 20.0;
                let (low, high) = c.range();
                let run = from + (to - from) * t;
                let p = if dir == 0 { s.at(at, run).p } else { s.at(run, at).p };
                assert!(c.at(low + (high - low) * t).dist(p) < 1e-12, "{dir} {at} {t}");
            }
        }
    }

    #[test]
    fn a_moved_surface_keeps_its_normal() {
        let s = wavy();
        for by in [Frame::rotation(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.3), 0.7), Frame::mirror(V3::X, v3(1.0, 2.0, 0.0))]
        {
            let moved = s.moved(&by);
            let p = by.point(s.at(0.3, 0.6).p);
            let foot = moved.foot(p, None);
            assert!(foot.p.dist(p) < 1e-12);
            assert!(moved.normal_at(foot.u, foot.v).dist(by.dir(s.normal_at(0.3, 0.6))) < 1e-9);
        }
    }

    fn round(r: f64, z: f64, start: f64, sweep: f64) -> NurbsCurve {
        NurbsCurve::arc(&Frame::translation(v3(0.0, 0.0, z)), r, start, sweep)
    }

    #[test]
    fn plain_surfaces_are_known_for_what_they_are() {
        let tilt = Frame::rotation(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.3), 0.7);
        let ruled = |a: &NurbsCurve, b: &NurbsCurve| {
            Nurbs::over(&[a.clone(), b.clone()], 1, vec![0.0, 0.0, 1.0, 1.0]).unwrap().moved(&tilt)
        };
        for sweep in [TAU, 1.2, 4.0] {
            match ruled(&round(2.0, 0.0, 0.3, sweep), &round(2.0, 3.0, 0.3, sweep)).plain() {
                Some(Surface::Cylinder { axis, r, .. }) => {
                    assert!((r - 2.0).abs() < 1e-9 && axis.cross(tilt.z).len() < 1e-9);
                }
                other => panic!("{other:?}"),
            }
            match ruled(&round(2.0, 0.0, 0.3, sweep), &round(1.0, 3.0, 0.3, sweep)).plain() {
                Some(Surface::Cone { o, half, .. }) => {
                    assert!((half.tan() - 1.0 / 3.0).abs() < 1e-9 && o.dist(tilt.point(v3(0.0, 0.0, 6.0))) < 1e-8);
                }
                other => panic!("{other:?}"),
            }
        }
        let line = |a: V3, b: V3| NurbsCurve::line(a, b);
        let flat = ruled(&line(V3::ZERO, V3::X), &line(v3(0.2, 1.0, 0.0), v3(3.0, 1.5, 0.0)));
        assert!(matches!(flat.plain(), Some(Surface::Plane { .. })));
        assert_eq!(ruled(&line(V3::ZERO, V3::X), &line(v3(0.0, 1.0, 0.0), v3(1.0, 1.0, 0.01))).plain(), None);
        // A circle to one that is shifted is a cone, but no round one.
        let aside = NurbsCurve::arc(&Frame::translation(v3(1.0, 0.0, 3.0)), 1.0, 0.3, TAU);
        assert_eq!(ruled(&round(2.0, 0.0, 0.3, TAU), &aside).plain(), None);
        assert_eq!(wavy().plain(), None);
    }

    #[test]
    fn the_same_surface_is_known_however_it_is_given() {
        let s = wavy();
        assert_eq!(s.same(&s, 1e-9), Some(true));
        // A bilinear patch, a part of it with other degrees, and one a little off.
        let corner = |u: f64, v: f64, up: f64| v3(4.0 * u, 3.0 * v, u * v + up);
        let patch = |degree: usize, (a, b): (f64, f64), up: f64| {
            let place = |k: usize| a + (b - a) * k as f64 / degree as f64;
            let n = degree + 1;
            let points = (0..n * n).map(|k| corner(place(k / n), place(k % n), up)).collect();
            Nurbs::new([degree; 2], [clamped(degree, &[]), clamped(degree, &[])], points, vec![1.0; n * n]).unwrap()
        };
        assert_eq!(patch(1, (0.0, 1.0), 0.0).same(&patch(3, (0.3, 0.6), 0.0), 1e-9), Some(true));
        assert_eq!(patch(1, (0.0, 1.0), 0.0).same(&patch(3, (0.3, 0.6), 1e-5), 1e-6), None);
        // Side by side they have nothing in common.
        assert_eq!(patch(1, (0.0, 0.5), 0.0).same(&patch(1, (0.5, 1.0), 0.0), 1e-9), None);
    }
}
